//! Game windows: rows of controls drawn with the client's own art.

use std::ops::Range;

use glam::Vec2;
use winit::keyboard::KeyCode;

use crate::gfx::{Frame, Gfx};
use crate::gm::Action;
use crate::kit::{self, BRASS, BRASS_DARK, CREAM, Pill};
use crate::text::PX;
use crate::ui::{TextInput, Ui};

pub(crate) const ROW: f32 = 24.0;
pub(crate) const PAD: f32 = 14.0;
pub(crate) const TITLE: f32 = 32.0;
/// How far what is in a window stands from its bottom.
const FOOT: f32 = 13.0;
const GAP: f32 = 5.0;
const LABEL: f32 = 78.0;
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// The light blue box in a window (`SmallwindowBG`), its corner, and the well of its scroll bar.
const BOX: (Vec2, Vec2) = (Vec2::new(12.0, 31.0), Vec2::new(387.0, 235.0));
const WELL: (Vec2, Vec2) = (Vec2::new(369.0, 35.0), Vec2::new(379.0, 229.0));
const CHOSEN: [f32; 4] = [0.78, 0.69, 0.38, 0.35];
const HOVER: [f32; 4] = [1.0, 1.0, 1.0, 0.08];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Search,
    Outline,
    Name,
    Key,
    Position,
    Respawn,
    Landing,
    Level,
    Amount,
}
const FIELDS: usize = Field::Amount as usize + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum List {
    Picker,
    Outline,
}

#[derive(Clone, Copy)]
pub(crate) enum Icon<'a> {
    None,
    Item(u32),
    Picture(&'a str),
    Mark([f32; 4]),
}

pub(crate) struct Entry<'a> {
    pub label: &'a str,
    pub note: &'a str,
    pub icon: Icon<'a>,
    /// What it does when clicked; a heading does nothing.
    pub action: Option<Action>,
    pub on: bool,
}

