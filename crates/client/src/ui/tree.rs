//! The passive tree window: `data/tree.toml` on Jiang Hu's window (`JianghuBG`), Star Land's
//! sky behind the tree, panned by dragging and zoomed by the wheel. A node is a ring of Jiang
//! Hu's (`BallFrame`) around a skill's icon, a weapon's or a skill ball's, cut round; a class
//! starts at its hero's silhouette from the creation screen.

use data::{Gift, NodeKind};
use glam::Vec2;
use net::TreeAct;

use std::f32::consts::TAU;

use super::{ChatFocus, Hit, Ui, WHITE};
use crate::gfx::{Frame, Gfx, Soft, Vertex};
use crate::hero::Hero;
use crate::kit::{self, PILL};

const BG: &str = "data/interface/JiangHu/JianghuBG.dds";
/// `JianghuBG`'s window, its title's words, the panels under its title band (where the tree
/// shows) and the band under the panels, in its texels.
const WINDOW: Vec2 = Vec2::new(723.0, 523.0);
pub(super) const TITLE: ((u32, u32), (u32, u32)) = ((300, 425), (19, 41));
const VIEW: (Vec2, Vec2) = (Vec2::new(13.0, 43.0), Vec2::new(697.0, 439.0));
const FOOT: (f32, f32) = (483.0, 515.0);
/// Tree units a texel of the sky, whose moon is the tree's middle; its copies around it keep
/// stars where their moon would be (`MOON_TILES`, swapped for the tiles `MOON_SWAP` rows below).
const SKY: f32 = 1.0;
const MOON_TILES: (std::ops::RangeInclusive<i32>, std::ops::RangeInclusive<i32>) = (2..=6, 0..=4);
const MOON_SWAP: i32 = 8;
/// How far from the middle the view may look, in tree units.
const REACH: f32 = 3000.0;
/// `BallFrame`'s ring across, a share of its picture (40 of 64 texels), and the picture in it,
/// a little wider than its 22-texel hole.
const RING: f32 = 0.62;
const HOLE: f32 = 0.39;
/// `BallFrame`'s ring sits a texel left and two up of its picture's middle.
const FRAME_OFF: Vec2 = Vec2::new(1.0 / 64.0, 1.75 / 64.0);
/// Clear of the status window on the left and the skill rows below.
const LEFT: f32 = 215.0;
const MARGIN: Vec2 = Vec2::new(15.0, 30.0);
const BELOW: f32 = 140.0;
const ZOOM: (f32, f32, f32) = (0.12, 0.5, 1.0);
const PX: f32 = 13.0;
const RANK_PX: f32 = 11.0;
const SEARCH: Vec2 = Vec2::new(170.0, 20.0);
/// The light along a way to a node: one there are points for, one there aren't.
const WAY: [f32; 4] = [0.55, 0.9, 1.0, 1.0];
const WAY_SHORT: [f32; 4] = [1.0, 0.42, 0.35, 1.0];
const FOUND: [f32; 4] = [1.0, 0.86, 0.35, 1.0];
const GLOW: &str = "tree glow";
const DISC: &str = "tree disc";

/// Where the window looks: the tree point at its middle and pixels a tree unit.
#[derive(Clone, Copy)]
pub(super) struct TreeView {
    look: Vec2,
    /// False until the first draw knows the hero's class.
    placed: bool,
    zoom: f32,
    /// The mouse and `look` when the stars were caught to drag.
    grab: Option<(Vec2, Vec2)>,
    /// Whether the sum of what it took shows.
    sums: bool,
    /// The node under the mouse when the window was last drawn.
    hover: Option<usize>,
}

fn tree() -> &'static data::Tree {
    &data::get().tree
}

/// What a search finds a node by: its name, its bonuses and weapons.
fn words(n: &data::Node) -> String {
    let mut words = n.name.clone();
    for &(g, _) in &n.give {
        words.push(' ');
        words.push_str(g.label());
    }
    for w in &n.weapons {
        if let Some(kind) = data::try_text(&format!("kind_{w}")) {
            words.push(' ');
            words.push_str(kind);
        }
    }
    words.to_lowercase()
}

/// A node's ring (`BallFrame1`–`6`) and its picture's size in tree units; a start's is its
/// portrait's.
fn ring(kind: &NodeKind) -> (u8, f32) {
    match kind {
        NodeKind::Start(_) => (0, 260.0),
        NodeKind::Skill(_) => (4, 190.0),
        NodeKind::Plain => (1, 95.0),
        NodeKind::Notable => (5, 150.0),
        NodeKind::Keystone => (6, 210.0),
        NodeKind::Mastery => (3, 175.0),
    }
}

/// How far from a node's middle its paths begin, in tree units.
fn edge(kind: &NodeKind) -> f32 {
    match kind {
        NodeKind::Start(_) => ring(kind).1 / 2.0,
        _ => ring(kind).1 * RING / 2.0,
    }
}

/// Part `uv` of a loaded picture, inside any border its sharper copy keeps.
fn texture_uv(gfx: &mut Gfx, path: &str, uv: [f32; 4]) -> Option<(Vec2, [f32; 4])> {
    let (size, [u0, v0, u1, v1]) = gfx.ground_tile(path)?;
    let (du, dv) = (u1 - u0, v1 - v0);
    Some((
        size,
        [
            u0 + du * uv[0],
            v0 + dv * uv[1],
            u0 + du * uv[2],
            v0 + dv * uv[3],
        ],
    ))
}

/// The polygon's part in the box (Sutherland–Hodgman).
fn clip_polygon(mut poly: Vec<Vec2>, (at, size): (Vec2, Vec2)) -> Vec<Vec2> {
    let (lo, hi) = (at, at + size);
    let sides: [(fn(Vec2, Vec2, Vec2) -> f32, usize); 4] = [
        (|p, lo, _| p.x - lo.x, 0),
        (|p, _, hi| hi.x - p.x, 0),
        (|p, lo, _| p.y - lo.y, 1),
        (|p, _, hi| hi.y - p.y, 1),
    ];
    for (inside, _) in sides {
        let mut out = Vec::with_capacity(poly.len() + 4);
        for (i, &b) in poly.iter().enumerate() {
            let a = poly[(i + poly.len() - 1) % poly.len()];
            let (da, db) = (inside(a, lo, hi), inside(b, lo, hi));
            if (da >= 0.0) != (db >= 0.0) {
                out.push(a + (b - a) * (da / (da - db)));
            }
            if db >= 0.0 {
                out.push(b);
            }
        }
        poly = out;
        if poly.is_empty() {
            break;
        }
    }
    poly
}

