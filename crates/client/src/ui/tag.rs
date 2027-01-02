//! What hangs over a head: a hero's name, marks, life and mana, a monster's name and life. Every
//! length is in units of one scale, rounded to whole pixels, so all of it grows as one and lies
//! the same at any zoom.

use super::*;
use crate::argb;
use data::Might;

/// Two corners.
pub type Rect = (Vec2, Vec2);

const LIFE: Vec2 = Vec2::new(78.0, 7.0);
const MANA: f32 = 3.0;
/// How far the bar reaches down over the head, and the name keeps from the bar.
const SINK: f32 = 4.0;
const GAP: f32 = 4.0;
const FLAG: Vec2 = Vec2::new(22.0, 14.0);
/// The nobility left of the name and the bar, the flower right of them, the face beyond.
const MARK: f32 = 28.0;

const EDGE: u32 = 0xe0080605;
const EMPTY: u32 = 0xc0201816;
const BLOOD: u32 = 0xffc81c16;
/// What a blow just took.
const LOST: u32 = 0xfff4dca4;
const SHIELD: u32 = 0xffa8d4ee;
const WATER: u32 = 0xff3a86e0;

/// `ShowLife`'s, and that of who leads a camp.
const COMMON: Vec2 = Vec2::new(50.0, 4.0);
const LEADER: Vec2 = Vec2::new(66.0, 6.0);

/// A boss's frame: the picture, its size, the opening in it, and how wide that hangs.
struct Bronze {
    art: &'static str,
    size: Vec2,
    hole: [f32; 4],
    wide: f32,
}

const BOSS: [Bronze; 3] = [
    Bronze {
        art: "art/boss_bar_1.png",
        size: Vec2::new(2106.0, 314.0),
        hole: [238.0, 57.0, 1867.0, 211.0],
        wide: 176.0,
    },
    Bronze {
        art: "art/boss_bar_2.png",
        size: Vec2::new(2096.0, 447.0),
        hole: [306.0, 181.0, 1790.0, 302.0],
        wide: 200.0,
    },
    Bronze {
        art: "art/boss_bar_3.png",
        size: Vec2::new(2138.0, 541.0),
        hole: [303.0, 281.0, 1835.0, 393.0],
        wide: 232.0,
    },
];

#[derive(Clone, Copy)]
pub struct Scale {
    pub grown: f32,
    pub dpi: f32,
    /// Between two zooms nothing keeps to whole pixels.
    pub sliding: bool,
}

impl Scale {
    pub fn px(self, units: f32) -> f32 {
        let v = units * self.grown * self.dpi;
        (if self.sliding { v } else { v.round().max(1.0) }) / self.dpi
    }

    fn half(self, v: f32) -> f32 {
        let v = v * self.dpi / 2.0;
        (if self.sliding { v } else { v.round() }) / self.dpi
    }

    /// The top of a name over what reaches up to `foot`.
    pub fn name_top(self, foot: f32, gap: f32) -> f32 {
        foot - self.px(gap) - self.px(PX)
    }
}

/// Shares of the full life and mana.
#[derive(Clone, Copy)]
pub struct Life {
    pub max: u32,
    pub life: f32,
    pub shield: f32,
    pub mana: f32,
    /// The steed's vigor, its colour, and how much it shows.
    pub vigor: Option<(f32, [f32; 4], f32)>,
}

pub struct HeroTag<'a> {
    pub name: &'a str,
    pub colors: [u32; 2],
    pub flag: Option<&'a str>,
    /// Its tier, and whether a woman has it.
    pub noble: (usize, bool),
    pub flower: Option<net::FlowerMark>,
    pub face: Option<(u32, u16)>,
    /// None of the dead.
    pub life: Option<Life>,
}

/// Where a monster's bar lies, its frame and all, the life in it, and the top of its name.
pub struct MonsterTag {
    pub frame: Rect,
    life: (Vec2, Vec2),
    pub top: Vec2,
}

/// A colour as it is on the screen, `0xAARRGGBB`.
fn ink(c: u32) -> [f32; 4] {
    let [r, g, b, a] = argb(c);
    let [r, g, b, _] = kit::on_screen([r, g, b].map(|c| c * 255.0));
    [r, g, b, a]
}

/// A fill with light along its top and shade along its foot.
fn pour(pen: &mut Pen, s: Scale, at: Vec2, size: Vec2, color: u32) {
    if size.x <= 0.0 {
        return;
    }
    pen.fill(at, size, ink(color));
    let light = s.px(size.y / s.grown * 0.3);
    pen.fill(at, size.with_y(light), [1.0, 0.8, 0.6, 0.16]);
    pen.fill(
        at + Vec2::Y * (size.y - light),
        size.with_y(light),
        [0.0, 0.0, 0.0, 0.3],
    );
}

