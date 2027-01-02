//! What hangs over a head: a hero's name, marks, life and mana, a monster's name and life. Every
//! length is in units of the interface, rounded to whole pixels: no zoom changes it, and no line
//! of it is now thin, now thick.

use super::*;
use crate::argb;
use data::Might;

/// Two corners.
pub type Rect = (Vec2, Vec2);

const LIFE: Vec2 = Vec2::new(90.0, 9.0);
const MANA: f32 = 3.0;
/// What comes out from behind the rim: thinner than what is in it.
const BELOW: f32 = 2.5;
/// The rim round a bar, and the dark line in it.
const RIM: f32 = 2.0;
/// How far the bar reaches down over the head, and the name keeps from the bar.
const SINK: f32 = 4.0;
const GAP: f32 = 4.0;
/// Across its height; the flag ends the bar on the left.
const FLAG: f32 = 1.5;
/// The nobility left of it all, the flower right.
const MARK: f32 = 28.0;
/// The face over the name of who is pointed at.
const FACE: f32 = 36.0;

const DARK: u32 = 0xff0b0807;
/// Round all of it, off any ground.
const SHADOW: u32 = 0x90000000;
/// A rim's metal at its top and its foot: a hero's, and the brass of who leads a camp.
const BRONZE: [u32; 2] = [0xffaca08a, 0xff54493c];
const BRASS: [u32; 2] = [0xffe0c489, 0xff6e5026];
/// What a blow just took.
const LOST: u32 = 0xfff4dca4;
/// What fills a bar, at its top, its middle, its foot, and in the line under that.
type Fill = [u32; 4];
const BLOOD: Fill = [0xfff2543e, 0xffc42a1c, 0xff8f120c, 0xff450907];
/// A normal monster's, too low for a line under it.
const PLAIN_BLOOD: Fill = [0xffee4a36, 0xffd6301f, 0xffb81f12, 0xffb81f12];
/// The player's own, and its team's.
const OURS: Fill = [0xff78f06c, 0xff52b042, 0xff358a20, 0xff1a4512];
const MANA_FILL: Fill = [0xff58c4ff, 0xff46b2f2, 0xff3a9fe6, 0xff143f5c];
/// The steed's vigor, and that of a winded one.
const VIGOR: Fill = [0xfff2cc68, 0xffd6a03a, 0xffa8741f, 0xff4e3209];
const WINDED: Fill = [0xffa8a29a, 0xff827c75, 0xff5e5954, 0xff2c2926];
const SHIELD: Fill = [0xffffffff, 0xffd2e6f0, 0xffa0bccc, 0xff4d626e];
const EMPTY: [u32; 2] = [0xff0d0a09, 0xff2b2420];

/// `ShowLife`'s, and that of who leads a camp.
const COMMON: Vec2 = Vec2::new(50.0, 4.0);
const LEADER: Vec2 = Vec2::new(66.0, 6.0);

/// A boss's frame: its size, the opening in it for the life and the name, where the rail over that
/// begins, and how wide its middle is. For a shorter bar the rails beside the middle lose a piece:
/// squeezed, they would blur.
struct BossFrame {
    art: &'static str,
    size: Vec2,
    hole: [f32; 4],
    rail: f32,
    middle: f32,
}

const PLAIN: BossFrame = BossFrame {
    art: "art/boss_plain.png",
    size: Vec2::new(1005.0, 221.0),
    hole: [63.5, 96.5, 942.0, 166.5],
    rail: 78.0,
    middle: 465.0,
};
const BEASTS: BossFrame = BossFrame {
    art: "art/boss_beasts.png",
    size: Vec2::new(1050.0, 194.0),
    hole: [134.0, 96.5, 916.0, 150.0],
    rail: 77.0,
    middle: 360.0,
};
/// By a boss's power, its frame and how long its life is.
const BOSS: [(&BossFrame, f32); 3] = [(&PLAIN, 130.0), (&PLAIN, 148.0), (&BEASTS, 172.0)];
/// How high the opening hangs, and how far over the rail the middle of the number is.
const BOSS_LIFE: f32 = 12.0;
const ABOVE: f32 = 5.0;

#[derive(Clone, Copy)]
pub struct Scale {
    pub dpi: f32,
}