/// One row of a window.
pub(crate) enum Row<'a> {
    Heading(&'a str),
    Line(&'a str, String),
    /// Buttons sharing the row.
    Buttons(Vec<(&'a str, Action)>),
    /// A button that shows what it changes, and arrows to the ones beside it.
    Pick {
        label: &'a str,
        value: String,
        action: Action,
        step: Option<[Action; 2]>,
    },
    /// An input, with the button that acts on it.
    Input(&'a str, Field, Option<(&'a str, Action)>),
    /// `at` is how far along the knob is.
    Slider {
        label: &'a str,
        at: f32,
        value: String,
        action: Action,
    },
    /// One of these is on.
    Radios(&'a str, Vec<(&'a str, Action, bool)>),
    Checks(Vec<(&'a str, Action, bool)>),
    /// The part of a list in view, of `total`.
    List {
        list: List,
        total: usize,
        shown: usize,
        entries: Vec<Entry<'a>>,
    },
    /// Pictures side by side, `columns` to a line.
    Grid {
        list: List,
        total: usize,
        shown: usize,
        columns: usize,
        entries: Vec<Entry<'a>>,
    },
    Picture(String, Action),
    /// Frame times in ms.
    Graph(Vec<f32>),
}

const CELL: f32 = 50.0;

impl Row<'_> {
    fn height(&self) -> f32 {
        match self {
            Row::Radios(_, options) => options.len().div_ceil(3) as f32 * 20.0 + GAP,
            Row::Checks(options) => options.len().div_ceil(2) as f32 * 20.0 + GAP,
            Row::List { shown, .. } => *shown as f32 * 20.0 + 10.0 + GAP,
            Row::Grid { shown, columns, .. } => (shown / columns) as f32 * CELL + 10.0 + GAP,
            Row::Picture(..) => 68.0 + GAP,
            Row::Graph(_) => 48.0 + GAP,
            Row::Line(..) => 18.0,
            _ => ROW + GAP,
        }
    }
}

struct Control<A> {
    /// Which of the windows it is on.
    window: usize,
    action: A,
    at: Vec2,
    size: Vec2,
}

struct Scroll {
    list: List,
    at: Vec2,
    size: Vec2,
    /// Entries a notch of the wheel moves.
    step: usize,
}

/// What is on the windows between frames.
pub(crate) struct Board<A = Action> {
    controls: Vec<Control<A>>,
    /// Where each window is, back to front.
    pub windows: Vec<(Vec2, Vec2)>,
    /// Last frame's, to know what a window covers.
    before: Vec<(Vec2, Vec2)>,
    scrolls: Vec<Scroll>,
    offsets: [usize; 2],
    inputs: [TextInput; FIELDS],
    pub focus: Option<Field>,
    pub select_all: bool,
    /// The control the button went down on.
    pub pressed: Option<A>,
}

impl<A> Default for Board<A> {
    fn default() -> Self {
        Self {
            controls: Vec::new(),
            windows: Vec::new(),
            before: Vec::new(),
            scrolls: Vec::new(),
            offsets: [0; 2],
            inputs: std::array::from_fn(|_| TextInput::new(48)),
            focus: None,
            select_all: false,
            pressed: None,
        }
    }
}

fn inside(p: Vec2, at: Vec2, size: Vec2) -> bool {
    p.cmpge(at).all() && p.cmplt(at + size).all()
}

impl<A: Copy + PartialEq> Board<A> {
    pub fn begin(&mut self) {
        self.controls.clear();
        self.scrolls.clear();
        self.before = std::mem::take(&mut self.windows);
    }

    pub fn over(&self, p: Vec2) -> bool {
        self.windows.iter().any(|&(at, size)| inside(p, at, size))
    }

    pub fn over_control(&self, p: Vec2) -> bool {
        self.control_at(p).is_some()
    }

    /// The control under `p`, on the front window there.
    pub fn control_at(&self, p: Vec2) -> Option<A> {
        let window = self
            .windows
            .iter()
            .rposition(|&(at, size)| inside(p, at, size))?;
        self.controls
            .iter()
            .rev()
            .find(|c| c.window == window && inside(p, c.at, c.size))
            .map(|c| c.action)
    }
}

impl Board {
    pub fn value(&self, field: Field) -> &str {
        self.inputs[field as usize].text.trim()
    }

    pub fn set(&mut self, field: Field, value: &str) {
        let input = &mut self.inputs[field as usize];
        if input.text != value {
            input.clear();
            input.insert(value);
        }
    }

    pub fn edit(&mut self, field: Field) {
        (self.focus, self.select_all) = (Some(field), true);
    }

    /// The inputs on the windows, top to bottom.
    pub fn fields(&self) -> Vec<Field> {
        self.controls
            .iter()
            .filter_map(|c| match c.action {
                Action::Edit(field) => Some(field),
                _ => None,
            })
            .collect()
    }

    /// A key for the focused input; whether it changed the text.
    pub fn key(&mut self, code: Option<KeyCode>, text: Option<&str>, select: bool) -> bool {
        let Some(field) = self.focus else {
            return false;
        };
        let input = &mut self.inputs[field as usize];
        let before = input.text.clone();
        match code {
            Some(KeyCode::KeyA) if select => {
                self.select_all = true;
                return false;
            }
            Some(KeyCode::Backspace | KeyCode::Delete) if self.select_all => input.clear(),
            Some(KeyCode::Home | KeyCode::ArrowLeft) if self.select_all => input.home(),
            Some(KeyCode::End | KeyCode::ArrowRight) if self.select_all => input.end(),
            Some(k) if input.edit_key(k) => {}
            _ => {
                let Some(text) = text.filter(|s| s.chars().any(|c| !c.is_control())) else {
                    return false;
                };
                if self.select_all {
                    input.clear();
                }
                input.insert(text);
            }
        }
        self.select_all = false;
        self.inputs[field as usize].text != before
    }

    /// The entries of a list to show.
    pub fn view(&mut self, list: List, total: usize, shown: usize) -> Range<usize> {
        let offset = &mut self.offsets[list as usize];
        *offset = (*offset).min(total.saturating_sub(shown));
        *offset..(*offset + shown).min(total)
    }

    pub fn scroll_to(&mut self, list: List, entry: usize) {
        self.offsets[list as usize] = entry;
    }

    /// Brings `entry` into a view of `shown`.
    pub fn reveal(&mut self, list: List, entry: usize, shown: usize) {
        let offset = &mut self.offsets[list as usize];
        *offset = (*offset).clamp((entry + 1).saturating_sub(shown), entry);
    }

    /// Scrolls the list under `p`.
    pub fn scroll(&mut self, p: Vec2, lines: i32) {
        if let Some(s) = self.scrolls.iter().rev().find(|s| inside(p, s.at, s.size)) {
            let by = -lines as isize * s.step as isize;
            let offset = &mut self.offsets[s.list as usize];
            *offset = offset.saturating_add_signed(by);
        }
    }
}

impl<A: Copy + PartialEq> Board<A> {
    /// How far along the slider `action` is `p`.
    pub fn slide(&self, action: A, p: Vec2) -> Option<f32> {
        let c = self.controls.iter().find(|c| c.action == action)?;
        let track = c.size.x - KNOB;
        Some(((p.x - c.at.x - KNOB / 2.0) / track).clamp(0.0, 1.0))
    }
}

const KNOB: f32 = 15.0;

pub(crate) struct Panel<'a, A = Action> {
    pub ui: &'a Ui,
    pub gfx: &'a mut Gfx,
    pub f: &'a mut Frame,
    pub board: &'a mut Board<A>,
    pub dpi: f32,
}

impl<A: Copy + PartialEq> Panel<'_, A> {
    pub fn text(&mut self, s: &str, at: Vec2, px: f32, color: [f32; 4]) {
        let font = &self.ui.font;
        font.draw(self.gfx, self.f, s, at + Vec2::ONE, px, BLACK, self.dpi);
        font.draw(self.gfx, self.f, s, at, px, color, self.dpi);
    }

    pub fn width(&self, s: &str) -> f32 {
        self.ui.font.width(s, PX)
    }

    /// `s` as much of it as fits in `width`.
    fn cut(&self, s: &str, width: f32) -> String {
        if self.width(s) <= width {
            return s.to_owned();
        }
        let mut cut = s.to_owned();
        while !cut.is_empty() && self.width(&cut) + self.width("…") > width {
            cut.pop();
        }
        cut.truncate(cut.trim_end().len());
        cut + "…"
    }

    fn picture(&mut self, section: &str, frame: usize, at: Vec2) {
        if let Some(path) = self.ui.picture(section, frame) {
            self.ui.pic(self.gfx, self.f, path, at);
        }
    }

    /// Takes clicks, and whether the mouse is over it.
    pub fn control(&mut self, action: A, at: Vec2, size: Vec2) -> bool {
        self.board.controls.push(Control {
            window: self.board.windows.len().saturating_sub(1),
            action,
            at,
            size,
        });
        let covered = self.board.before.get(self.board.windows.len()..);
        inside(self.ui.mouse, at, size)
            && !covered.is_some_and(|w| w.iter().any(|&(a, s)| inside(self.ui.mouse, a, s)))
    }

    /// The window's frame and ground.
    pub fn window(&mut self, at: Vec2, size: Vec2) {
        self.board.windows.push((at, size));
        self.ui.small_window(self.gfx, self.f, at, size);
    }

    /// The part `from` of `SmallwindowBG` at any size, its corners `c` whole.
    fn slice(&mut self, from: (Vec2, Vec2), c: f32, at: Vec2, size: Vec2) {
        let Some(path) = self.ui.picture("smallwindow_smallwindowbg", 0) else {
            return;
        };
        let Some(tex) = self.gfx.texture_size(path) else {
            return;
        };
        let cuts = |lo: f32, hi: f32, len: f32| {
            [
                (0.0, c, lo, lo + c),
                (c, len - 2.0 * c, lo + c + 2.0, lo + c + 3.0),
                (len - c, c, hi - c, hi),
            ]
        };
        for (y, h, v0, v1) in cuts(from.0.y, from.1.y, size.y) {
            for (x, w, u0, u1) in cuts(from.0.x, from.1.x, size.x) {
                let uv = [u0 / tex.x, v0 / tex.y, u1 / tex.x, v1 / tex.y];
                self.f
                    .quad(path, at + Vec2::new(x, y), Vec2::new(w, h), uv, [1.0; 4]);
            }
        }
    }
}