/// The skill ball (`SkillBallPic01`–`16`) a bonus shows as.
fn ball(gift: Gift) -> u8 {
    use Gift::*;
    match gift {
        MaxLife | LifePercent | HealingPower | LifeRegen => 9,
        MaxMana | ManaPercent | ManaRegen | ManaLeech => 10,
        Attack | PhysicalAttack | PhysicalAttackPercent | Stun | Reach => 15,
        MagicAttack | MagicAttackPercent => 1,
        Defense | DefensePercent | Block | DamageReduction | Counter | Thorns => 3,
        MagicDefense | MagicDefensePercent | MagicDamageReduction | Slow => 13,
        Dodge | AttackSpeed | MoveSpeed => 2,
        Accuracy | Range => 6,
        CriticalStrike | CriticalDamage | Execute => 5,
        SkillCriticalStrike | CooldownReduction => 8,
        Immunity | BuffDuration => 12,
        Penetration => 11,
        ArmorPiercing | ArmorBreak => 4,
        Detoxication | PoisonPower => 14,
        LifeLeech | Bleed => 7,
    }
}

/// The ends of segment `a`–`b` inside the box, if any of it is.
fn clip_line(a: Vec2, b: Vec2, (at, size): (Vec2, Vec2)) -> Option<(Vec2, Vec2)> {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-d.x, a.x - at.x),
        (d.x, at.x + size.x - a.x),
        (-d.y, a.y - at.y),
        (d.y, at.y + size.y - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    (t0 < t1).then(|| (a + d * t0, a + d * t1))
}

/// The part of a quad in the box, its picture cut to match.
fn clip_quad(
    at: Vec2,
    size: Vec2,
    uv: [f32; 4],
    (cat, csize): (Vec2, Vec2),
) -> Option<(Vec2, Vec2, [f32; 4])> {
    let (lo, hi) = (at.max(cat), (at + size).min(cat + csize));
    if lo.x >= hi.x || lo.y >= hi.y {
        return None;
    }
    let (t0, t1) = ((lo - at) / size, (hi - at) / size);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    Some((
        lo,
        hi - lo,
        [
            lerp(uv[0], uv[2], t0.x),
            lerp(uv[1], uv[3], t0.y),
            lerp(uv[0], uv[2], t1.x),
            lerp(uv[1], uv[3], t1.y),
        ],
    ))
}

/// A soft white disc, bright in the middle, for glows under nodes.
fn glow_picture() -> tq::tex::Rgba {
    let n = 64u32;
    let pixels = (0..n * n)
        .flat_map(|i| {
            let p = Vec2::new((i % n) as f32 + 0.5, (i / n) as f32 + 0.5) / n as f32 * 2.0 - 1.0;
            let a = (1.0 - p.length()).clamp(0.0, 1.0).powf(1.8);
            [255, 255, 255, (a * 255.0) as u8]
        })
        .collect();
    tq::tex::Rgba {
        width: n,
        height: n,
        pixels,
    }
}

/// A solid white disc, its rim smoothed.
fn disc_picture() -> tq::tex::Rgba {
    let n = 128u32;
    let pixels = (0..n * n)
        .flat_map(|i| {
            let p = Vec2::new((i % n) as f32 + 0.5, (i / n) as f32 + 0.5) - n as f32 / 2.0;
            let a = (n as f32 / 2.0 - p.length()).clamp(0.0, 1.0);
            [255, 255, 255, (a * 255.0) as u8]
        })
        .collect();
    tq::tex::Rgba {
        width: n,
        height: n,
        pixels,
    }
}

/// The class's start a little off the middle, toward the centre; its region around it.
fn first_look(class: &str) -> Vec2 {
    let start = tree()
        .nodes
        .iter()
        .find(|n| n.kind == NodeKind::Start(class.into()))
        .map_or(Vec2::ZERO, |n| Vec2::from_array(n.at));
    start * 1.2
}

impl Ui {
    pub(super) fn toggle_tree(&mut self) {
        self.tree = match self.tree {
            Some(_) => None,
            None => Some(TreeView {
                look: Vec2::ZERO,
                placed: false,
                zoom: ZOOM.1,
                grab: None,
                sums: false,
                hover: None,
            }),
        };
        if self.tree.is_none() && self.chat_focus == ChatFocus::TreeSearch {
            self.chat_focus = ChatFocus::None;
        }
    }

    /// The window's place and its picture's scale.
    fn tree_frame(&self) -> (Vec2, f32) {
        let room = Vec2::new(
            self.screen.x - LEFT - MARGIN.x,
            self.screen.y - MARGIN.y - BELOW,
        );
        let scale = (room / WINDOW).min_element().clamp(0.6, 1.6);
        let size = WINDOW * scale;
        let at = Vec2::new(LEFT + ((room.x - size.x) / 2.0).max(0.0), MARGIN.y);
        (at.round(), scale)
    }

    fn tree_view_rect(&self) -> (Vec2, Vec2) {
        let (at, scale) = self.tree_frame();
        (at + VIEW.0 * scale, VIEW.1 * scale)
    }

    /// Where a tree point shows.
    fn tree_to_screen(&self, view: &TreeView, p: Vec2) -> Vec2 {
        let (at, size) = self.tree_view_rect();
        at + size / 2.0 + (p - view.look) * view.zoom
    }