impl Scale {
    pub fn px(self, units: f32) -> f32 {
        (units * self.dpi).round().max(1.0) / self.dpi
    }

    fn half(self, v: f32) -> f32 {
        (v * self.dpi / 2.0).round() / self.dpi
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
    /// The steed's vigor, whether it is winded, and how much of this shows.
    pub vigor: Option<(f32, bool, f32)>,
}

pub struct HeroTag<'a> {
    pub name: &'a str,
    pub colors: [u32; 2],
    pub flag: Option<&'a str>,
    /// Its tier, and whether a woman has it.
    pub noble: (usize, bool),
    pub flower: Option<net::FlowerMark>,
    pub face: Option<(u32, u16)>,
    /// The player's own, or a teammate's.
    pub ours: bool,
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

/// A box with its corners cut round.
fn cut(pen: &mut Pen, s: Scale, (from, to): Rect, colors: [u32; 2]) {
    let (corner, size) = (s.px(1.0), to - from);
    let colors = colors.map(ink);
    // A step of one pixel each, so that the corner is round at any scale.
    let steps = (corner * s.dpi).round().max(1.0);
    let wide = corner / steps;
    for i in 0..steps as u32 {
        let (x, y) = (wide * i as f32, corner - wide * i as f32);
        let side = Vec2::new(wide, size.y - 2.0 * y);
        for x in [from.x + x, to.x - x - wide] {
            pen.f.graded(Vec2::new(x, from.y + y), side, colors);
        }
    }
    let middle = size - Vec2::X * (2.0 * corner);
    pen.f.graded(from + Vec2::X * corner, middle, colors);
}

/// What a bar lies in: a rim of `metal` in a shadow, and a dark line in it.
fn rim(pen: &mut Pen, s: Scale, (from, to): Rect, metal: [u32; 2]) {
    let line = Vec2::splat(s.px(1.0));
    cut(pen, s, (from - line, to + line), [SHADOW; 2]);
    cut(pen, s, (from, to), metal);
    pen.fill(from + line, to - from - 2.0 * line, ink(DARK));
}

fn fill(pen: &mut Pen, s: Scale, at: Vec2, size: Vec2, [top, middle, foot, under]: Fill) {
    if size.x <= 0.0 {
        return;
    }
    let line = s.px(1.0);
    let half = pen.snap((size.y - line) / 2.0);
    let low = size.y - line - half;
    pen.f.graded(at, size.with_y(half), [ink(top), ink(middle)]);
    let at = at + Vec2::Y * half;
    pen.f.graded(at, size.with_y(low), [ink(middle), ink(foot)]);
    pen.f.graded(
        at + Vec2::Y * low,
        size.with_y(line),
        [ink(foot), ink(under)],
    );
}

/// The dark of its own colour that what fills a bar begins with, as if it came from under the rim:
/// it fades pixel by pixel, for a wider step would show.
fn begin(pen: &mut Pen, s: Scale, at: Vec2, size: Vec2, of: Fill) {
    let [.., foot, under] = of.map(ink);
    let pixel = 1.0 / s.dpi;
    let wide = (1.5 * s.dpi).round();
    for i in 0..wide.min((size.x * s.dpi).round()) as u32 {
        let alpha = 0.7 * (1.0 - i as f32 / wide).powi(2);
        let dark = [foot, under].map(|[r, g, b, a]| [r, g, b, a * alpha]);
        let at = at + Vec2::X * (pixel * i as f32);
        pen.f.graded(at, size.with_x(pixel), dark);
    }
}

/// A life bar: what it has, and what a blow just took of it.
fn life_bar(pen: &mut Pen, s: Scale, at: Vec2, size: Vec2, of: Fill, [life, shown]: [f32; 2]) {
    let wide = |pen: &Pen, share: f32| size.with_x(pen.snap(size.x * share.clamp(0.0, 1.0)));
    let (has, had) = (wide(pen, life), wide(pen, shown));
    pen.f.graded(at, size, EMPTY.map(ink));
    if had.x > has.x {
        pen.fill(at, had, ink(LOST));
    }
    fill(pen, s, at, has, of);
    begin(pen, s, at, has, of);
}

/// The least between two lines, or they would be a raster.
const APART: f32 = 5.0;

/// A strong line across what is full at each 1000, and weak ones from the top at each 100, or at
/// each 500 where those would be too close.
fn ticks(pen: &mut Pen, s: Scale, (at, size): (Vec2, Vec2), full: f32, max: f32) {
    let far = |step: f32| size.x * step / max >= APART;
    let weak = [100.0, 500.0].into_iter().find(|&step| far(step));
    let weak = weak.map(|step| (step, size.y * 0.5, 0.85));
    let strong = far(1000.0).then_some((1000.0, size.y, 1.0));
    let width = s.px(1.0);
    for (step, high, alpha) in weak.into_iter().chain(strong) {
        for i in 1..(full / step).ceil() as u32 {
            let x = at.x + pen.snap(size.x * i as f32 * step / max) - s.half(width);
            let size = Vec2::new(width, pen.snap(high));
            pen.fill(Vec2::new(x, at.y), size, [0.0, 0.0, 0.0, alpha]);
        }
    }
}

impl Ui {
    /// The corners of a hero's bar, and of its name: neither moves for any mark.
    fn hero_rows(&self, s: Scale, name: &str, head: Vec2) -> [Rect; 2] {
        let edge = s.px(1.0) * RIM;
        let size = Vec2::new(
            s.px(LIFE.x) + 2.0 * edge,
            s.px(LIFE.y) + s.px(MANA) + s.px(1.0) + 2.0 * edge,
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
            let size = Vec2::new(s.px(high * FLAG), high);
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
        let [noble, flag, flower] = self.hero_marks(s, tag, rows);
        let flag = flag.filter(|_| named);
        let line = s.px(1.0);
        // One rim for the flag and the bar, its metal between them.
        let left = flag.map_or(bar.0, |f| f.0);
        let right = match (tag.life, flag) {
            (None, Some((_, to))) => to + Vec2::X * line,
            _ => bar.1,
        };
        if tag.life.is_some() || flag.is_some() {
            rim(pen, s, (left, right), BRONZE);
        }
        if let Some((share, winded, shown)) = tag.life.and_then(|life| life.vigor) {
            let of = if winded { WINDED } else { VIGOR };
            below(pen, s, bar, share, of, shown);
        }
        if let Some(life) = tag.life {
            if flag.is_some() {
                let high = Vec2::new(line, bar.1.y - bar.0.y);
                pen.f.graded(bar.0, high, BRONZE.map(ink));
            }
            hero_life(pen, s, bar, life, tag.ours);
        }
        if !named {
            return;
        }
        if let (Some((from, to)), Some(country)) = (flag, tag.flag) {
            let to = to + Vec2::X * line;
            // One pixel of the dark line: the picture has a dark border of its own.
            let edge = Vec2::splat(line + 1.0 / s.dpi);
            flag::draw(pen, country, from + edge, to - from - 2.0 * edge);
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
                let (side, edge) = (s.px(FACE), s.px(1.0) * RIM);
                let at = Vec2::new(head.x - s.half(side), row.0.y - s.px(GAP) - side);
                rim(pen, s, (at - edge, at + side + edge), BRONZE);
                pen.f.sprite(&path, at, Vec2::splat(side));
            }
        }
        let [color, shadow] = tag.colors.map(argb);
        self.role_name(pen, tag.name, color, shadow, row.0, s.px(PX));
    }

