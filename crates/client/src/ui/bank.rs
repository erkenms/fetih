use super::*;
use net::{BANK_SIDE as SIDE, Bank, BankAction, BankSlot};

const QUILL: &str = "data/ItemMinIcon/711383.dds";
const QUILL_SIZE: f32 = 12.0;
const QUILL_PAD: f32 = 19.0;

pub(super) struct BankUi {
    pub data: Bank,
    pub tab: usize,
    pub name: TextInput,
    pub amount: TextInput,
    pub drag: Option<(usize, Stack)>,
    buying: bool,
    grid: Vec2,
}

impl Ui {
    pub fn open_bank(&mut self, data: Bank) {
        let opened = self.npc_opens_bag();
        self.close_shop();
        let mut at = Vec2::new(32.0, 45.0);
        if self.booth.is_some() {
            self.offsets.remove("bank");
            // Beside the booth, or under it on a narrow screen.
            let room = (self.screen - self.size("0-bank")).max(Vec2::ZERO);
            at.x = room.x.min(582.0);
            if at.x < 24.0 + booth::WINDOW_SIZE.x {
                at.y = room.y;
            }
        }
        if let Some(c) = self.controls.get_mut("0-bank") {
            c.pos = at;
        }
        self.bank = Some(BankUi {
            data,
            tab: 0,
            name: TextInput::new(net::TAB_NAME),
            amount: TextInput::new(10),
            drag: None,
            buying: false,
            grid: Vec2::ZERO,
        });
        self.bag = true;
        self.shop_bag = opened;
    }

    pub fn update_bank(&mut self, data: Bank, mine: bool) {
        let Some(b) = &mut self.bank else { return };
        if let Some((slot, stack)) = b.drag
            && data.tabs[b.tab].slots[slot] != Some(stack.into())
        {
            b.drag = None;
        }
        let added = data.tabs.len() > b.data.tabs.len();
        b.data = data;
        if added {
            b.buying = false;
            if mine {
                b.drag = None;
                b.tab = b.data.tabs.len() - 1;
                b.name = TextInput::new(net::TAB_NAME);
                self.lose_focus(ChatFocus::BankName);
            }
        }
    }

    pub(super) fn bank_buying(&self) -> bool {
        self.bank.as_ref().is_some_and(|b| b.buying)
    }

    /// Takes back the tab-buying question; false if none was asked.
    pub(super) fn cancel_bank_buy(&mut self) -> bool {
        self.bank
            .as_mut()
            .is_some_and(|b| std::mem::take(&mut b.buying))
    }

    pub fn close_bank(&mut self) {
        if self.bank.take().is_some() {
            self.release_shop_bag();
        }
        self.lose_focus(ChatFocus::BankName);
        self.lose_focus(ChatFocus::BankSilver);
    }