    pub(super) fn tree_window(&mut self, gfx: &mut Gfx, f: &mut Frame, hero: &Hero, dpi: f32) {
        self.tree_profession = hero.profession.0;
        self.class = data::get().class(hero.profession.0).key.clone();
        if self.held_tree != hero.tree {
            self.held_tree = hero.tree.clone();
        }
        self.tree_known.clear();
        self.tree_known.extend(hero.skills.iter().map(|s| s.id));
        let Some(mut view) = self.tree else { return };
        if !view.placed {
            view.look = first_look(&self.class);
            view.placed = true;
        }
        if let (Some((mouse, look)), Some("tree-bg")) = (view.grab, self.down.as_deref()) {
            view.look = look - (self.mouse - mouse) / view.zoom;
        } else {
            view.grab = None;
        }
        view.look = view.look.clamp(Vec2::splat(-REACH), Vec2::splat(REACH));
        self.tree = Some(view);

        let (at, scale) = self.tree_frame();
        // The window catches the mouse while its picture loads.
        let tex = gfx.texture_size(BG);
        let window = WINDOW * scale;
        if let Some(tex) = tex {
            f.quad(
                BG,
                at,
                window,
                [0.0, 0.0, WINDOW.x / tex.x, WINDOW.y / tex.y],
                WHITE,
            );
        }
        self.hot.push(("tree-frame".into(), at, window, false));
        if let Some(plate) = &self.tree_plate {
            plate.draw_scaled(
                gfx,
                f,
                &self.title,
                at,
                scale,
                data::text("tree_title"),
                dpi,
            );
        }
        let close = self.size("131-1027");
        let close_at = at + Vec2::new(window.x - close.x - 14.0 * scale, 20.0 * scale);
        let held = self.down.as_deref() == Some("tree-close");
        self.pic_button(
            gfx,
            f,
            "tree-close",
            "public_closesignbtn",
            close_at,
            close,
            held,
        );

        let clip = self.tree_view_rect();
        kit::fill(gfx, f, clip.0, clip.1, [0.0, 0.0, 0.02, 1.0]);
        self.tree_sky(gfx, f, &view, clip);
        self.hot.push(("tree-bg".into(), clip.0, clip.1, false));
        kit::outline(gfx, f, clip.0, clip.1, [0.0, 0.0, 0.0, 0.8]);

        if !gfx.has(GLOW) {
            gfx.upload(GLOW, &glow_picture());
            gfx.upload(DISC, &disc_picture());
        }
        let class = self.class.clone();
        let t = self.held_tree.clone();
        let left = t.left(self.tree_profession);
        let holds = |i: usize| t.holds(&class, i);
        let hovered = view.hover;
        let screen: Vec<Vec2> = tree()
            .nodes
            .iter()
            .map(|n| self.tree_to_screen(&view, Vec2::from_array(n.at)))
            .collect();
        let pulse = 0.5 + 0.5 * (self.clock as f32 / 450.0).sin();

        // The way to a node under the mouse that isn't next to what it holds, and its links.
        let steps = hovered
            .filter(|&i| !t.can_raise(self.tree_profession, i))
            .and_then(|i| t.path_to(&class, i))
            .unwrap_or_default();
        let way_color = if steps.len() as u32 <= left {
            WAY
        } else {
            WAY_SHORT
        };
        let mut way: Vec<usize> = Vec::new();
        for &i in &steps {
            if way.last() != Some(&i) {
                way.push(i);
            }
        }
        let mut way_links: Vec<(usize, usize)> = way.windows(2).map(|w| (w[0], w[1])).collect();
        if let Some(&first) = way.first()
            && let Some(&from) = tree().nodes[first]
                .links
                .iter()
                .find(|&&l| t.passes(&class, l))
        {
            way_links.push((from, first));
        }
        let query = self.tree_search.text.trim().to_lowercase();
        let found: Vec<bool> = tree()
            .nodes
            .iter()
            .map(|n| !query.is_empty() && words(n).contains(&query))
            .collect();
        let finding = !query.is_empty();

        // Paths: dim, lit toward what may be taken, gold where both ends are held.
        let px = (view.zoom / ZOOM.1).clamp(0.6, 1.6);
        let ends = |i: usize, j: usize| {
            let along = (screen[j] - screen[i]).normalize_or_zero();
            let edge = |k: usize| edge(&tree().nodes[k].kind) * view.zoom;
            let (a, b) = (screen[i] + along * edge(i), screen[j] - along * edge(j));
            if (b - a).dot(along) <= 0.0 {
                return None;
            }
            clip_line(a, b, clip)
        };
        for (i, n) in tree().nodes.iter().enumerate() {
            for &j in n.links.iter().filter(|&&j| j > i) {
                let Some((a, b)) = ends(i, j) else {
                    continue;
                };
                let (wide, color, lit) = match (holds(i), holds(j)) {
                    (true, true) => (5.0, [0.98, 0.80, 0.42, 1.0], true),
                    (true, false) | (false, true) if left > 0 => {
                        (3.5, [0.55, 0.64, 0.80, 0.95], false)
                    }
                    _ => (3.0, [0.30, 0.34, 0.44, 0.85], false),
                };
                self.tree_line(f, a, b, (wide + 2.5) * px, [0.0, 0.0, 0.0, 0.75]);
                self.tree_line(f, a, b, wide * px, color);
                if lit {
                    let glow = [0.9, 0.55, 0.15, 0.35];
                    self.tree_glow_line(f, a, b, 18.0 * px, glow);
                    let spark = [1.0, 0.8, 0.45, 0.8];
                    self.tree_spark(
                        f,
                        a,
                        b,
                        (i * 7 + j * 13) as f32 * 0.37,
                        2600.0,
                        16.0 * px,
                        spark,
                        clip,
                    );
                }
            }
        }
        for &(i, j) in &way_links {
            let Some((a, b)) = ends(i, j) else {
                continue;
            };
            let [r, g, b_, _] = way_color;
            self.tree_line(f, a, b, 7.0 * px, [0.0, 0.0, 0.0, 0.8]);
            self.tree_line(f, a, b, 4.0 * px, way_color);
            let glow = [r, g, b_, 0.3 + 0.25 * pulse];
            self.tree_glow_line(f, a, b, 22.0 * px, glow);
            for k in 0..2 {
                let spark = [r, g, b_, 0.9];
                self.tree_spark(f, a, b, k as f32 * 0.5, 900.0, 20.0 * px, spark, clip);
            }
        }

        // Nodes: a glow under what's held, the picture cut round, the ring.
        let woman = hero.body % 10 < 3;
        for (i, n) in tree().nodes.iter().enumerate() {
            let (frame, units) = ring(&n.kind);
            let hover = hovered == Some(i);
            let size = Vec2::splat(units * view.zoom * if hover { 1.08 } else { 1.0 });
            let corner = screen[i] - size / 2.0;
            if clip_quad(corner, size, [0.0; 4], clip).is_none() {
                continue;
            }
            let own_start = n.kind == NodeKind::Start(class.clone());
            let held = holds(i);
            let open = !held && t.can_raise(self.tree_profession, i);
            let on_way = way.contains(&i);
            let dim = if held || hover || on_way || found[i] {
                1.0
            } else if finding {
                0.3
            } else if open {
                0.82
            } else {
                0.5
            };
            let shade = [dim, dim, dim, 1.0];
            let at = screen[i];
            if let NodeKind::Start(key) = &n.kind {
                self.tree_start(
                    gfx,
                    f,
                    key,
                    at,
                    size.x / 2.0,
                    own_start,
                    hover,
                    woman,
                    pulse,
                    clip,
                );
            } else {
                let outer = size.x * RING / 2.0;
                if found[i] {
                    let g = Vec2::splat(outer * 5.0);
                    let [r, gr, b, _] = FOUND;
                    let color = [r, gr, b, 0.45 + 0.35 * pulse];
                    self.tree_soft(f, GLOW, at - g / 2.0, g, [0.0, 0.0, 1.0, 1.0], color, clip);
                }
                if on_way && !held {
                    let g = Vec2::splat(outer * 4.4);
                    let [r, gr, b, _] = way_color;
                    let color = [r, gr, b, 0.35 + 0.3 * pulse];
                    self.tree_soft(f, GLOW, at - g / 2.0, g, [0.0, 0.0, 1.0, 1.0], color, clip);
                } else if held || open {
                    let color = match (&n.kind, held) {
                        (_, false) => [0.45, 0.6, 1.0, 0.25 + 0.25 * pulse],
                        (NodeKind::Keystone, _) => [1.0, 0.35, 0.2, 0.8],
                        (NodeKind::Skill(_), _) => [0.75, 0.45, 1.0, 0.75],
                        _ => [1.0, 0.75, 0.3, 0.7],
                    };
                    let g = Vec2::splat(outer * 4.2);
                    self.tree_soft(f, GLOW, at - g / 2.0, g, [0.0, 0.0, 1.0, 1.0], color, clip);
                }
                let r = size.x * HOLE / 2.0;
                let backing = [0.02, 0.03, 0.06, 1.0];
                self.tree_quad(
                    f,
                    DISC,
                    at - r,
                    Vec2::splat(2.0 * r),
                    [0.0, 0.0, 1.0, 1.0],
                    backing,
                    clip,
                );
                let orb = || {
                    let gift = n
                        .give
                        .iter()
                        .max_by_key(|&&(_, v)| v)
                        .map_or(Gift::MaxLife, |&(g, _)| g);
                    let ball = format!(
                        "data/interface/Style01/SkillBall/SkillBallPic{:02}.dds",
                        ball(gift)
                    );
                    (ball, None)
                };
                let picture = match &n.kind {
                    NodeKind::Skill(id) => self
                        .picture(&crate::skill::Magic::icon(*id), 0)
                        .or_else(|| self.picture(&crate::skill::Magic::xp_icon(*id), 0))
                        .map(|p| (p.to_owned(), Some(super::SPELL_CELL))),
                    _ => Some(orb()),
                };
                if let Some((path, cell)) = picture
                    && let Some((tex, _)) = texture_uv(gfx, &path, [0.0, 0.0, 1.0, 1.0])
                {
                    // A skill's icon is the atlas's first cell.
                    let uv = match cell {
                        Some(cell) => {
                            let c = cell.min(tex.x);
                            [0.0, 0.0, c / tex.x, c / tex.y]
                        }
                        None => [0.0, 0.0, 1.0, 1.0],
                    };
                    if let Some((_, uv)) = texture_uv(gfx, &path, uv) {
                        self.tree_disc(f, &path, at, r, uv, shade, clip, Soft::Over);
                    }
                }
                // A mastery's weapon lies across its orb: the first the client has an icon for.
                if n.kind == NodeKind::Mastery {
                    let mut items: Vec<_> = data::get()
                        .all_items()
                        .filter(|it| n.weapons.contains(&it.kind_key))
                        .collect();
                    items.sort_by_key(|it| {
                        (
                            n.weapons.iter().position(|w| *w == it.kind_key),
                            it.level,
                            it.id,
                        )
                    });
                    let icon = items
                        .iter()
                        .find_map(|it| self.icons.first(&format!("item{}", it.id)));
                    if let Some(path) = icon
                        && let Some((_, uv)) = texture_uv(gfx, path, [0.06, 0.06, 0.94, 0.94])
                    {
                        let shadow = Vec2::splat(r * 0.06);
                        self.tree_disc(
                            f,
                            path,
                            at + shadow,
                            r,
                            uv,
                            [0.0, 0.0, 0.0, 0.9],
                            clip,
                            Soft::Over,
                        );
                        self.tree_disc(
                            f,
                            path,
                            at,
                            r,
                            uv,
                            [dim * 1.15, dim * 1.15, dim * 1.15, 1.0],
                            clip,
                            Soft::Over,
                        );
                    }
                }
                let path = format!("data/interface/JiangHu/BallFrame{frame}.dds");
                if let Some((_, uv)) = texture_uv(gfx, &path, [0.0, 0.0, 1.0, 1.0]) {
                    let rim = if held || hover { 1.0 } else { dim + 0.1 };
                    let corner = corner + size * FRAME_OFF;
                    self.tree_quad(f, &path, corner, size, uv, [rim, rim, rim, 1.0], clip);
                }
                if found[i] {
                    let px = (outer / 40.0).clamp(0.5, 1.6);
                    let [r, g, b, _] = FOUND;
                    let ring = outer * 1.18;
                    self.tree_circle(f, at, ring, 3.0 * px, [r, g, b, 0.6 + 0.4 * pulse], clip);
                }
            }
            let hit = Vec2::splat(edge(&n.kind) * 2.0 * view.zoom);
            if let Some((p, s, _)) = clip_quad(at - hit / 2.0, hit, [0.0; 4], clip) {
                self.hot.push((format!("tree-node {i}"), p, s, true));
            }

            // A rank under its ring.
            let under = at + Vec2::new(0.0, edge(&n.kind) * view.zoom + 3.0);
            let label = (!matches!(n.kind, NodeKind::Start(_)) && n.ranks > 1 && (held || hover))
                .then(|| (format!("{}/{}", t.rank(i), n.ranks), RANK_PX, held));
            if let Some((text, px, bright)) = label {
                let w = self.font.width(&text, px);
                let p = (under - Vec2::new(w / 2.0, 0.0)).round();
                let inside =
                    p.cmpge(clip.0).all() && (p + Vec2::new(w, px)).cmple(clip.0 + clip.1).all();
                if inside {
                    let color = if bright {
                        kit::BRASS
                    } else {
                        [0.86, 0.89, 0.96, 1.0]
                    };
                    for d in [
                        Vec2::ONE,
                        Vec2::NEG_ONE,
                        Vec2::new(1.0, -1.0),
                        Vec2::new(-1.0, 1.0),
                    ] {
                        self.font
                            .draw(gfx, f, &text, p + d, px, [0.0, 0.0, 0.0, 0.9], dpi);
                    }
                    self.font.draw(gfx, f, &text, p, px, color, dpi);
                }
            }
        }

        if view.sums {
            self.tree_sums(gfx, f, &t, clip, dpi);
        }
        let hover = self
            .hit(self.mouse)
            .and_then(|k| k.strip_prefix("tree-node "))
            .and_then(|i| i.parse::<usize>().ok());
        if let Some(view) = &mut self.tree {
            view.hover = hover;
        }

        // The band under the panels: the points left, the search, what it took and the
        // button that gives them back.
        let foot_y = at.y + (FOOT.0 + FOOT.1) / 2.0 * scale;
        let points = format!("{} {}", data::text("tree_points"), left);
        let points_at = Vec2::new(at.x + 26.0 * scale, (foot_y - PX / 2.0).round());
        self.font
            .draw(gfx, f, &points, points_at, PX, super::MSG_BODY, dpi);
        let field_at = Vec2::new(
            at.x + window.x / 2.0 - SEARCH.x / 2.0,
            foot_y - SEARCH.y / 2.0,
        )
        .round();
        let finds = found.iter().filter(|&&x| x).count();
        self.tree_search_field(gfx, f, field_at, finding.then_some(finds), dpi);
        let mut right = at.x + window.x - 26.0 * scale;
        for (key, label) in [
            ("tree-reset", data::text("tree_reset")),
            ("tree-sums", data::text("tree_sums")),
        ] {
            let width = crate::kit::Pill::width(&self.title, label);
            right -= width;
            let pill_at = Vec2::new(right, (foot_y - PILL.1 as f32 / 2.0).round());
            let down = self.down.as_deref() == Some(key);
            let size = self
                .pill
                .draw(gfx, f, &self.title, pill_at, 0.0, label, down, dpi);
            self.hot.push((key.into(), pill_at, size, true));
            right -= 8.0 * scale;
        }
    }