    pub fn monster_tag(&self, s: Scale, might: Might, head: Vec2) -> MonsterTag {
        let even = |size: Vec2, rail: f32| (size, Vec2::splat(rail), Vec2::splat(rail), rail);
        let (size, before, after, below) = match might {
            Might::Common => even(COMMON, 1.0),
            Might::Leader => even(LEADER, RIM),
            Might::Boss(tier) => {
                let (of, long) = BOSS[tier];
                let [x0, y0, x1, y1] = of.hole;
                let scale = BOSS_LIFE / (y1 - y0);
                (
                    Vec2::new(long, BOSS_LIFE),
                    Vec2::new(x0, y0) * scale,
                    (of.size - Vec2::new(x1, y1)) * scale,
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
        let level = [life / max, shown / max];
        let Might::Boss(tier) = might else {
            let blood = if might == Might::Leader {
                rim(pen, s, tag.frame, BRASS);
                BLOOD
            } else {
                pen.fill(from, to - from, ink(DARK));
                PLAIN_BLOOD
            };
            life_bar(pen, s, at, size, blood, level);
            return;
        };
        // Under the edges of the opening too.
        let under = Vec2::splat(s.px(1.0));
        let level = [level[0], level[1], seconds(now)];
        pen.f.tube(at - under, size + 2.0 * under, level);
        boss_frame(pen, BOSS[tier].0, tag.frame);
        let of = BOSS[tier].0;
        let rail = from.y + (to.y - from.y) * of.rail / of.size.y;
        let number = (life as u32).to_string();
        for (words, px, middle) in [
            (&kind.name, s.px(11.0), at.y + size.y / 2.0),
            (&number, s.px(11.0), rail - s.px(ABOVE)),
        ] {
            let wide = self.role_name_width(words, px);
            let at = Vec2::new(from.x + (to.x - from.x - wide) / 2.0, middle - px / 2.0);
            let at = pen.f.snap_point(at);
            pen.ringed(&self.font, words, at, px, kit::CREAM, BLACK);
        }
    }
}

fn boss_frame(pen: &mut Pen, of: &BossFrame, (from, to): Rect) {
    if pen.gfx.texture_size(of.art).is_none() {
        return;
    }
    let (size, all) = (to - from, of.size.x);
    let scale = size.y / of.size.y;
    let side = pen.snap((size.x - of.middle * scale) / 2.0);
    let (kept, middle) = (side / scale, (all - of.middle) / 2.0);
    for (x, wide, u0, u1) in [
        (from.x, side, 0.0, kept),
        (from.x + side, size.x - 2.0 * side, middle, all - middle),
        (to.x - side, side, all - kept, all),
    ] {
        let uv = [u0 / all, 0.0, u1 / all, 1.0];
        let size = size.with_x(wide);
        (pen.f).quad(of.art, from.with_x(x), size, uv, WHITE);
    }
}

/// A bar that comes and goes under a hero's own, for what lasts a while, as if it came from behind
/// the rim.
fn below(pen: &mut Pen, s: Scale, (from, to): Rect, share: f32, of: Fill, shown: f32) {
    let faded = |c: u32| c & 0xffffff | ((shown * 255.0) as u32) << 24;
    let line = s.px(1.0);
    let at = Vec2::new(from.x + 3.0 * line, to.y);
    let size = Vec2::new(to.x - from.x - 6.0 * line, s.px(BELOW));
    let dark = ink(faded(DARK));
    pen.fill(
        at - Vec2::X * line,
        size + Vec2::new(2.0 * line, line),
        dark,
    );
    pen.f.graded(at, size, EMPTY.map(faded).map(ink));
    let has = size.with_x(pen.snap(size.x * share));
    fill(pen, s, at, has, of.map(faded));
    begin(pen, s, at, has, of.map(faded));
    let shade = [0.5 * shown, 0.0].map(|a| [0.0, 0.0, 0.0, a]);
    pen.f.graded(at, size.with_y(s.px(1.0)), shade);
}

/// The shield goes on where life ends; what is over a full bar squeezes both.
fn hero_life(pen: &mut Pen, s: Scale, (from, to): Rect, of: Life, ours: bool) {
    let (line, edge) = (s.px(1.0), s.px(1.0) * RIM);
    let at = from + edge;
    let size = Vec2::new(to.x - from.x - 2.0 * edge, s.px(LIFE.y));
    let whole = (of.life + of.shield).max(1.0);
    let life = of.life / whole;
    let blood = if ours { OURS } else { BLOOD };
    life_bar(pen, s, at, size, blood, [life, life]);
    let shield = pen.snap(size.x * of.shield / whole);
    let after = at + Vec2::X * pen.snap(size.x * life);
    fill(pen, s, after, size.with_x(shield), SHIELD);
    let max = of.max as f32;
    ticks(pen, s, (at, size), max * (of.life + of.shield), max * whole);
    let at = at + Vec2::Y * (size.y + line);
    let size = size.with_y(s.px(MANA));
    pen.f.graded(at, size, EMPTY.map(ink));
    let mana = pen.snap(size.x * of.mana.clamp(0.0, 1.0));
    fill(pen, s, at, size.with_x(mana), MANA_FILL);
    begin(pen, s, at, size.with_x(mana), MANA_FILL);
}
