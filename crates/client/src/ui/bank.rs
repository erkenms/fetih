use super::*;
use net::{BANK_SIDE as SIDE, Bank, BankAction, BankSlot};

const QUILL: &str = "data/ItemMinIcon/711383.dds";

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
        if self.booth.is_some()
            && let Some(c) = self.controls.get_mut("0-bank")
        {
            c.pos = Vec2::new(582.0, 45.0);
            self.offsets.remove("bank");
        } else if let Some(c) = self.controls.get_mut("0-bank") {
            c.pos = Vec2::new(32.0, 45.0);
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

    pub fn update_bank(&mut self, data: Bank) {
        let Some(b) = &mut self.bank else { return };
        if data.tabs.len() > b.data.tabs.len() {
            b.drag = None;
            if self.chat_focus == ChatFocus::BankName {
                self.chat_focus = ChatFocus::None;
            }
            b.tab = data.tabs.len() - 1;
            b.buying = false;
            b.name = TextInput::new(net::TAB_NAME);
        }
        b.data = data;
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
        if self.bank.take().is_some() && self.booth.is_none() && std::mem::take(&mut self.shop_bag)
        {
            self.bag = false;
        }
        if matches!(self.chat_focus, ChatFocus::BankName | ChatFocus::BankSilver) {
            self.chat_focus = ChatFocus::None;
        }
    }

    pub(super) fn bank_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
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
                self.pill.width(&t.name).max(30.) + if i == b.tab { 25. } else { 0. }
            };
            tabs.push((place(width), width));
        }
        let plus = (tabs.len() < net::BANK_TABS).then(|| place(20.));
        let grid = at + Vec2::new(26., cursor.y + 29.);
        let footer = cursor.y + 29. + GRID * SIDE as f32 + 10.;
        let size = Vec2::new(462., footer + 38.);
        self.controls.get_mut("0-bank").unwrap().size = size;
        self.controls.get_mut("bank-silver").unwrap().pos.y = footer;
        self.panel(gfx, f, at, size);
        self.hot.push(("0-bank".into(), at, size, false));
        let buying = b.buying;
        self.title_word(
            gfx,
            f,
            data::text("bank"),
            at + Vec2::new(size.x / 2., 19.),
            (300., 18.),
            arena::GOLD,
            dpi,
        );
        let balance = data::text("bank_balance").replace("%s", &data::number(b.data.silver));
        self.font.draw(
            gfx,
            f,
            &balance,
            at + Vec2::new(26., footer + 4.),
            PX,
            WHITE,
            dpi,
        );
        let mut button = |key: &str, x, y, w, label: &str| {
            let pos = at + Vec2::new(x, y);
            let down = self.down.as_deref() == Some(key);
            let size = self.pill.draw(gfx, f, pos, w, label, Look::held(down), dpi);
            self.hot.push((key.into(), pos, size, true));
        };
        button(
            "bank-deposit",
            310.,
            footer,
            62.,
            data::text("bank_deposit"),
        );
        button(
            "bank-withdraw",
            376.,
            footer,
            60.,
            data::text("bank_withdraw"),
        );
        for (i, (pos, width)) in tabs.into_iter().enumerate() {
            let active = i == b.tab;
            let held = self.down.as_deref() == Some(format!("bank-tab {i}").as_str());
            let label = &b.data.tabs[i].name;
            let size = self.pill.draw(
                gfx,
                f,
                at + pos,
                width,
                if active { "" } else { label },
                if active { Look::On } else { Look::held(held) },
                dpi,
            );
            self.hot
                .push((format!("bank-tab {i}"), at + pos, size, true));
            if !active {
                continue;
            }
            let icon = at + pos + Vec2::new(width - 29., 1.);
            if editing {
                let c = self.controls.get_mut("bank-name").unwrap();
                c.pos = pos + Vec2::new(4., 2.);
                if let Some(path) = self.picture("auctionlstcheck", 0).map(str::to_owned) {
                    self.pic(gfx, f, &path, icon + Vec2::new(3., 3.));
                }
                self.hot
                    .push(("bank-rename".into(), icon, Vec2::splat(21.), true));
            } else {
                let x = ((width - 25. - self.title.width(label, 13.)) / 2.).round();
                self.title
                    .draw(gfx, f, label, at + pos + Vec2::new(x, 4.), 13., WHITE, dpi);
                if gfx.texture_size(QUILL).is_some() {
                    f.quad(QUILL, icon, Vec2::splat(20.), [1., 0., 0., 1.], WHITE);
                }
                self.hot
                    .push(("bank-edit".into(), icon, Vec2::splat(21.), true));
            }
        }
        if let Some(pos) = plus
            && let Some(path) = self
                .picture(
                    "task_plusbtn",
                    (b.buying || self.down.as_deref() == Some("bank-buy")) as usize,
                )
                .map(str::to_owned)
        {
            self.pic(gfx, f, &path, at + pos + Vec2::new(0., 2.));
            self.hot
                .push(("bank-buy".into(), at + pos, Vec2::new(20., 22.), true));
        }
        self.item_grid(gfx, f, grid, SIDE, SIDE);
        self.hot.push((
            "bank-grid".into(),
            grid,
            Vec2::splat(GRID * SIDE as f32),
            false,
        ));
        let fields = [
            ("bank-name", b.name.clone(), ChatFocus::BankName),
            ("bank-silver", b.amount.clone(), ChatFocus::BankSilver),
        ];

        let drag = b.drag;
        let tab = b.tab;
        let len = b.data.tabs[tab].slots.len();
        self.bank.as_mut().unwrap().grid = grid;
        self.close_button(gfx, f, "bank-close", at + Vec2::new(414., 12.));
        let look = if self.bank_tab_in_use() {
            Look::Off
        } else {
            Look::Up
        };
        let place = (at + Vec2::new(436. - arena::SMALL.x, 37.), arena::SMALL);
        let word = data::text("bag_tidy");
        self.word_button(gfx, f, "bank-tidy", place, word, look, dpi);
        for i in 0..len {
            let s = self.bank.as_ref().unwrap().data.tabs[tab].slots[i];
            let Some(stack) = s.map(Stack::from) else {
                continue;
            };
            let id = stack.id;
            if drag.is_some_and(|(j, _)| i == j) {
                continue;
            }
            let pos = grid + cell_pos(i, SIDE) * GRID;
            let size = footprint(id);
            let key = format!("bank-item {i}");
            self.hot.push((key.clone(), pos, size, false));
            self.grid_item(
                gfx,
                f,
                stack,
                pos,
                size,
                !self.dragging() && self.hit(self.mouse) == Some(&key),
            );
            if self.booth_locked(BankSlot::Tab(tab, i)) {
                let (lp, ls) = grid_rect(f, pos, size);
                kit::fill(gfx, f, lp, ls, [0.0, 0.0, 0.0, 0.45]);
                kit::outline(gfx, f, lp, ls, kit::BRASS);
            }
        }
        if let Some(stack) = self.bank_drag().or_else(|| match self.drag {
            Some(Spot::Bag(i)) => self.inv.bag[i],
            _ => None,
        }) && self
            .hit(self.mouse)
            .is_some_and(|k| k == "bank-grid" || k.starts_with("bank-item "))
        {
            let cell = self.grid_drop(stack.id, grid, SIDE, SIDE);
            let fits =
                self.bank.as_ref().unwrap().data.tabs[tab].fits(cell, stack.id, drag.map(|d| d.0));
            let pos = grid + cell_pos(cell, SIDE) * GRID;
            Self::drop_preview(
                gfx,
                f,
                pos,
                footprint(stack.id),
                if fits { FITS } else { BLOCKED },
            );
        }
        for (key, input, focus) in fields.into_iter().skip(usize::from(!editing)) {
            let input = if focus == ChatFocus::BankSilver {
                input.grouped()
            } else {
                input
            };
            kit::inset(gfx, f, self.at(key).unwrap(), self.size(key));
            self.draw_field(
                gfx,
                f,
                key,
                Some(&input),
                self.chat_focus == focus,
                dpi,
                now,
            );
        }
        if buying {
            self.confirm(
                gfx,
                f,
                dpi,
                "0-bank",
                &data::text("bank_buy").replace("%s", &data::number(net::TAB_PRICE)),
                ["bank-ok", "bank-cancel"],
            );
        }
    }

    pub(super) fn bank_item(&self) -> Option<(usize, Stack)> {
        let b = self.bank.as_ref()?;
        let i: usize = self
            .hit(self.mouse)?
            .strip_prefix("bank-item ")?
            .parse()
            .ok()?;
        let stack = b.data.tabs[b.tab].slots.get(i).copied().flatten()?;
        Some((i, stack.into()))
    }

    pub(super) fn bank_drag(&self) -> Option<Stack> {
        Some(self.bank.as_ref()?.drag?.1)
    }

    pub(super) fn bank_click(&mut self, key: &str) {
        let item = self.bank_item();
        let Some(b) = &mut self.bank else { return };
        if let Some(i) = key
            .strip_prefix("bank-tab ")
            .and_then(|i| i.parse::<usize>().ok())
        {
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
                b.name = TextInput::new(net::TAB_NAME);
                b.name.insert(&b.data.tabs[b.tab].name);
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
            "bank-buy" => b.buying = !b.buying,
            "bank-cancel" => b.buying = false,
            "bank-ok" if b.buying => {
                b.buying = false;
                self.bank_acts.push(BankAction::Buy {
                    number: b.data.tabs.len() + 1,
                });
            }
            "bank-deposit" | "bank-withdraw" => {
                let deposit = key == "bank-deposit";
                let has = if deposit { self.silver } else { b.data.silver };
                // Asking for more than there is moves it all.
                let amount = b.amount.text.parse::<u64>().unwrap_or(0);
                let amount = amount.min(has.into()) as u32;
                if amount == 0 {
                    let empty = b.amount.text.is_empty() || has > 0;
                    self.refuse(if empty { "bank_amount" } else { "no_silver" });
                    return;
                }
                self.bank_acts.push(if deposit {
                    BankAction::Deposit(amount)
                } else {
                    BankAction::Withdraw(amount)
                });
                b.amount = TextInput::new(10);
            }
            _ => {
                if let Some((i, _)) = item {
                    let slot = BankSlot::Tab(b.tab, i);
                    if self
                        .booth
                        .as_ref()
                        .is_some_and(|bt| bt.data.mine && bt.data.locked.contains(&slot))
                    {
                        self.refuse("booth_locked");
                        return;
                    }
                }
                b.drag = item;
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
        let target = hit
            .strip_prefix("bank-tab ")
            .and_then(|i| i.parse::<usize>().ok());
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
            (BankSlot::Tab(tab, i), stack, to.ok_or("bag_full"))
        } else if let Some(Spot::Bag(i)) = self.spot_at(self.mouse)
            && let Some(stack) = self.inv.bag[i]
            && !self.offered(i)
        {
            let to = b.data.tabs[tab].free_spot(stack.id);
            let to = to.map(|cell| BankSlot::Tab(tab, cell));
            (BankSlot::Bag(i), stack, to.ok_or("bank_full"))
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