impl Panel<'_> {
    /// A window of `rows` under its title, moved by `grip`; its size.
    pub fn rows(
        &mut self,
        title: &str,
        at: Vec2,
        width: f32,
        rows: Vec<Row>,
        close: Option<Action>,
        grip: Option<Action>,
    ) -> Vec2 {
        let size = Vec2::new(
            width,
            TITLE + rows.iter().map(Row::height).sum::<f32>() + FOOT - GAP,
        );
        self.window(at, size);
        if let Some(grip) = grip {
            self.control(grip, at, Vec2::new(width, TITLE));
        }
        let font = &self.ui.title;
        let px = font
            .fit(title, width - 2.0 * PAD - 36.0, PX + 1.0)
            .min(PX + 1.0);
        let x = ((width - font.width(title, px)) / 2.0).round();
        let pos = at + Vec2::new(x, 11.0);
        font.draw(
            self.gfx,
            self.f,
            title,
            pos + Vec2::ONE,
            px,
            BLACK,
            self.dpi,
        );
        font.draw(self.gfx, self.f, title, pos, px, BRASS, self.dpi);
        if let Some(close) = close {
            self.close(close, at + Vec2::new(width - PAD - 15.0, 11.0));
        }
        let mut y = at.y + TITLE;
        for row in rows {
            let height = row.height();
            self.row(row, Vec2::new(at.x + PAD, y), width - 2.0 * PAD);
            y += height;
        }
        size
    }
}