    /// The search field: what's typed, a caret while it has focus, how many nodes it finds.
    fn tree_search_field(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        at: Vec2,
        finds: Option<usize>,
        dpi: f32,
    ) {
        kit::fill(gfx, f, at, SEARCH, [0.0, 0.0, 0.0, 0.65]);
        kit::outline(gfx, f, at, SEARCH, [0.62, 0.52, 0.32, 0.9]);
        self.hot.push(("tree-search".into(), at, SEARCH, true));
        let focused = self.chat_focus == ChatFocus::TreeSearch;
        let y = at.y + ((SEARCH.y - PX) / 2.0).floor();
        let pad = 5.0;
        let input = &self.tree_search;
        if input.text.is_empty() && !focused {
            let hint = data::text("tree_search");
            let color = [0.55, 0.58, 0.66, 1.0];
            self.font
                .draw(gfx, f, hint, Vec2::new(at.x + pad, y), PX, color, dpi);
        } else {
            let text = input.text.clone();
            let caret = self.font.width(&text[..input.cursor], PX);
            self.font
                .draw(gfx, f, &text, Vec2::new(at.x + pad, y), PX, WHITE, dpi);
            if focused && (self.clock as u64 / 500).is_multiple_of(2) {
                let x = (at.x + pad + caret).round();
                kit::fill(
                    gfx,
                    f,
                    Vec2::new(x, at.y + 4.0),
                    Vec2::new(1.0, SEARCH.y - 8.0),
                    WHITE,
                );
            }
        }
        if let Some(n) = finds {
            let count = n.to_string();
            let w = self.font.width(&count, PX);
            let color = if n > 0 { FOUND } else { WAY_SHORT };
            let p = Vec2::new(at.x + SEARCH.x - pad - w, y).round();
            self.font.draw(gfx, f, &count, p, PX, color, dpi);
        }
    }

