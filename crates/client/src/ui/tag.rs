//! What hangs over a head: a hero's name, marks, life and mana, a monster's name and life. Every
//! length is in units of one scale, rounded to whole pixels, so all of it grows as one and lies
//! the same at any zoom.

use super::*;
use crate::argb;
use crate::gfx::{Fluid, Soft, Vertex};
use data::Might;

/// Two corners.
pub type Rect = (Vec2, Vec2);

const LIFE: Vec2 = Vec2::new(82.0, 8.0);
const MANA: f32 = 3.0;
/// How far the bar reaches down over the head, and the name keeps from the bar.
const SINK: f32 = 4.0;
const GAP: f32 = 4.0;
/// Across its height; the flag ends the bar on the left.
const FLAG: f32 = 1.5;
/// The nobility left of it all, the flower right.
const MARK: f32 = 28.0;
/// The face over the name of who is pointed at.
const FACE: f32 = 36.0;

const EDGE: u32 = 0xe0080605;

/// `ShowLife`'s, and that of who leads a camp.
const COMMON: Vec2 = Vec2::new(50.0, 4.0);
const LEADER: Vec2 = Vec2::new(66.0, 6.0);

/// How thick the brass round a bar is: a camp leader's, and a boss's by its power.
const LEADER_RAIL: f32 = 1.0;
const BOSS_RAIL: [f32; 2] = [1.5, 2.0];
/// A boss's life, its name in it.
const BOSS: [Vec2; 2] = [Vec2::new(130.0, 12.0), Vec2::new(146.0, 12.0)];
/// The shade over it behind how much life is left, and how far the brass rises under that.
const ABOVE: Vec2 = Vec2::new(60.0, 12.0);
const RISE: f32 = 1.0;

/// The greatest bosses' frame: its size, the opening in it, and the top of its upper rail.
const BEASTS: &str = "art/boss_bar.png";
const BEASTS_SIZE: Vec2 = Vec2::new(1655.0, 276.0);
const BEASTS_HOLE: [f32; 4] = [202.0, 145.0, 1452.0, 231.0];
const BEASTS_RAIL: f32 = 115.0;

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

/// For the shaders, which lose count of more.
fn seconds(now: f64) -> f32 {
    (now / 1000.0 % 3600.0) as f32
}

/// A strong line across the bar at each 1000, and at each 100 a weak one in its upper half.
fn ticks(pen: &mut Pen, s: Scale, (at, size): (Vec2, Vec2), full: f32) {
    let mut mark = |step: f32, width: f32, height: f32, alpha: f32| {
        for i in 1..(full / step).ceil() as u32 {
            let x = at.x + pen.snap(size.x * i as f32 * step / full) - s.half(width);
            let size = Vec2::new(width, height);
            pen.fill(Vec2::new(x, at.y), size, [0.0, 0.0, 0.0, alpha]);
        }
    };
    if size.x * s.dpi * 100.0 / full >= 3.0 {
        mark(100.0, 1.0 / s.dpi, s.px(size.y / s.grown * 0.5), 0.55);
    }
    mark(1000.0, s.px(1.5), size.y, 0.85);
}

impl Ui {
    /// The corners of a hero's bar, and of its name: neither moves for any mark.
    fn hero_rows(&self, s: Scale, name: &str, head: Vec2) -> [Rect; 2] {
        let edge = s.px(1.0);
        let size = Vec2::new(
            s.px(LIFE.x) + 2.0 * edge,
            s.px(LIFE.y) + s.px(MANA) + 3.0 * edge,
        );
        let at = Vec2::new(head.x - s.half(size.x), head.y + s.px(SINK) - size.y);
        let wide = self.role_name_width(name, s.px(PX));
        let row = Vec2::new(head.x - s.half(wide), s.name_top(at.y, GAP));
        [(at, at + size), (row, row + Vec2::new(wide, s.px(PX)))]
    }

    /// A hero's marks, from left to right: the nobility, the flag and the flower.
    fn hero_marks(&self, s: Scale, tag: &HeroTag, [bar, row]: [Rect; 2]) -> [Option<Rect>; 3] {
        let high = bar.1.y - bar.0.y;
        let flag = tag.flag.map(|_| {
            let size = Vec2::new(s.px(high / s.grown * FLAG), high);
            (bar.0 - size.with_y(0.0), bar.0.with_y(bar.1.y))
        });
        let side = Vec2::splat(s.px(MARK));
        let y = row.0.y + s.half(bar.1.y - row.0.y - side.y);
        let left = flag.map_or(bar.0.x, |f| f.0.x).min(row.0.x) - s.px(GAP);
        let right = bar.1.x.max(row.1.x) + s.px(GAP);
        let at = |x: f32| (Vec2::new(x, y), Vec2::new(x, y) + side);
        [
            (tag.noble.0 > 0).then(|| at(left - side.x)),
            flag,
            tag.flower.map(|_| at(right)),
        ]
    }