impl<A: Copy + PartialEq> Panel<'_, A> {
    pub fn close(&mut self, action: A, at: Vec2) {
        let over = self.control(action, at - 3.0, Vec2::splat(21.0));
        self.picture("button5", over as usize, at);
    }
}

impl Panel<'_> {
    fn row(&mut self, row: Row, at: Vec2, width: f32) {
        let text = at + Vec2::Y * 5.0;
        let right = at + Vec2::X * LABEL;
        let room = width - LABEL;
        match row {
            Row::Heading(s) => {
                self.text(s, at + Vec2::Y * 6.0, PX, BRASS);
                let w = self.width(s) + 8.0;
                let line = at + Vec2::new(w, 14.0);
                let size = Vec2::new((width - w).max(0.0), 1.0);
                kit::fill(self.gfx, self.f, line, size, BRASS_DARK);
            }
            Row::Line(label, value) => {
                self.text(label, at + Vec2::Y, PX, BRASS);
                let value = self.cut(&value, width - self.width(label) - 8.0);
                let x = width - self.width(&value);
                self.text(&value, at + Vec2::new(x, 1.0), PX, CREAM);
            }
            Row::Buttons(buttons) => {
                let n = buttons.len() as f32;
                let w = ((width - GAP * (n - 1.0)) / n).floor();
                for (i, (label, action)) in buttons.into_iter().enumerate() {
                    let at = at + Vec2::X * ((w + GAP) * i as f32);
                    self.pill(label, action, at, w, false);
                }
            }
            Row::Pick {
                label,
                value,
                action,
                step,
            } => {
                self.text(label, text, PX, BRASS);
                let side = if step.is_some() { 18.0 } else { 0.0 };
                let value = self.cut(&value, room - 2.0 * side - 14.0);
                self.pill(
                    &value,
                    action,
                    right + Vec2::X * side,
                    room - 2.0 * side,
                    false,
                );
                if let Some([back, next]) = step {
                    self.arrow(back, "button109", right + Vec2::new(2.0, 3.0));
                    self.arrow(next, "button1010", right + Vec2::new(room - 13.0, 3.0));
                }
            }
            Row::Input(label, field, button) => {
                self.text(label, text, PX, BRASS);
                let x = if label.is_empty() { 0.0 } else { LABEL };
                let mut w = width - x;
                if let Some((label, action)) = button {
                    let b = Pill::width(&self.ui.title, label) + 8.0;
                    w -= b + GAP;
                    self.pill(label, action, at + Vec2::X * (width - b), b, false);
                }
                self.input(field, at + Vec2::X * x, w);
            }
            Row::Slider {
                label,
                at: along,
                value,
                action,
            } => {
                self.text(label, text, PX, BRASS);
                self.slider(action, right, room - 48.0, along);
                let x = width - self.width(&value);
                self.text(&value, text + Vec2::X * x, PX, CREAM);
            }
            Row::Radios(label, options) => {
                self.text(label, at + Vec2::Y * 2.0, PX, BRASS);
                let x = if label.is_empty() { 0.0 } else { LABEL };
                let w = (width - x) / 3.0;
                for (i, (label, action, on)) in options.into_iter().enumerate() {
                    let at = at + Vec2::new(x + w * (i % 3) as f32, 20.0 * (i / 3) as f32);
                    self.radio(label, action, at, on);
                }
            }
            Row::Checks(options) => {
                for (i, (label, action, on)) in options.into_iter().enumerate() {
                    let at = at + Vec2::new(width / 2.0 * (i % 2) as f32, 20.0 * (i / 2) as f32);
                    self.check(label, action, at, on);
                }
            }
            Row::List {
                list,
                total,
                shown,
                entries,
            } => {
                let size = Vec2::new(width, shown as f32 * 20.0 + 10.0);
                let w = self.list_box(list, at, size, total, shown, 3);
                for (i, e) in entries.into_iter().enumerate() {
                    self.entry(e, at + Vec2::new(5.0, 5.0 + 20.0 * i as f32), w);
                }
            }
            Row::Grid {
                list,
                total,
                shown,
                columns,
                entries,
            } => {
                let size = Vec2::new(width, (shown / columns) as f32 * CELL + 10.0);
                self.list_box(list, at, size, total, shown, columns);
                for (i, e) in entries.into_iter().enumerate() {
                    let cell = Vec2::new((i % columns) as f32, (i / columns) as f32);
                    let at = at + 5.0 + cell * CELL;
                    let Some(action) = e.action else { continue };
                    let over = self.control(action, at, Vec2::splat(CELL));
                    if let Icon::Picture(path) = e.icon
                        && self.gfx.texture_size(path).is_some()
                    {
                        self.f.sprite(path, at + 2.0, Vec2::splat(CELL - 4.0));
                    }
                    if over || e.on {
                        let line = if e.on { CREAM } else { BRASS };
                        kit::outline(self.gfx, self.f, at, Vec2::splat(CELL), line);
                    }
                }
            }
            Row::Picture(path, action) => {
                let size = Vec2::splat(68.0);
                let over = self.control(action, right, size);
                kit::inset(self.gfx, self.f, right, size);
                if self.gfx.texture_size(&path).is_some() {
                    self.f.sprite(&path, right + 2.0, size - 4.0);
                }
                if over {
                    kit::outline(self.gfx, self.f, right, size, CREAM);
                }
            }
            Row::Graph(times) => {
                let size = Vec2::new(width, 48.0);
                kit::inset(self.gfx, self.f, at, size);
                let steady = 1000.0 / 60.0;
                let bar = (size.x - 2.0) / times.len().max(1) as f32;
                for (i, ms) in times.into_iter().enumerate() {
                    let h = (ms / (4.0 * steady) * (size.y - 2.0)).clamp(1.0, size.y - 2.0);
                    let color = if ms > 2.0 * steady {
                        [0.9, 0.15, 0.1, 1.0]
                    } else if ms > 1.2 * steady {
                        CREAM
                    } else {
                        BRASS_DARK
                    };
                    let at = at + Vec2::new(1.0 + i as f32 * bar, size.y - 1.0 - h);
                    kit::fill(self.gfx, self.f, at, Vec2::new(bar, h), color);
                }
            }
        }
    }

    /// The box of a list and its scroll bar; the room left for an entry.
    fn list_box(
        &mut self,
        list: List,
        at: Vec2,
        size: Vec2,
        total: usize,
        shown: usize,
        step: usize,
    ) -> f32 {
        self.slice(BOX, 5.0, at, size);
        self.board.scrolls.push(Scroll {
            list,
            at,
            size,
            step,
        });
        if total <= shown {
            return size.x - 10.0;
        }
        let well = at + Vec2::new(size.x - 15.0, 5.0);
        let tall = size.y - 10.0;
        self.slice(WELL, 3.0, well, Vec2::new(10.0, tall));
        let offset = self.board.offsets[list as usize] as f32;
        let h = (tall * shown as f32 / total as f32).max(16.0);
        let y = (tall - h) * offset / (total - shown) as f32;
        let knob = well + Vec2::new(2.0, 2.0 + y);
        kit::fill(self.gfx, self.f, knob, Vec2::new(6.0, h - 4.0), BRASS_DARK);
        size.x - 24.0
    }

    fn entry(&mut self, e: Entry, at: Vec2, width: f32) {
        let size = Vec2::new(width, 20.0);
        let Some(action) = e.action else {
            self.text(e.label, at + Vec2::new(3.0, 3.0), PX, BRASS);
            return;
        };
        let over = self.control(action, at, size);
        if e.on {
            kit::fill(self.gfx, self.f, at, size, CHOSEN);
        } else if over {
            kit::fill(self.gfx, self.f, at, size, HOVER);
        }
        let x = match e.icon {
            Icon::None => 5.0,
            Icon::Item(id) => {
                let at = at + Vec2::new(3.0, 0.0);
                let size = Vec2::splat(20.0);
                self.ui.icon_at(self.gfx, self.f, id, at, size, 19.0);
                27.0
            }
            Icon::Picture(path) => {
                if self.gfx.texture_size(path).is_some() {
                    self.f.sprite(path, at + Vec2::X * 3.0, Vec2::splat(20.0));
                }
                27.0
            }
            Icon::Mark(color) => {
                mark(self.f, at + Vec2::new(11.0, 10.0), 5.0, color);
                21.0
            }
        };
        let note = width - self.width(e.note) - 5.0;
        self.text(e.note, at + Vec2::new(note, 3.0), PX, BRASS);
        let label = self.cut(e.label, note - x - 6.0);
        self.text(&label, at + Vec2::new(x, 3.0), PX, CREAM);
    }
}