    /// What all it took gives now, for the weapons held, and the keystones it bears.
    fn tree_sums(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        t: &net::Tree,
        clip: (Vec2, Vec2),
        dpi: f32,
    ) {
        let kinds: Vec<&str> = self.worn_items().map(|i| i.kind_key.as_str()).collect();
        let mut sums = std::collections::BTreeMap::<Gift, i32>::new();
        let mut keystones = Vec::new();
        // A weapon's mastery while another is held: its name and what it would give.
        let mut idle = Vec::new();
        for (key, &rank) in &t.0 {
            let Some(n) = tree().index(key).map(|i| &tree().nodes[i]) else {
                continue;
            };
            if n.kind == NodeKind::Keystone {
                keystones.push(n.name.clone());
            }
            let gives = n.give.iter().map(move |&(g, v)| (g, v * i32::from(rank)));
            if !n.weapons.is_empty() && !n.weapons.iter().any(|w| kinds.contains(&w.as_str())) {
                idle.push((n.name.clone(), gives.collect::<Vec<_>>()));
                continue;
            }
            for (g, v) in gives {
                *sums.entry(g).or_default() += v;
            }
        }
        let mut lines: Vec<(String, [f32; 4])> = vec![(data::text("tree_sums").into(), kit::BRASS)];
        lines.extend(keystones.into_iter().map(|k| (k, [1.0, 0.55, 0.4, 1.0])));
        lines.extend(
            sums.into_iter()
                .filter(|&(_, v)| v != 0)
                .map(|(g, v)| (g.line(v), [0.86, 0.89, 0.96, 1.0])),
        );
        for (name, gives) in idle {
            lines.push((name, [0.6, 0.53, 0.38, 1.0]));
            lines.extend(
                gives
                    .into_iter()
                    .map(|(g, v)| (g.line(v), [0.5, 0.52, 0.58, 1.0])),
            );
        }
        if lines.len() == 1 {
            return;
        }
        let (line, pad) = (PX + 4.0, 10.0);
        let rows = (((clip.1.y - 2.0 * pad - 16.0) / line).floor() as usize).max(1);
        let columns: Vec<&[(String, [f32; 4])]> = lines.chunks(rows).collect();
        let widths: Vec<f32> = columns
            .iter()
            .map(|c| {
                c.iter()
                    .map(|(s, _)| self.font.width(s, PX))
                    .fold(0.0, f32::max)
            })
            .collect();
        let size = Vec2::new(
            widths.iter().sum::<f32>() + pad * (columns.len() as f32 + 1.0) + 8.0,
            columns[0].len() as f32 * line + 2.0 * pad,
        );
        let at = clip.0 + Vec2::splat(8.0);
        kit::fill(gfx, f, at, size, [0.0, 0.01, 0.04, 0.82]);
        kit::outline(gfx, f, at, size, [0.62, 0.52, 0.32, 0.9]);
        self.hot.push(("tree-sums-panel".into(), at, size, true));
        let mut x = at.x + pad;
        for (column, w) in columns.iter().zip(&widths) {
            for (k, (text, color)) in column.iter().enumerate() {
                let p = Vec2::new(x, at.y + pad + k as f32 * line).round();
                self.font.draw(gfx, f, text, p, PX, *color, dpi);
            }
            x += w + pad + 8.0;
        }
    }