    /// What a hero's tag covers, its marks too.
    pub fn hero_box(&self, s: Scale, tag: &HeroTag, head: Vec2) -> Rect {
        let rows = self.hero_rows(s, tag.name, head);
        let marks = self.hero_marks(s, tag, rows).into_iter().flatten();
        (rows.into_iter().chain(marks))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
            .unwrap()
    }

    /// The top of a hero's name.
    pub fn hero_top(&self, s: Scale, head: Vec2) -> Vec2 {
        let [_, row] = self.hero_rows(s, "", head);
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
        let rows = self.hero_rows(s, tag.name, head);
        let [bar, row] = rows;
        let pen = &mut Pen::new(gfx, f, s.dpi);
        if let Some(life) = tag.life {
            hero_life(pen, s, bar, life, now);
        }
        if !named {
            return;
        }
        let [noble, flag, flower] = self.hero_marks(s, tag, rows);
        if let (Some((from, to)), Some(country)) = (flag, tag.flag) {
            let edge = Vec2::splat(s.px(1.0));
            pen.fill(from, to - from + edge.with_y(0.0), ink(EDGE));
            flag::draw(
                pen,
                country,
                from + edge,
                to - from - edge * Vec2::new(1.0, 2.0),
            );
        }
        if let Some((from, to)) = noble {
            nobility::badge(pen, from, to.x - from.x, tag.noble.0, tag.noble.1);
        }
        if let (Some((from, to)), Some(mark)) = (flower, tag.flower) {
            gifts::flower_mark(pen, mark, from, to.x - from.x, now);
        }
        if let Some((body, face)) = tag.face {
            let path = profile::face(body, face);
            if pen.gfx.texture_size(&path).is_some() {
                let (side, edge) = (s.px(FACE), s.px(1.0));
                let at = Vec2::new(head.x - s.half(side), row.0.y - s.px(GAP) - side);
                pen.fill(at - edge, Vec2::splat(side + 2.0 * edge), ink(EDGE));
                pen.f.sprite(&path, at, Vec2::splat(side));
            }
        }
        let [color, shadow] = tag.colors.map(argb);
        self.role_name(pen, tag.name, color, shadow, row.0, s.px(PX));
    }

    pub fn monster_tag(&self, s: Scale, might: Might, head: Vec2) -> MonsterTag {
        let even = |size: Vec2, rail: f32| (size, Vec2::splat(rail), Vec2::splat(rail), rail);
        // The beasts' jaws hang down on both sides of the head.
        let (size, before, after, below) = match might {
            Might::Common => even(COMMON, 1.0),
            Might::Leader => even(LEADER, LEADER_RAIL + 1.0),
            Might::Boss(tier) if tier < BOSS.len() => {
                let (size, rail, after, below) = even(BOSS[tier], BOSS_RAIL[tier] + 1.0);
                (size, rail + ABOVE.with_x(0.0), after, below)
            }
            Might::Boss(_) => {
                let [x0, y0, x1, y1] = BEASTS_HOLE;
                let scale = BOSS[0].y / (y1 - y0);
                (
                    Vec2::new(x1 - x0, y1 - y0) * scale,
                    Vec2::new(x0, y0) * scale,
                    (BEASTS_SIZE - Vec2::new(x1, y1)) * scale,
                    3.0,
                )
            }
        };
        let px = |v: Vec2| Vec2::new(s.px(v.x), s.px(v.y));
        let (size, before, after) = (px(size), px(before), px(after));
        let foot = head.y - s.px(SINK) - s.px(below);
        let at = Vec2::new(head.x - s.half(size.x), foot - size.y);
        let frame = (at - before, at + size + after);
        MonsterTag {
            frame,
            life: (at, size),
            top: Vec2::new(head.x, s.name_top(frame.0.y, GAP)),
        }
    }