impl<A: Copy + PartialEq> Panel<'_, A> {
    pub fn pill(&mut self, label: &str, action: A, at: Vec2, width: f32, on: bool) -> f32 {
        let width = if width > 0.0 {
            width
        } else {
            Pill::width(&self.ui.title, label) + 8.0
        };
        let over = self.control(action, at, Vec2::new(width, 22.0));
        let down = on || self.board.pressed == Some(action);
        // The pressed art is bright, so its label is dark.
        let color = match (down, over) {
            (true, _) => [0.0, 0.01, 0.02, 1.0],
            (_, true) => CREAM,
            _ => BRASS,
        };
        let (ui, gfx, f) = (self.ui, &mut *self.gfx, &mut *self.f);
        ui.pill
            .draw_colored(gfx, f, &ui.title, at, width, label, down, color, self.dpi);
        width
    }

    fn arrow(&mut self, action: A, section: &str, at: Vec2) {
        let over = self.control(action, at - Vec2::new(3.0, 3.0), Vec2::new(17.0, 22.0));
        let down = over && self.board.pressed == Some(action);
        self.picture(section, 0, at + Vec2::Y * f32::from(down));
    }

    /// A picture that is a button, its second frame under the mouse.
    pub fn icon(&mut self, section: &str, action: A, at: Vec2, size: Vec2) {
        let over = self.control(action, at, size);
        self.picture(section, over as usize, at);
    }

    /// `label` after its button; how wide both are.
    pub fn radio(&mut self, label: &str, action: A, at: Vec2, on: bool) -> f32 {
        self.option("faction_radio_buttonpic", 15.0, label, action, at, on)
    }

    pub fn check(&mut self, label: &str, action: A, at: Vec2, on: bool) -> f32 {
        self.option("metempsy_checkpic", 12.0, label, action, at, on)
    }

    fn option(
        &mut self,
        section: &str,
        box_size: f32,
        label: &str,
        action: A,
        at: Vec2,
        on: bool,
    ) -> f32 {
        let width = 19.0 + self.width(label);
        let over = self.control(action, at, Vec2::new(width, 18.0));
        let inset = Vec2::splat(((18.0 - box_size) / 2.0).floor());
        self.picture(section, on as usize, at + inset - Vec2::X * inset.x);
        let color = if over || on { CREAM } else { BRASS };
        self.text(label, at + Vec2::new(19.0, 2.0), PX, color);
        width
    }

    /// The crystal on its track, `along` of `width`.
    pub fn slider(&mut self, action: A, at: Vec2, width: f32, along: f32) {
        let over = self.control(action, at, Vec2::new(width, ROW));
        // The track's two ends (it is 1..111 × 7), and the glow between them drawn out.
        if let Some(path) = self.ui.picture("am_sliderbg", 0)
            && let Some(tex) = self.gfx.texture_size(path)
        {
            for (x, w, u0, u1) in [
                (0.0, 10.0, 1.0, 11.0),
                (10.0, width - 20.0, 11.0, 101.0),
                (width - 10.0, 10.0, 101.0, 111.0),
            ] {
                let uv = [u0 / tex.x, 0.0, u1 / tex.x, 7.0 / tex.y];
                let at = at + Vec2::new(x, 9.0);
                self.f.quad(path, at, Vec2::new(w, 7.0), uv, [1.0; 4]);
            }
        }
        let held = self.board.pressed == Some(action);
        let frame = if held { 2 } else { over as usize };
        let x = (along.clamp(0.0, 1.0) * (width - KNOB)).round();
        self.picture("am_slider", frame, at + Vec2::new(x - 3.0, 0.0));
    }
}