    fn tree_quad(
        &self,
        f: &mut Frame,
        path: &str,
        at: Vec2,
        size: Vec2,
        uv: [f32; 4],
        color: [f32; 4],
        clip: (Vec2, Vec2),
    ) {
        if let Some((p, s, uv)) = clip_quad(at, size, uv, clip) {
            f.glyph(path, p, s, uv, color);
        }
    }

    /// Star Land's sky, fixed to the tree and mirrored on every side.
    fn tree_sky(&self, gfx: &mut Gfx, f: &mut Frame, view: &TreeView, clip: (Vec2, Vec2)) {
        let Some((tile, sky)) = &self.tree_sky else {
            return;
        };
        let k = SKY * view.zoom;
        let size = tile * k;
        let origin = self.tree_to_screen(view, Vec2::ZERO) - crate::select::MOON_IN_SKY * k;
        let first = ((clip.0 - origin) / size).floor().as_ivec2();
        let last = ((clip.0 + clip.1 - origin) / size).ceil().as_ivec2();
        // Which tile of the puzzle a place shows, and whether that copy is mirrored.
        let fold = |t: i32, n: i32| {
            let flip = t.div_euclid(n).rem_euclid(2) == 1;
            let i = t.rem_euclid(n);
            (if flip { n - 1 - i } else { i }, flip)
        };
        for ty in first.y..last.y {
            for tx in first.x..last.x {
                let ((cx, fx), (mut cy, fy)) = (fold(tx, sky.tiles_w), fold(ty, sky.tiles_h));
                let copy = tx.div_euclid(sky.tiles_w) != 0 || ty.div_euclid(sky.tiles_h) != 0;
                if copy && MOON_TILES.0.contains(&cx) && MOON_TILES.1.contains(&cy) {
                    cy = (cy + MOON_SWAP) % sky.tiles_h;
                }
                let Some(path) = &sky.tiles[(cy * sky.tiles_w + cx) as usize] else {
                    continue;
                };
                let Some((_, [u0, v0, u1, v1])) = gfx.ground_tile(path) else {
                    continue;
                };
                let (u0, u1) = if fx { (u1, u0) } else { (u0, u1) };
                let (v0, v1) = if fy { (v1, v0) } else { (v0, v1) };
                let at = origin + Vec2::new(tx as f32, ty as f32) * size;
                // A hair more, so the tiles meet without a seam.
                let s = Vec2::splat(size + 0.5);
                self.tree_quad(
                    f,
                    path,
                    at,
                    s,
                    [u0, v0, u1, v1],
                    [0.85, 0.85, 0.92, 1.0],
                    clip,
                );
            }
        }
    }

    /// A class's start: its hero's silhouette lit from behind in a ring of light.
    #[allow(clippy::too_many_arguments)]
    fn tree_start(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        class: &str,
        at: Vec2,
        r: f32,
        own: bool,
        hover: bool,
        woman: bool,
        pulse: f32,
        clip: (Vec2, Vec2),
    ) {
        let light = if own {
            [1.0, 0.82, 0.55, 1.0]
        } else {
            [0.45, 0.55, 0.85, 0.85]
        };
        if own {
            let g = Vec2::splat(r * 3.4);
            let halo = [1.0, 0.7, 0.35, 0.35 + 0.2 * pulse];
            self.tree_soft(f, GLOW, at - g / 2.0, g, [0.0, 0.0, 1.0, 1.0], halo, clip);
        }
        let whole = [0.0, 0.0, 1.0, 1.0];
        self.tree_quad(
            f,
            DISC,
            at - r,
            Vec2::splat(2.0 * r),
            whole,
            [0.01, 0.015, 0.04, 1.0],
            clip,
        );
        self.tree_disc(f, GLOW, at, r * 1.15, whole, light, clip, Soft::Light);
        let path = crate::create::silhouette(class, woman);
        if let Some((tex, _)) = texture_uv(gfx, &path, whole) {
            // Its head and shoulders: the picture's top square, a little room above.
            let side = tex.min_element() * 0.92;
            let x0 = (tex.x - side) / 2.0;
            let y0 = -0.05 * side;
            let uv = [
                x0 / tex.x,
                y0 / tex.y,
                (x0 + side) / tex.x,
                (y0 + side) / tex.y,
            ];
            if let Some((_, uv)) = texture_uv(gfx, &path, uv) {
                let s = if own || hover { 1.0 } else { 0.8 };
                self.tree_disc(f, &path, at, r, uv, [s, s, s, 1.0], clip, Soft::Over);
            }
        }
        let metal = if own {
            [0.98, 0.80, 0.42, 1.0]
        } else {
            [0.58, 0.64, 0.78, 1.0]
        };
        let px = (r / 100.0).clamp(0.5, 1.6);
        self.tree_circle(f, at, r, 9.0 * px, [0.0, 0.0, 0.0, 0.8], clip);
        self.tree_circle(f, at, r, 5.0 * px, metal, clip);
        self.tree_circle(
            f,
            at,
            r - 6.0 * px,
            1.5 * px,
            [metal[0], metal[1], metal[2], 0.6],
            clip,
        );
    }