    pub(super) fn bank_window(&mut self, pen: &mut Pen) {
        let Some(b) = &self.bank else { return };
        let Some(at) = self.at("0-bank") else { return };
        let editing = self.chat_focus == ChatFocus::BankName;
        let mut cursor = Vec2::new(26., 37.);
        let mut place = |width: f32| {
            // The first line ends with the button that tidies.
            let end = if cursor.y > 37. { 436. } else { 366. };
            if cursor.x + width > end {
                cursor.x = 26.;
                cursor.y += 25.;
            }
            let pos = cursor;
            cursor.x += width + 3.;
            pos
        };
        let mut tabs = Vec::with_capacity(b.data.tabs.len());
        for (i, t) in b.data.tabs.iter().enumerate() {
            let width = if i == b.tab && editing {
                138.
            } else {
                self.pill.width(&t.name).max(30.) + if i == b.tab { QUILL_PAD } else { 0. }
            };
            tabs.push((place(width), width));
        }
        let plus = (tabs.len() < net::BANK_TABS).then(|| place(20.));
        let grid = at + Vec2::new(26., cursor.y + 29.);
        let footer = cursor.y + 29. + GRID * SIDE as f32 + 8.;
        let size = Vec2::new(462., footer + 40.);
        self.controls.get_mut("0-bank").unwrap().size = size;
        self.controls.get_mut("bank-silver").unwrap().pos.y = footer;
        self.window(pen, at, size);
        self.hot.push(("0-bank".into(), at, size, false));
        let buying = b.buying;
        let middle = at + Vec2::new(size.x / 2., 19.);
        self.heading(pen, data::text("bank"), middle, (300., 18.), arena::GOLD);
        let balance = data::text("bank_balance").replace("%s", &data::number(b.data.silver));
        let balance_at = at + Vec2::new(26., footer + ((kit::PILL_H - PX) / 2.).floor());
        pen.text(&self.font, &balance, balance_at, PX, WHITE);
        for (i, (pos, width)) in tabs.into_iter().enumerate() {
            let active = i == b.tab;
            let key = format!("bank-tab {i}");
            let label = &b.data.tabs[i].name;
            let (shown, look) = if active {
                ("", Look::On)
            } else {
                (label.as_str(), Look::held(self.held(&key)))
            };
            let size = self.pill.show(pen, at + pos, width, shown, look);
            self.hot.push((key, at + pos, size, true));
            if !active {
                continue;
            }
            if editing {
                let icon = at + pos + Vec2::new(width - 29., 1.);
                let c = self.controls.get_mut("bank-name").unwrap();
                c.pos = pos + Vec2::new(4., 2.);
                self.pic_of(pen, "auctionlstcheck", 0, icon + 3.);
                self.hot.push((
                    "bank-rename".into(),
                    icon - Vec2::new(2., 1.),
                    Vec2::new(28., kit::PILL_H),
                    true,
                ));
            } else {
                let x = ((width - QUILL_PAD - self.title.width(label, 13.)) / 2.).round();
                pen.text(&self.title, label, at + pos + Vec2::new(x, 5.), 13., WHITE);
                let hit_at = at + pos + Vec2::new(width - 23., 0.);
                let hit_size = Vec2::new(23., kit::PILL_H);
                if pen.gfx.texture_size(QUILL).is_some() {
                    let quill = at + pos + Vec2::new(width - QUILL_SIZE - 8., 6.);
                    let size = Vec2::splat(QUILL_SIZE);
                    let uv = [1., 0., 0., 1.];
                    let mark = pen.f.mark();
                    pen.f.quad(QUILL, quill, size, uv, WHITE);
                    let edge = (0..8)
                        .map(|k| {
                            let turn = k as f32 * std::f32::consts::FRAC_PI_4;
                            (Vec2::from_angle(turn) * 0.95, 0.72)
                        })
                        .chain(std::iter::once((Vec2::new(0.5, 0.8), 0.3)));
                    pen.f.stamp(mark, edge);
                    let tint = if self.over(hit_at, hit_size) {
                        kit::CREAM
                    } else {
                        WHITE
                    };
                    pen.f.quad(QUILL, quill, size, uv, tint);
                }
                self.hot.push(("bank-edit".into(), hit_at, hit_size, true));
            }
        }
        if let Some(pos) = plus {
            let on = b.buying || self.held("bank-buy");
            self.pic_of(
                pen,
                "task_plusbtn",
                on as usize,
                at + pos + Vec2::new(0., 3.),
            );
            self.hot.push((
                "bank-buy".into(),
                at + pos - Vec2::X * 2.,
                Vec2::splat(kit::PILL_H),
                true,
            ));
        }
        self.item_grid(pen, grid, SIDE, SIDE);
        let side = Vec2::splat(GRID * SIDE as f32);
        self.hot.push(("bank-grid".into(), grid, side, false));
        let fields = [
            ("bank-name", b.name.clone(), ChatFocus::BankName),
            ("bank-silver", b.amount.clone(), ChatFocus::BankSilver),
        ];

        let drag = b.drag;
        let tab = b.tab;
        let len = b.data.tabs[tab].slots.len();
        self.bank.as_mut().unwrap().grid = grid;
        self.close_button(pen, "bank-close", at + close_pos(size.x));
        for (key, word, x, w) in [
            ("bank-deposit", "bank_deposit", 310., 62.),
            ("bank-withdraw", "bank_withdraw", 376., 60.),
        ] {
            self.pill_at(pen, key, at + Vec2::new(x, footer), w, data::text(word));
        }
        let look = if self.bank_tab_in_use() {
            Look::Off
        } else {
            Look::Up
        };
        let place = (at + Vec2::new(436. - arena::SMALL.x, 37.), arena::SMALL);
        let word = data::text("bag_tidy");
        self.word_button(pen, "bank-tidy", place, word, look);
        for i in 0..len {
            let s = self.bank.as_ref().unwrap().data.tabs[tab].slots[i];
            let Some(stack) = s.map(Stack::from) else {
                continue;
            };
            if drag.is_some_and(|(j, _)| i == j) {
                continue;
            }
            let pos = grid + cell_pos(i, SIDE) * GRID;
            self.touch(format!("bank-item {i}"), pos, footprint(stack.id), false);
            let locked = self.booth_locked(BankSlot::Tab(tab, i));
            self.grid_item(pen, stack, pos, false, locked);
        }
        if let Some(stack) = self.bank_drag().or_else(|| self.bag_drag())
            && self.over(grid, side)
        {
            let cell = self.grid_drop(stack.id, grid, SIDE, SIDE);
            let fits =
                self.bank.as_ref().unwrap().data.tabs[tab].fits(cell, stack.id, drag.map(|d| d.0));
            Self::cell_preview(pen, grid, SIDE, cell, stack.id, fits);
        }
        for (key, input, focus) in fields.into_iter().skip(usize::from(!editing)) {
            let input = if focus == ChatFocus::BankSilver {
                input.grouped()
            } else {
                input
            };
            pen.inset(self.at(key).unwrap(), self.size(key));
            self.draw_field(pen, key, Some(&input), self.chat_focus == focus);
        }
        if buying {
            let ask = if self.silver >= net::TAB_PRICE {
                "bank_buy"
            } else {
                "bank_buy_stored"
            };
            let ask = data::text(ask).replace("%s", &data::number(net::TAB_PRICE));
            self.confirm(pen, "0-bank", &ask, ["bank-ok", "bank-cancel"]);
        }
    }