impl Panel<'_> {
    fn input(&mut self, field: Field, at: Vec2, width: f32) {
        let size = Vec2::new(width, 22.0);
        let over = self.control(Action::Edit(field), at, size);
        let focused = self.board.focus == Some(field);
        kit::inset(self.gfx, self.f, at, size);
        if focused || over {
            let line = if focused { CREAM } else { BRASS };
            kit::outline(self.gfx, self.f, at, size, line);
        }
        let input = &self.board.inputs[field as usize];
        let (text, cursor) = (input.text.clone(), input.cursor);
        let limit = width - 14.0;
        let all = self.board.select_all;
        let mut start = 0;
        if focused && !all {
            while self.width(&text[start..cursor]) > limit {
                start += text[start..].chars().next().unwrap().len_utf8();
            }
        }
        let mut end = text.len();
        while self.width(&text[start..end]) > limit {
            end = start + text[start..end].char_indices().next_back().unwrap().0;
        }
        let shown = &text[start..end];
        let pos = at + Vec2::new(7.0, 4.0);
        if focused {
            let (x, w, color) = if all && !text.is_empty() {
                (-1.0, self.width(shown) + 2.0, CHOSEN)
            } else {
                (self.width(&text[start..cursor]), 1.0, CREAM)
            };
            let at = pos + Vec2::new(x, -1.0);
            kit::fill(self.gfx, self.f, at, Vec2::new(w, 16.0), color);
        }
        self.text(shown, pos, PX, CREAM);
        if field == Field::Search || field == Field::Outline {
            self.picture("button00", 0, at + Vec2::new(width - 21.0, 1.0));
        }
    }
}

/// A small diamond in a dark edge.
pub(crate) fn mark(f: &mut Frame, at: Vec2, half: f32, color: [f32; 4]) {
    f.diamond(at, Vec2::splat(half + 1.5), [0.0, 0.0, 0.0, 0.85]);
    f.diamond(at, Vec2::splat(half), color);
}