    /// A ring of line around `at`.
    fn tree_circle(
        &self,
        f: &mut Frame,
        at: Vec2,
        r: f32,
        width: f32,
        color: [f32; 4],
        clip: (Vec2, Vec2),
    ) {
        const SIDES: usize = 64;
        let point = |i: usize| {
            let a = i as f32 / SIDES as f32 * TAU;
            at + Vec2::new(a.cos(), a.sin()) * r
        };
        for i in 0..SIDES {
            // A little past each end, so the segments meet.
            let (a, b) = (point(i), point(i + 1));
            let d = (b - a) * 0.1;
            if let Some((a, b)) = clip_line(a - d, b + d, clip) {
                self.tree_line(f, a, b, width, color);
            }
        }
    }

    /// A disc of a picture around `at`: `uv` is the square it fills.
    #[allow(clippy::too_many_arguments)]
    fn tree_disc(
        &self,
        f: &mut Frame,
        path: &str,
        at: Vec2,
        r: f32,
        uv: [f32; 4],
        color: [f32; 4],
        clip: (Vec2, Vec2),
        soft: Soft,
    ) {
        // Few sides where it's small: a frame holds few vertices.
        let sides = (r / 1.5).clamp(10.0, 32.0) as usize;
        let circle = (0..sides)
            .map(|i| {
                let a = i as f32 / sides as f32 * TAU;
                at + Vec2::new(a.cos(), a.sin()) * r
            })
            .collect();
        let poly = clip_polygon(circle, clip);
        if poly.len() < 3 {
            return;
        }
        let vertex = |p: Vec2| {
            let t = (p - (at - r)) / (2.0 * r);
            Vertex {
                pos: [p.x, p.y, 0.0],
                uv: [uv[0] + (uv[2] - uv[0]) * t.x, uv[1] + (uv[3] - uv[1]) * t.y],
                color,
            }
        };
        // A fan, two triangles a quad.
        let last = poly.len() - 1;
        let verts: Vec<Vertex> = (1..last)
            .step_by(2)
            .flat_map(|i| [poly[0], poly[i], poly[i + 1], poly[(i + 2).min(last)]].map(vertex))
            .collect();
        f.soft(path, soft, &verts);
    }

    /// An additive quad, as light.
    fn tree_soft(
        &self,
        f: &mut Frame,
        path: &str,
        at: Vec2,
        size: Vec2,
        uv: [f32; 4],
        color: [f32; 4],
        clip: (Vec2, Vec2),
    ) {
        let Some((p, s, uv)) = clip_quad(at, size, uv, clip) else {
            return;
        };
        let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        let verts = corners.map(|(x, y)| Vertex {
            pos: [p.x + s.x * x, p.y + s.y * y, 0.0],
            uv: [uv[0] + (uv[2] - uv[0]) * x, uv[1] + (uv[3] - uv[1]) * y],
            color,
        });
        f.soft(path, Soft::Light, &verts);
    }

    fn tree_line(&self, f: &mut Frame, a: Vec2, b: Vec2, width: f32, color: [f32; 4]) {
        let n = (b - a).perp().normalize_or_zero() * width / 2.0;
        f.quad_points(
            "white",
            [a + n, b + n, b - n, a - n],
            [0.0, 0.0, 1.0, 1.0],
            color,
        );
    }

    /// A spark of light running from `a` to `b` every `every` ms, `phase` of the way on.
    #[allow(clippy::too_many_arguments)]
    fn tree_spark(
        &self,
        f: &mut Frame,
        a: Vec2,
        b: Vec2,
        phase: f32,
        every: f32,
        size: f32,
        color: [f32; 4],
        clip: (Vec2, Vec2),
    ) {
        let t = (self.clock as f32 / every + phase).fract();
        // Faded in and out at the ends.
        let fade = (t * (1.0 - t) * 4.0).min(1.0);
        let [r, g, b_, alpha] = color;
        let at = a + (b - a) * t;
        let s = Vec2::splat(size);
        let color = [r, g, b_, alpha * fade];
        self.tree_soft(f, GLOW, at - s / 2.0, s, [0.0, 0.0, 1.0, 1.0], color, clip);
    }

    /// A line of light: the glow's middle row stretched along it.
    fn tree_glow_line(&self, f: &mut Frame, a: Vec2, b: Vec2, width: f32, color: [f32; 4]) {
        let n = (b - a).perp().normalize_or_zero() * width / 2.0;
        let points = [a + n, b + n, b - n, a - n];
        let uvs = [(0.5, 0.0), (0.5, 0.0), (0.5, 1.0), (0.5, 1.0)];
        let verts: Vec<Vertex> = points
            .iter()
            .zip(uvs)
            .map(|(p, (u, v))| Vertex {
                pos: [p.x, p.y, 0.0],
                uv: [u, v],
                color,
            })
            .collect();
        f.soft(GLOW, Soft::Light, &verts);
    }

    /// A press on the window: the stars caught to drag, a node or button held.
    pub(super) fn tree_press(&mut self, key: String) -> Hit {
        if key == "tree-bg"
            && let Some(view) = &mut self.tree
        {
            view.grab = Some((self.mouse, view.look));
        }
        if key == "tree-search" {
            self.chat_focus = ChatFocus::TreeSearch;
        }
        if let Some(i) = key
            .strip_prefix("tree-node ")
            .and_then(|i| i.parse::<usize>().ok())
            && let Some(id) = rules::tree::skill_of(i)
            && self.tree_known.contains(&id)
            && self.magics.get(&id).is_some_and(|m| !m.passive())
        {
            self.held = Some((id, None));
        }
        self.down = Some(key);
        Hit::Handled
    }