/// A strong line across the bar at each 1000, and at each 100 a weak one in its upper half.
fn ticks(pen: &mut Pen, s: Scale, (at, size): (Vec2, Vec2), full: f32, hundreds: bool) {
    let line = pen.f.hairline();
    let mut mark = |step: f32, width: f32, height: f32, alpha: f32| {
        for i in 1..(full / step).ceil() as u32 {
            let x = at.x + pen.snap(size.x * i as f32 * step / full) - s.half(width);
            let size = Vec2::new(width, height);
            pen.fill(Vec2::new(x, at.y), size, [0.0, 0.0, 0.0, alpha]);
        }
    };
    if hundreds && size.x * s.dpi * 100.0 / full >= 3.0 {
        mark(100.0, line, s.px(size.y / s.grown * 0.5), 0.6);
    }
    let step = if full > 40_000.0 { 10_000.0 } else { 1000.0 };
    let width = if hundreds { s.px(1.5) } else { line };
    mark(step, width, size.y, 0.85);
}

impl Ui {
    /// The corners of a hero's bar, and of its flag and name.
    fn hero_rows(&self, s: Scale, name: &str, flag: bool, head: Vec2) -> [Rect; 2] {
        let edge = s.px(1.0);
        let size = Vec2::new(
            s.px(LIFE.x) + 2.0 * edge,
            s.px(LIFE.y) + s.px(MANA) + 3.0 * edge,
        );
        let at = Vec2::new(head.x - s.half(size.x), head.y + s.px(SINK) - size.y);
        let flag = if flag { s.px(FLAG.x) + s.px(GAP) } else { 0.0 };
        let wide = flag + self.role_name_width(name, s.px(PX));
        let row = Vec2::new(head.x - s.half(wide), s.name_top(at.y, GAP));
        [(at, at + size), (row, row + Vec2::new(wide, s.px(PX)))]
    }

    /// What a hero's tag covers, its marks too.
    pub fn hero_box(&self, s: Scale, tag: &HeroTag, head: Vec2) -> Rect {
        let [bar, row] = self.hero_rows(s, tag.name, tag.flag.is_some(), head);
        let (mut from, mut to) = (bar.0.min(row.0), bar.1.max(row.1));
        let mark = s.px(GAP) + s.px(MARK);
        let left = u8::from(tag.noble.0 > 0) + u8::from(tag.face.is_some());
        from.x -= f32::from(left) * mark;
        to.x += f32::from(u8::from(tag.flower.is_some())) * mark;
        (from, to)
    }

    /// The top of a hero's name.
    pub fn hero_top(&self, s: Scale, head: Vec2) -> Vec2 {
        let [_, row] = self.hero_rows(s, "", false, head);
        Vec2::new(head.x, row.0.y)
    }

    /// Draws the bar always, and with `named` the rest.
    pub fn hero_tag(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        s: Scale,
        tag: &HeroTag,
        head: Vec2,
        named: bool,
        now: f64,
    ) {
        let [bar, row] = self.hero_rows(s, tag.name, tag.flag.is_some(), head);
        let pen = &mut Pen::new(gfx, f, s.dpi);
        if let Some(life) = tag.life {
            self.hero_life(pen, s, bar, life);
        }
        if !named {
            return;
        }
        let mut x = row.0.x;
        if let Some(country) = tag.flag {
            let size = Vec2::new(s.px(FLAG.x), s.px(FLAG.y));
            let y = row.0.y - s.half(size.y - s.px(PX));
            flag::draw(pen, country, Vec2::new(x, y), size);
            x += size.x + s.px(GAP);
        }
        let side = s.px(MARK);
        let y = row.0.y + s.half(bar.1.y - row.0.y - side);
        let mut left = bar.0.x.min(row.0.x);
        let (noble, woman) = tag.noble;
        if noble > 0 {
            left -= s.px(GAP) + side;
            nobility::badge(pen, Vec2::new(left, y), side, noble, woman);
        }
        if let Some((body, face)) = tag.face {
            let path = profile::face(body, face);
            if pen.gfx.texture_size(&path).is_some() {
                left -= s.px(GAP) + side;
                pen.f.sprite(&path, Vec2::new(left, y), Vec2::splat(side));
            }
        }
        if let Some(mark) = tag.flower {
            let right = bar.1.x.max(row.1.x) + s.px(GAP);
            gifts::flower_mark(pen, mark, Vec2::new(right, y), side, now);
        }
        let [color, shadow] = tag.colors.map(argb);
        let name = tag.name;
        self.role_name(pen, name, color, shadow, Vec2::new(x, row.0.y), s.px(PX));
    }