    pub(super) fn bank_item(&self) -> Option<(usize, Stack)> {
        let b = self.bank.as_ref()?;
        let i: usize = index(self.hit(self.mouse)?, "bank-item ")?;
        let stack = b.data.tabs[b.tab].slots.get(i).copied().flatten()?;
        Some((i, stack.into()))
    }

    pub(super) fn bank_drag(&self) -> Option<Stack> {
        Some(self.bank.as_ref()?.drag?.1)
    }

    pub(super) fn bank_click(&mut self, key: &str) {
        let item = self.bank_item();
        let changes = matches!(
            key,
            "bank-deposit" | "bank-withdraw" | "bank-tidy" | "bank-buy" | "bank-rename"
        );
        if self.trade.is_some() && (changes || key.starts_with("bank-item ")) {
            return self.refuse("trade_first");
        }
        let Some(b) = &mut self.bank else { return };
        if let Some(i) = index(key, "bank-tab ") {
            if i < b.data.tabs.len() {
                b.tab = i;
                b.name = TextInput::new(net::TAB_NAME);
            }
            return;
        }
        match key {
            "bank-close" => self.close_bank(),
            "bank-edit" => {
                b.buying = false;
                b.name = TextInput::with(net::TAB_NAME, &b.data.tabs[b.tab].name);
                self.chat_focus = ChatFocus::BankName;
            }
            "bank-name" => self.chat_focus = ChatFocus::BankName,
            "bank-silver" => self.chat_focus = ChatFocus::BankSilver,
            "bank-rename" => {
                self.chat_focus = ChatFocus::None;
                if !b.name.text.trim().is_empty() {
                    self.bank_acts
                        .push(BankAction::Rename(b.tab, b.name.text.clone()));
                    b.name = TextInput::new(net::TAB_NAME);
                }
            }
            "bank-tidy" => {
                let tab = b.tab;
                if !self.bank_tab_in_use()
                    && self.bank.as_mut().is_some_and(|b| b.data.tabs[tab].tidy())
                {
                    self.bank_acts.push(BankAction::Tidy(tab));
                }
            }
            "bank-buy" => {
                let short = b.data.silver.max(self.silver.into()) < net::TAB_PRICE.into();
                b.buying = !b.buying && !short;
                if short {
                    let price = net::Arg::Number(net::TAB_PRICE);
                    self.refuse(net::Line::new("bank_buy_short").with(price));
                }
            }
            "bank-cancel" => b.buying = false,
            "bank-ok" if b.buying => {
                b.buying = false;
                self.bank_acts.push(BankAction::Buy {
                    number: b.data.tabs.len() + 1,
                });
            }
            "bank-deposit" | "bank-withdraw" => {
                let deposit = key == "bank-deposit";
                let has = if deposit {
                    self.silver
                } else {
                    b.data.silver.min(u32::MAX.into()) as u32
                };
                let amount = b.amount.text.parse::<u64>().unwrap_or(0);
                if amount == 0 {
                    return self.refuse("bank_amount");
                }
                if amount > has.into() {
                    // All there is, for the next press to move.
                    b.amount.set(&has.to_string());
                    return self.refuse(if deposit { "no_silver" } else { "bank_short" });
                }
                let amount = amount as u32;
                self.bank_acts.push(if deposit {
                    BankAction::Deposit(amount)
                } else {
                    BankAction::Withdraw(amount)
                });
                b.amount = TextInput::new(10);
            }
            _ => {
                let tab = b.tab;
                if item.is_some_and(|(i, _)| self.booth_locked(BankSlot::Tab(tab, i))) {
                    self.refuse("booth_locked");
                    return;
                }
                self.bank.as_mut().unwrap().drag = item;
            }
        }
    }