    /// `life` is what it has, what it had a moment ago, and all it can have. A boss has its name
    /// in its bar.
    pub fn monster_life(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        s: Scale,
        kind: &data::Monster,
        tag: &MonsterTag,
        [life, shown, max]: [f32; 3],
        now: f64,
    ) {
        let pen = &mut Pen::new(gfx, f, s.dpi);
        let (at, size) = tag.life;
        let (from, to) = tag.frame;
        let might = kind.might();
        let level = [life / max, shown / max, seconds(now)];
        let Might::Boss(tier) = might else {
            if might == Might::Leader {
                brass(pen, s, tag.frame);
            } else {
                pen.fill(from, to - from, ink(EDGE));
            }
            pen.f.tube(at, size, Fluid::Blood, level);
            return;
        };
        let plain = tier < BOSS.len();
        let rail = if plain {
            from.y + s.px(ABOVE.y)
        } else {
            from.y + (to.y - from.y) * BEASTS_RAIL / BEASTS_SIZE.y
        };
        shade(pen, s, Vec2::new(tag.top.x, rail));
        if plain {
            let (wide, high) = (s.px(ABOVE.x * 0.6), s.px(RISE));
            let at = Vec2::new(tag.top.x - s.half(wide), rail - high);
            brass(pen, s, (at, at + Vec2::new(wide, high + s.px(3.0))));
            brass(pen, s, (from.with_y(rail), to));
            // The two are one piece.
            let edge = s.px(1.0);
            let joint = Vec2::new(wide - 2.0 * edge, high + pen.f.hairline());
            pen.fill(at + edge, joint, ink(BRASS));
            pen.fill(at + edge, joint.with_y(pen.f.hairline()), ink(LIT));
        }
        // Under the edges of a painted opening too.
        let under = Vec2::splat(if plain { 0.0 } else { s.px(1.0) });
        (pen.f).tube(at - under, size + 2.0 * under, Fluid::Blood, level);
        if !plain && pen.gfx.texture_size(BEASTS).is_some() {
            pen.f.sprite(BEASTS, from, to - from);
        }
        let above = rail - s.px(ABOVE.y + 2.0 * RISE) / 2.0;
        let number = (life as u32).to_string();
        for (words, px, middle) in [
            (&kind.name, s.px(11.0), at.y + size.y / 2.0),
            (&number, s.px(9.0), above),
        ] {
            let wide = self.role_name_width(words, px);
            let at = Vec2::new(from.x + (to.x - from.x - wide) / 2.0, middle - px / 2.0);
            let at = pen.f.snap_point(at);
            pen.ringed(&self.font, words, at, px, kit::CREAM, BLACK);
        }
    }
}

/// The shield goes on where life ends; what is over a full bar squeezes both.
fn hero_life(pen: &mut Pen, s: Scale, (from, to): Rect, of: Life, now: f64) {
    let edge = s.px(1.0);
    let time = seconds(now);
    pen.fill(from, to - from, ink(EDGE));
    let at = from + edge;
    let size = Vec2::new(to.x - from.x - 2.0 * edge, s.px(LIFE.y));
    let whole = (of.life + of.shield).max(1.0);
    let life = of.life / whole;
    pen.f.tube(at, size, Fluid::Blood, [life, life, time]);
    let shield = pen.snap(size.x * of.shield / whole);
    if shield > 0.0 {
        let at = at + Vec2::X * pen.snap(size.x * life);
        let full = [1.0, 1.0, time];
        pen.f.tube(at, size.with_x(shield), Fluid::Shield, full);
    }
    ticks(pen, s, (at, size), of.max as f32 * whole);
    let at = at + Vec2::Y * (size.y + edge);
    let size = size.with_y(s.px(MANA));
    let mana = of.mana.clamp(0.0, 1.0);
    pen.f.tube(at, size, Fluid::Mana, [mana, mana, time]);
    if let Some((share, color, shown)) = of.vigor {
        let faded = |[r, g, b, a]: [f32; 4]| [r, g, b, a * shown];
        let at = at + Vec2::Y * (size.y + edge);
        let wide = Vec2::new(to.x - from.x, size.y + edge);
        pen.fill(Vec2::new(from.x, at.y), wide, faded(ink(EDGE)));
        let vigor = size.with_x(pen.snap(size.x * share));
        pen.fill(at, vigor, faded(color));
    }
}

const LIT: u32 = 0xffe0c489;
const BRASS: u32 = 0xff97733f;
const SHADE: u32 = 0xff50391d;

/// A plain brass edge in a dark line, lit from above.
fn brass(pen: &mut Pen, s: Scale, (from, to): Rect) {
    let (edge, size) = (s.px(1.0), to - from);
    let line = pen.f.hairline();
    pen.fill(from, size, ink(EDGE | 0xff000000));
    let (at, size) = (from + edge, size - 2.0 * edge);
    pen.fill(at, size, ink(BRASS));
    pen.fill(at, size.with_y(line), ink(LIT));
    let foot = at + Vec2::Y * (size.y - line);
    pen.fill(foot, size.with_y(line), ink(SHADE));
}

/// A soft shade on a rail, clear at its top and ends; `foot` is the middle of its foot.
fn shade(pen: &mut Pen, s: Scale, foot: Vec2) {
    let (half, high) = (s.px(ABOVE.x) / 2.0, s.px(ABOVE.y));
    let across = [(-1.0, 0.0), (-0.4, 1.0), (0.4, 1.0), (1.0, 0.0)];
    let down = [(-1.2, 0.0), (-0.7, 0.75), (0.0, 0.92)];
    let corner = |(x, a): (f32, f32), (y, b): (f32, f32)| Vertex {
        pos: [foot.x + x * half, foot.y + y * high, 0.0],
        uv: [0.5; 2],
        color: [0.0, 0.0, 0.0, a * b],
    };
    for x in across.windows(2) {
        for y in down.windows(2) {
            let corners = [(0, 0), (1, 0), (1, 1), (0, 1)];
            let quad = corners.map(|(i, j)| corner(x[i], y[j]));
            pen.f.soft("white", Soft::Over, &quad);
        }
    }
}