    /// The shield goes on where life ends; what is over a full bar squeezes both.
    fn hero_life(&self, pen: &mut Pen, s: Scale, (from, to): Rect, of: Life) {
        let edge = s.px(1.0);
        pen.fill(from, to - from, ink(EDGE));
        let at = from + edge;
        let size = Vec2::new(to.x - from.x - 2.0 * edge, s.px(LIFE.y));
        let part = |pen: &Pen, size: Vec2, share: f32| {
            size.with_x(pen.snap(size.x * share.clamp(0.0, 1.0)))
        };
        let whole = (of.life + of.shield).max(1.0);
        pen.fill(at, size, ink(EMPTY));
        let both = part(pen, size, (of.life + of.shield) / whole);
        let life = part(pen, size, of.life / whole);
        pour(pen, s, at, life, BLOOD);
        let rest = both - life.with_y(0.0);
        pour(pen, s, at + Vec2::X * life.x, rest, SHIELD);
        ticks(pen, s, (at, size), of.max as f32 * whole, true);
        let at = at + Vec2::Y * (size.y + edge);
        let size = size.with_y(s.px(MANA));
        pen.fill(at, size, ink(EMPTY));
        let mana = part(pen, size, of.mana);
        pen.fill(at, mana, ink(WATER));
        if let Some((share, color, shown)) = of.vigor {
            let faded = |[r, g, b, a]: [f32; 4]| [r, g, b, a * shown];
            let at = at + Vec2::Y * (size.y + edge);
            let wide = Vec2::new(to.x - from.x, size.y + edge);
            pen.fill(Vec2::new(from.x, at.y), wide, faded(ink(EDGE)));
            let vigor = part(pen, size, share);
            pen.fill(at, vigor, faded(color));
        }
    }

    pub fn monster_tag(&self, s: Scale, might: Might, head: Vec2) -> MonsterTag {
        let foot = head.y - s.px(4.0);
        let (size, before, after) = match might {
            Might::Common => (COMMON, Vec2::ONE, Vec2::ONE),
            Might::Leader => (LEADER, Vec2::splat(3.0), Vec2::splat(3.0)),
            Might::Boss(tier) => {
                let of = &BOSS[tier];
                let [x0, y0, x1, y1] = of.hole;
                let scale = of.wide / (x1 - x0);
                (
                    Vec2::new(of.wide, (y1 - y0) * scale),
                    Vec2::new(x0, y0) * scale,
                    (of.size - Vec2::new(x1, y1)) * scale,
                )
            }
        };
        let px = |v: Vec2| Vec2::new(s.px(v.x), s.px(v.y));
        let (size, before, after) = (px(size), px(before), px(after));
        let at = Vec2::new(head.x - s.half(size.x), foot - after.y - size.y);
        let frame = (at - before, at + size + after);
        MonsterTag {
            frame,
            life: (at, size),
            top: Vec2::new(head.x, s.name_top(frame.0.y, GAP)),
        }
    }

    /// `life` is what it has, what it had a moment ago, and all it can have.
    pub fn monster_life(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        s: Scale,
        might: Might,
        tag: &MonsterTag,
        [life, shown, max]: [f32; 3],
    ) {
        let pen = &mut Pen::new(gfx, f, s.dpi);
        let (at, size) = tag.life;
        let (from, to) = tag.frame;
        match might {
            Might::Common => pen.fill(from, to - from, ink(EDGE)),
            Might::Leader => leader_frame(pen, s, tag.frame),
            Might::Boss(_) => {
                // Under the edges of the opening too.
                let under = Vec2::splat(s.px(1.0));
                pen.fill(at - under, size + 2.0 * under, ink(0xff100b09));
            }
        }
        let part = |share: f32| size.with_x(pen.snap(size.x * share.clamp(0.0, 1.0)));
        let (shown, left) = (part(shown / max), part(life / max));
        if might == Might::Common {
            pen.fill(at, size, ink(EMPTY));
        }
        pen.fill(at, shown, ink(LOST));
        pour(pen, s, at, left, BLOOD);
        if might != Might::Common {
            ticks(pen, s, (at, size), max, false);
        }
        let Might::Boss(tier) = might else { return };
        if pen.gfx.texture_size(BOSS[tier].art).is_some() {
            pen.f.sprite(BOSS[tier].art, from, to - from);
        }
        let px = s.px(PX);
        let number = (life as u32).to_string();
        let wide = self.role_name_width(&number, px);
        let at = at + (size - Vec2::new(wide, px)) / 2.0;
        let at = pen.f.snap_point(at);
        pen.ringed(&self.font, &number, at, px, WHITE, BLACK);
    }
}

/// A thin bronze edge with a stud at each end.
fn leader_frame(pen: &mut Pen, s: Scale, (from, to): Rect) {
    const LIT: u32 = 0xffc9a468;
    const DIM: u32 = 0xff7d5c31;
    let (edge, size) = (s.px(1.0), to - from);
    for (x, out) in [(from.x, -1.0), (to.x, 1.0)] {
        for (reach, high, color) in [
            (4.0, 4.0, EDGE | 0xff000000),
            (3.0, 2.0, DIM),
            (1.0, 1.0, LIT),
        ] {
            let (wide, high) = (s.px(reach), s.px(high));
            let x = if out < 0.0 { x - wide + edge } else { x - edge };
            let y = from.y + s.half(size.y - high);
            pen.fill(Vec2::new(x, y), Vec2::new(wide, high), ink(color));
        }
    }
    pen.fill(from, size, ink(EDGE | 0xff000000));
    let (at, size) = (from + edge, size - 2.0 * edge);
    pen.fill(at, size, ink(DIM));
    pen.fill(at, size.with_y(edge), ink(LIT));
    pen.fill(at, size.with_x(edge), ink(LIT));
    pen.fill(at + edge, size - 2.0 * edge, ink(0xff100b09));
}