    /// Let go of what was pressed on the window: a click on a node raises it.
    pub(super) fn tree_release(&mut self, key: &str) -> Hit {
        let held = self.held.take();
        let over = self.hit(self.mouse).map(str::to_string);
        if over.as_deref() != Some(key) {
            if let (Some((id, _)), Some(k)) = (
                held,
                over.as_deref()
                    .and_then(|o| o.strip_prefix("quick "))
                    .and_then(|k| k.parse::<usize>().ok()),
            ) {
                self.set_slot(k, id);
            }
            return Hit::Handled;
        }
        self.tree_click(key)
    }

    /// A click on the window's `key`.
    pub(super) fn tree_click(&mut self, key: &str) -> Hit {
        match key {
            "tree-close" => self.toggle_tree(),
            "tree-search" => self.chat_focus = ChatFocus::TreeSearch,
            "tree-reset" if self.held_tree.spent() > 0 => self.tree_acts.push(TreeAct::Reset),
            "tree-sums" => {
                if let Some(view) = &mut self.tree {
                    view.sums = !view.sums;
                }
            }
            _ => {
                let Some(i) = key
                    .strip_prefix("tree-node ")
                    .and_then(|i| i.parse::<usize>().ok())
                else {
                    return Hit::Handled;
                };
                // A node out of reach takes the cheapest way there, if there are the points.
                let Some(steps) = self
                    .held_tree
                    .path_to(&self.class, i)
                    .filter(|s| s.len() as u32 <= self.held_tree.left(self.tree_profession))
                else {
                    return Hit::Handled;
                };
                for i in steps {
                    self.tree_acts
                        .push(TreeAct::Raise(tree().nodes[i].key.clone()));
                    // Shown now; the server's answer stands.
                    self.held_tree.raise(self.tree_profession, i);
                }
            }
        }
        Hit::Click
    }

    /// A right click on a node takes its last rank back; true if the window took it.
    pub fn tree_right(&mut self) -> bool {
        if self.tree.is_none() {
            return false;
        }
        let Some(key) = self.hit(self.mouse).map(str::to_string) else {
            return false;
        };
        if let Some(i) = key
            .strip_prefix("tree-node ")
            .and_then(|i| i.parse::<usize>().ok())
            && self.held_tree.can_lower(&self.class, i)
        {
            self.tree_acts
                .push(TreeAct::Lower(tree().nodes[i].key.clone()));
            self.held_tree.lower(&self.class, i);
        }
        key.starts_with("tree-")
    }

    /// The wheel over the window zooms about the mouse; true if it was there.
    pub fn scroll_tree(&mut self, lines: f32) -> bool {
        let (center, over) = {
            let (at, size) = self.tree_view_rect();
            (
                at + size / 2.0,
                self.tree.is_some() && self.hit(self.mouse).is_some_and(|k| k.starts_with("tree-")),
            )
        };
        let Some(view) = self.tree.as_mut().filter(|_| over) else {
            return false;
        };
        let under = view.look + (self.mouse - center) / view.zoom;
        view.zoom = (view.zoom * 1.15f32.powf(lines)).clamp(ZOOM.0, ZOOM.2);
        view.look = under - (self.mouse - center) / view.zoom;
        true
    }

    /// What the node under the mouse is: its name, rank, what it gives or teaches.
    pub(super) fn tree_tip(&self, hero: &Hero) -> Option<Vec<String>> {
        self.tree?;
        let i = self
            .hit(self.mouse)?
            .strip_prefix("tree-node ")?
            .parse::<usize>()
            .ok()?;
        let n = &tree().nodes[i];
        let t = &self.held_tree;
        let rank = t.rank(i);
        let mut lines = Vec::new();
        let cost = t.path_to(&self.class, i).map_or(0, |s| s.len());
        match &n.kind {
            NodeKind::Start(_) => lines.push(n.name.clone()),
            NodeKind::Skill(id) => {
                lines.push(n.name.clone());
                lines.push(
                    data::text("tree_rank")
                        .replacen("%s", &rank.to_string(), 1)
                        .replacen("%s", &n.ranks.to_string(), 1),
                );
                let level = hero
                    .skills
                    .iter()
                    .find(|s| s.id == *id)
                    .map_or(0, |s| s.level);
                if let Some(r) = self.magics.get(id).and_then(|m| m.ranks.get(level)) {
                    lines.push(r.desc_ex.clone());
                }
            }
            _ => {
                if !n.name.is_empty() {
                    lines.push(n.name.clone());
                }
                if n.ranks > 1 {
                    lines.push(
                        data::text("tree_rank")
                            .replacen("%s", &rank.to_string(), 1)
                            .replacen("%s", &n.ranks.to_string(), 1),
                    );
                }
                let each = i32::from(rank.max(1));
                lines.extend(n.give.iter().map(|&(g, v)| g.line(v * each)));
                if !n.weapons.is_empty() {
                    let kinds: Vec<&str> = n
                        .weapons
                        .iter()
                        .filter_map(|w| data::try_text(&format!("kind_{w}")))
                        .collect();
                    lines.push(data::text("tree_weapons").replace("%s", &kinds.join(", ")));
                }
            }
        }
        if cost > 1 {
            lines.push(data::text("tree_cost").replace("%s", &cost.to_string()));
        }
        Some(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_quads_are_cut_to_the_view() {
        let view = (Vec2::ZERO, Vec2::splat(10.0));
        assert_eq!(
            clip_line(Vec2::new(-5.0, 5.0), Vec2::new(15.0, 5.0), view),
            Some((Vec2::new(0.0, 5.0), Vec2::new(10.0, 5.0)))
        );
        assert_eq!(
            clip_line(Vec2::new(-5.0, -1.0), Vec2::new(15.0, -1.0), view),
            None
        );
        let (at, size, uv) = clip_quad(
            Vec2::new(5.0, 5.0),
            Vec2::splat(10.0),
            [0.0, 0.0, 1.0, 1.0],
            view,
        )
        .unwrap();
        assert_eq!(
            (at, size, uv),
            (Vec2::splat(5.0), Vec2::splat(5.0), [0.0, 0.0, 0.5, 0.5])
        );
    }
}