    pub(super) fn bank_drop(&mut self) -> bool {
        let Some(b) = &mut self.bank else {
            return false;
        };
        let tab = b.tab;
        let drag = b.drag.take();
        let origin = b.grid;
        let hit = self.hit(self.mouse).unwrap_or("");
        let bag = hit.starts_with("bag ");
        let target = index::<usize>(hit, "bank-tab ");
        let grid = hit == "bank-grid" || hit.starts_with("bank-item ");
        let on_booth = hit == "booth-grid" || hit.starts_with("booth-item ");
        if on_booth && drag.is_some() {
            return false;
        }
        let (from, stack) = if let Some((i, s)) = drag {
            (BankSlot::Tab(tab, i), s)
        } else if (grid || target.is_some())
            && let Some(Spot::Bag(i)) = self.drag
            && let Some(s) = self.inv.bag[i]
        {
            self.drag = None;
            (BankSlot::Bag(i), s)
        } else {
            return false;
        };
        let to = if let Some(i) = target {
            let Some(t) = self.bank.as_ref().and_then(|b| b.data.tabs.get(i)) else {
                return true;
            };
            let Some(cell) = t.free_spot(stack.id) else {
                self.refuse("bank_full");
                return true;
            };
            BankSlot::Tab(i, cell)
        } else if grid {
            BankSlot::Tab(tab, self.grid_drop(stack.id, origin, SIDE, SIDE))
        } else if bag {
            BankSlot::Bag(self.drop_cell(stack.id))
        } else {
            return true;
        };
        self.bank_move(from, to, stack);
        true
    }

    /// Moves `stack` at once, and asks the server to, which answers with how things lie.
    fn bank_move(&mut self, from: BankSlot, to: BankSlot, stack: Stack) {
        if self.trade.is_some() {
            return self.refuse("trade_first");
        }
        let Some(b) = &mut self.bank else { return };
        let mut tabs = b.data.tabs.clone();
        let mut inv = self.inv;
        match from {
            BankSlot::Bag(i) => inv.bag[i] = None,
            BankSlot::Tab(t, i) => tabs[t].slots[i] = None,
        }
        let fits = match to {
            BankSlot::Bag(i) => inv.fits(i, stack.id),
            BankSlot::Tab(t, i) => tabs[t].fits(i, stack.id, None),
        };
        if !fits {
            return;
        }
        match to {
            BankSlot::Bag(i) => inv.bag[i] = Some(stack),
            BankSlot::Tab(t, i) => tabs[t].slots[i] = Some(stack.into()),
        }
        (b.data.tabs, self.inv) = (tabs, inv);
        self.bank_acts.push(BankAction::Move {
            from,
            to,
            stack: stack.into(),
        });
    }

    /// With the warehouse open, a right click puts what's in the bag in the open tab, and what's
    /// in the tab in the bag; false if it is on neither.
    pub(super) fn bank_right_click(&mut self) -> bool {
        let Some(b) = &self.bank else { return false };
        let tab = b.tab;
        let (from, stack, to) = if let Some((i, stack)) = self.bank_item() {
            let to = self.inv.free_spot(stack.id).map(BankSlot::Bag);
            (
                BankSlot::Tab(tab, i),
                stack,
                to.ok_or_else(|| self.bag_full_line(stack.id)),
            )
        } else if let Some(Spot::Bag(i)) = self.spot_at(self.mouse)
            && let Some(stack) = self.inv.bag[i]
            && !self.reserved(i)
        {
            let to = b.data.tabs[tab].free_spot(stack.id);
            let to = to.map(|cell| BankSlot::Tab(tab, cell));
            (
                BankSlot::Bag(i),
                stack,
                to.ok_or_else(|| "bank_full".into()),
            )
        } else {
            return false;
        };
        match to {
            _ if self.booth_locked(from) => self.refuse("booth_locked"),
            Ok(to) => self.bank_move(from, to, stack),
            Err(why) => self.refuse(why),
        }
        true
    }

    fn bank_tab_in_use(&self) -> bool {
        self.bank
            .as_ref()
            .is_some_and(|b| (0..SIDE * SIDE).any(|i| self.booth_locked(BankSlot::Tab(b.tab, i))))
    }
}
