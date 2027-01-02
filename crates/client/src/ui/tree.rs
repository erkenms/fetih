//! The passive tree window: `data/tree.toml` round the moon, before a sky that stays put,
//! panned by dragging and zoomed by the wheel. A node is a ring of Jiang
//! Hu's (`BallFrame`) around a skill's icon, a weapon's or a skill ball's, cut round; a class
//! starts at its hero's silhouette from the creation screen.

use data::{Gift, NodeKind};
use glam::Vec2;
use rules::tree::class_of;

use std::f32::consts::TAU;

use super::{ChatFocus, Hit, Ui, WHITE, close_pos};
use crate::gfx::{Frame, Gfx, Soft, Vertex, corners, tinted};
use crate::hero::Hero;
use crate::kit::{self, Look, PILL_H, Pen, WHOLE};
use crate::skill::toward;

/// The window at its largest, and what of it is round the tree: at the left, over it (the title),
/// at the right and under it (the row of controls).
const WINDOW: Vec2 = Vec2::new(1240.0, 900.0);
const ROUND: [f32; 4] = [10.0, 30.0, 10.0, 38.0];
/// The controls' middle, over the window's bottom.
const FOOT: f32 = 23.0;
const SKY: &str = "art/tree_sky.png";
/// It with its glow, and that picture's side in tree units: the disc fills the tree's open middle.
const MOON: &str = "art/tree_moon.png";
const MOON_SIDE: f32 = 1620.0;
/// Its light: the nodes and their paths stand out of it.
const SKY_LIGHT: [f32; 4] = [0.68, 0.68, 0.72, 1.0];
/// How far from the middle the view may look, in tree units.
const REACH: f32 = 4900.0;
/// `BallFrame`'s ring across, a share of its picture (40 of 64 texels), and the picture in it,
/// a little wider than its 22-texel hole.
const RING: f32 = 0.62;
const HOLE: f32 = 0.39;
/// `BallFrame`'s ring sits a texel left and two up of its picture's middle.
const FRAME_OFF: Vec2 = Vec2::new(1.0 / 64.0, 1.75 / 64.0);
/// Clear of the status window on the left and the skill rows below.
const LEFT: f32 = 215.0;
const MARGIN: Vec2 = Vec2::new(15.0, 30.0);
const MAP: f32 = 250.0;
const BELOW: f32 = 140.0;
const ZOOM: (f32, f32, f32) = (0.09, 0.5, 1.0);
const PX: f32 = 13.0;
const RANK_PX: f32 = 11.0;
const SEARCH: Vec2 = Vec2::new(170.0, 20.0);
/// The light along a way to a node: one there are points for, one there aren't.
const WAY: [f32; 4] = [0.55, 0.9, 1.0, 1.0];
const WAY_SHORT: [f32; 4] = [1.0, 0.42, 0.35, 1.0];
const FOUND: [f32; 4] = [1.0, 0.86, 0.35, 1.0];
/// The light of what is another class's or path's alone.
const FOREIGN: f32 = 0.09;
const GLOW: &str = "tree glow";
pub(super) const DISC: &str = "tree disc";

/// Where the window looks: the tree point at its middle and pixels a tree unit.
#[derive(Clone, Copy)]
pub(super) struct TreeView {
    look: Vec2,
    /// False until the first draw knows the hero's class.
    placed: bool,
    zoom: f32,
    /// What the search last went to.
    pub(super) found: Option<usize>,
    pub(super) slot: Option<usize>,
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

/// What a search finds a node by, a line each: its name, its bonuses and weapons.
fn words(n: &data::Node) -> String {
    let mut words = n.name.clone();
    for &(g, _) in &n.give {
        words.push('\n');
        words.push_str(g.label());
    }
    for w in &n.weapons {
        if let Some(kind) = data::try_text(&format!("kind_{w}")) {
            words.push('\n');
            words.push_str(kind);
        }
    }
    words.push('\n');
    words.push_str(owner_name(n));
    plain(&words)
}

/// Words as a search compares them: `Rapid Fire` finds RapidFire, `isabet` finds İsabet.
fn plain(words: &str) -> String {
    let words = words.replace(['İ', 'I', 'ı'], "i");
    words.to_lowercase().replace(' ', "")
}

/// The class or path a node is for alone.
fn owner_name(n: &data::Node) -> &'static str {
    let data = data::get();
    let whole = data.class(n.owner);
    match data.profession(n.owner) {
        Some(rank) if rank.id % 10 != 0 => &rank.name,
        Some(_) => &whole.name,
        None => "",
    }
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

/// The polygon's part in the box (Sutherland–Hodgman).
fn clip_polygon(mut poly: Vec<Vec2>, (at, size): (Vec2, Vec2)) -> Vec<Vec2> {
    let (lo, hi) = (at, at + size);
    let sides: [fn(Vec2, Vec2, Vec2) -> f32; 4] = [
        |p, lo, _| p.x - lo.x,
        |p, _, hi| hi.x - p.x,
        |p, lo, _| p.y - lo.y,
        |p, _, hi| hi.y - p.y,
    ];
    for inside in sides {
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
pub(super) fn ball(gift: Gift) -> String {
    use Gift::*;
    let n = match gift {
        MaxLife | LifePercent | HealingPower | LifeRegen | LifeOnKill | PotionPower
        | LastBreath => 9,
        MaxMana | ManaPercent | ManaRegen | ManaLeech | ManaOnKill | ManaShield | Rest => 10,
        Attack | PhysicalAttack | PhysicalAttackPercent | LifeToAttack | Cleave => 15,
        MagicAttack | MagicAttackPercent | ManaToMagic | HealingToMagic => 1,
        Defense | DefensePercent | Block | DamageReduction | Counter | Thorns | DefenseToAttack
        | Cornered => 3,
        MagicDefense | MagicDefensePercent | MagicDamageReduction | Slow => 13,
        Dodge | AttackSpeed | MoveSpeed | DoubleStrike => 2,
        Accuracy | Range | LoneWolf | Fortune => 6,
        CriticalStrike | CriticalDamage | Execute | Ambush => 5,
        SkillCriticalStrike | CooldownReduction | ChainLightning => 8,
        Immunity | BuffDuration | Overflow | Wealth => 12,
        Penetration | Gamble => 11,
        Breakthrough => 4,
        Detoxication | PoisonPower | Venom => 14,
        LifeLeech | Bleed | Berserk | SoulBurst => 7,
    };
    format!("data/interface/Style01/SkillBall/SkillBallPic{n:02}.dds")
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
pub(super) fn disc_picture() -> tq::tex::Rgba {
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
    Vec2::from_array(tree().nodes[tree().start(class)].at) * 1.2
}

impl Ui {
    pub fn toggle_tree(&mut self) -> Hit {
        self.tree_plan = None;
        self.tree = match self.tree {
            Some(_) => None,
            None => Some(TreeView {
                look: Vec2::ZERO,
                placed: false,
                zoom: ZOOM.1,
                found: None,
                slot: None,
                grab: None,
                sums: false,
                hover: None,
            }),
        };
        if self.tree.is_none() && self.chat_focus == ChatFocus::TreeSearch {
            self.chat_focus = ChatFocus::None;
        }
        Hit::Click
    }

    /// Looks at the next node the search found: those the hero may take first, from its start on.
    pub(super) fn next_found(&mut self) {
        let Some(view) = &mut self.tree else { return };
        let at = |i: usize| Vec2::from_array(tree().nodes[i].at);
        let start = at(tree().start(class_of(self.profession)));
        self.tree_found.sort_by_key(|&i| {
            let far = at(i).distance(start) as u32;
            (!rules::tree::open_to(self.profession, i), far)
        });
        let last = (self.tree_found.iter()).position(|&i| Some(i) == view.found);
        let next = self.tree_found.get(last.map_or(0, |k| k + 1));
        match next.or(self.tree_found.first()) {
            Some(&i) => {
                (view.found, view.look) = (Some(i), at(i));
                view.zoom = view.zoom.max(ZOOM.1);
            }
            None => self.chat_focus = ChatFocus::None,
        }
    }

    /// The window's place and size.
    fn tree_frame(&mut self) -> (Vec2, Vec2) {
        if self.on_page {
            return (
                self.layout_window("0-tree", Vec2::ZERO, self.screen),
                self.screen,
            );
        }
        // The minimap stays clear too, with the buttons beside it.
        let right = if self.minimap_open { MAP } else { MARGIN.x };
        let room = self.screen - Vec2::new(LEFT + right, MARGIN.y + BELOW);
        let size = room.min(WINDOW).max(Vec2::new(480.0, 320.0));
        let at = Vec2::new(LEFT + ((room.x - size.x) / 2.0).max(0.0), MARGIN.y);
        (
            self.layout_window("0-tree", at.round(), size.round()),
            size.round(),
        )
    }

    fn tree_view_rect(&self) -> (Vec2, Vec2) {
        let (at, size) = (self.at("0-tree").unwrap(), self.size("0-tree"));
        let [left, top, right, bottom] = ROUND;
        let corner = Vec2::new(left, top);
        (at + corner, size - corner - Vec2::new(right, bottom))
    }

    /// The node under the pointer comes well into the tree's view.
    pub(crate) fn follow_tree(&mut self, node: Vec2, passed: f32) {
        if self.tree.is_none() || self.at("0-tree").is_none() {
            return;
        }
        let (at, size) = self.tree_view_rect();
        let Some(view) = &mut self.tree else { return };
        let room = size * 0.22;
        let within = node.clamp(at + room, at + size - room);
        view.look += (node - within) / view.zoom * (1.0 - (-passed / 70.0).exp());
    }

    pub(super) fn tree_window(&mut self, pen: &mut Pen, hero: &Hero) {
        if self.held_tree != hero.tree {
            self.held_tree = hero.tree.clone();
            self.tree_plan = None;
        }
        let Some(mut view) = self.tree else { return };
        let class = class_of(self.profession);
        if !view.placed {
            view.look = first_look(class);
            view.placed = true;
        }
        if let (Some((mouse, look)), Some("tree-bg")) = (view.grab, self.down.as_deref()) {
            view.look = look - (self.mouse - mouse) / view.zoom;
        } else {
            view.grab = None;
        }
        view.look = view.look.clamp(Vec2::splat(-REACH), Vec2::splat(REACH));
        if view.slot.is_some_and(|k| self.quick[k].is_some()) {
            view.slot = None;
        }
        self.tree = Some(view);

        let (at, window) = self.tree_frame();
        let title = data::text("tree_title");
        self.titled_panel(pen, "0-tree", (at, window), title, false);
        self.close_button(pen, "tree-close", at + close_pos(window.x));

        let clip = self.tree_view_rect();
        let center = clip.0 + clip.1 / 2.0;
        let to_screen = |p: Vec2| center + (p - view.look) * view.zoom;
        pen.fill(clip.0, clip.1, [0.0, 0.0, 0.02, 1.0]);
        if let Some(size) = pen.gfx.texture_size(SKY) {
            let size = size * (clip.1 / size).max_element();
            let at = clip.0 + (clip.1 - size) / 2.0;
            Self::tree_quad(pen.f, SKY, at, size, WHOLE, SKY_LIGHT, clip);
        }
        if pen.gfx.texture_size(MOON).is_some() {
            let size = Vec2::splat(MOON_SIDE * view.zoom);
            let at = to_screen(Vec2::ZERO) - size / 2.0;
            Self::tree_quad(pen.f, MOON, at, size, WHOLE, SKY_LIGHT, clip);
        }
        self.hot.push(("tree-bg".into(), clip.0, clip.1, false));
        pen.outline(clip.0, clip.1, [0.0, 0.0, 0.0, 0.8]);

        let (gfx, f) = (&mut *pen.gfx, &mut *pen.f);
        if !gfx.has(GLOW) {
            gfx.upload(GLOW, &glow_picture());
            gfx.upload(DISC, &disc_picture());
        }
        let plan = self.tree_plan.clone();
        let t = plan.as_ref().unwrap_or(&hero.tree);
        let planned = |i: usize| t.rank(i) > hero.tree.rank(i);
        let left = t.left(self.profession, self.level);
        let holds = |i: usize| t.holds(self.profession, i);
        let open_to = |i: usize| rules::tree::open_to(self.profession, i);
        let hovered = view.hover;
        let screen: Vec<Vec2> = tree()
            .nodes
            .iter()
            .map(|n| to_screen(Vec2::from_array(n.at)))
            .collect();
        let pulse = 0.5 + 0.5 * (self.clock as f32 / 450.0).sin();

        // The way to a node under the mouse that isn't next to what it holds, and its links.
        let mut way = hovered
            .filter(|&i| !t.can_raise(self.profession, self.level, i))
            .and_then(|i| t.path_to(self.profession, i))
            .unwrap_or_default();
        let way_color = if way.len() as u32 <= left {
            WAY
        } else {
            WAY_SHORT
        };
        way.dedup();
        let mut way_links: Vec<(usize, usize)> = way.windows(2).map(|w| (w[0], w[1])).collect();
        if let Some(&first) = way.first()
            && let Some(&from) = tree().nodes[first]
                .links
                .iter()
                .find(|&&l| t.passes(self.profession, l))
        {
            way_links.push((from, first));
        }
        let query = plain(&self.tree_search.text);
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
                    _ if !open_to(i) || !open_to(j) => (3.0, [0.07, 0.08, 0.12, 0.85], false),
                    _ => (3.0, [0.30, 0.34, 0.44, 0.85], false),
                };
                Self::tree_line(f, a, b, (wide + 2.5) * px, [0.0, 0.0, 0.0, 0.75]);
                Self::tree_line(f, a, b, wide * px, color);
                if lit {
                    let glow = [0.9, 0.55, 0.15, 0.35];
                    Self::tree_glow_line(f, a, b, 18.0 * px, glow);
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
            Self::tree_line(f, a, b, 7.0 * px, [0.0, 0.0, 0.0, 0.8]);
            Self::tree_line(f, a, b, 4.0 * px, way_color);
            let glow = [r, g, b_, 0.3 + 0.25 * pulse];
            Self::tree_glow_line(f, a, b, 22.0 * px, glow);
            for k in 0..2 {
                let spark = [r, g, b_, 0.9];
                self.tree_spark(f, a, b, k as f32 * 0.5, 900.0, 20.0 * px, spark, clip);
            }
        }

        // Nodes: a glow under what's held, the picture cut round, the ring.
        let mut ranks = Vec::new();
        let woman = hero.body % 10 < 3;
        for (i, n) in tree().nodes.iter().enumerate() {
            let (frame, units) = ring(&n.kind);
            let hover = hovered == Some(i);
            let size = Vec2::splat(units * view.zoom * if hover { 1.08 } else { 1.0 });
            let corner = screen[i] - size / 2.0;
            if clip_quad(corner, size, [0.0; 4], clip).is_none() {
                continue;
            }
            let held = holds(i);
            let open = !held && t.can_raise(self.profession, self.level, i);
            let on_way = way.contains(&i);
            let marked = match (view.slot, &n.kind) {
                (Some(k), NodeKind::Skill(id)) if !finding => {
                    open_to(i) && self.magics.get(id).is_some_and(|m| m.key == Some(k))
                }
                _ => found[i],
            };
            let dim = if held || hover || on_way || marked {
                1.0
            } else if finding {
                0.3
            } else if open {
                0.82
            } else if !open_to(i) {
                FOREIGN
            } else {
                0.5
            };
            let shade = [dim, dim, dim, 1.0];
            let at = screen[i];
            if let NodeKind::Start(key) = &n.kind {
                Self::tree_start(
                    gfx,
                    f,
                    key,
                    at,
                    size.x / 2.0,
                    key == class,
                    hover,
                    woman,
                    pulse,
                    clip,
                );
            } else {
                let outer = size.x * RING / 2.0;
                if marked {
                    let [r, gr, b, _] = FOUND;
                    let color = [r, gr, b, 0.45 + 0.35 * pulse];
                    Self::tree_glow(f, at, outer * 5.0, color, clip);
                }
                if on_way && !held {
                    let [r, gr, b, _] = way_color;
                    let color = [r, gr, b, 0.35 + 0.3 * pulse];
                    Self::tree_glow(f, at, outer * 4.4, color, clip);
                } else if held || open {
                    let color = match (&n.kind, held) {
                        (_, false) => [0.45, 0.6, 1.0, 0.25 + 0.25 * pulse],
                        _ if planned(i) => [WAY[0], WAY[1], WAY[2], 0.75],
                        (NodeKind::Keystone, _) => [1.0, 0.35, 0.2, 0.8],
                        (NodeKind::Skill(_), _) => [0.75, 0.45, 1.0, 0.75],
                        _ => [1.0, 0.75, 0.3, 0.7],
                    };
                    Self::tree_glow(f, at, outer * 4.2, color, clip);
                }
                let r = size.x * HOLE / 2.0;
                let backing = [0.02, 0.03, 0.06, 1.0];
                Self::tree_quad(f, DISC, at - r, Vec2::splat(2.0 * r), WHOLE, backing, clip);
                let orb = || {
                    let gift = n
                        .give
                        .iter()
                        .max_by_key(|&&(_, v)| v)
                        .map_or(Gift::MaxLife, |&(g, _)| g);
                    (ball(gift), None)
                };
                let picture = match &n.kind {
                    NodeKind::Skill(id) => self
                        .spell_picture(*id)
                        .map(|p| (p.to_owned(), Some(super::SPELL_CELL))),
                    _ => Some(orb()),
                };
                if let Some((path, cell)) = picture
                    && let Some((tex, uv)) = gfx.ground_tile(&path)
                {
                    // A skill's icon is the atlas's first cell.
                    let uv = cell.map_or(uv, |cell| {
                        let c = cell.min(tex.x);
                        kit::part_of(uv, [0.0, 0.0, c / tex.x, c / tex.y])
                    });
                    Self::tree_disc(f, &path, at, r, uv, shade, clip, Soft::Over);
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
                        && let Some((_, uv)) = gfx.ground_tile(path)
                    {
                        let uv = kit::part_of(uv, [0.06, 0.06, 0.94, 0.94]);
                        let shadow = Vec2::splat(r * 0.06);
                        Self::tree_disc(
                            f,
                            path,
                            at + shadow,
                            r,
                            uv,
                            [0.0, 0.0, 0.0, 0.9],
                            clip,
                            Soft::Over,
                        );
                        Self::tree_disc(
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
                if let Some((_, uv)) = gfx.ground_tile(&path) {
                    let rim = if held || hover { 1.0 } else { dim * 1.2 };
                    let corner = corner + size * FRAME_OFF;
                    Self::tree_quad(f, &path, corner, size, uv, [rim, rim, rim, 1.0], clip);
                }
                if marked {
                    let px = (outer / 40.0).clamp(0.5, 1.6);
                    let [r, g, b, _] = FOUND;
                    let ring = outer * 1.18;
                    Self::tree_circle(f, at, ring, 3.0 * px, [r, g, b, 0.6 + 0.4 * pulse], clip);
                }
            }
            let hit = Vec2::splat(edge(&n.kind) * 2.0 * view.zoom);
            if let Some((p, s, _)) = clip_quad(at - hit / 2.0, hit, [0.0; 4], clip) {
                self.hot.push((format!("tree-node {i}"), p, s, true));
            }

            if !matches!(n.kind, NodeKind::Start(_)) && n.ranks > 1 && (held || hover) {
                let under = at + Vec2::Y * (edge(&n.kind) * view.zoom + 3.0);
                ranks.push((under, format!("{}/{}", t.rank(i), n.ranks), held));
            }
        }

        // At low zoom a neighbouring ring can cover the rank.
        let px = (RANK_PX * (view.zoom / ZOOM.1).max(1.0)).round();
        for (under, text, held) in ranks {
            let w = self.font.width(&text, px);
            let p = (under - Vec2::new(w / 2.0, 0.0)).round();
            let inside =
                p.cmpge(clip.0).all() && (p + Vec2::new(w, px)).cmple(clip.0 + clip.1).all();
            if inside {
                let color = if held {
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
                        .draw(gfx, f, &text, p + d, px, [0.0, 0.0, 0.0, 0.9], pen.dpi);
                }
                self.font.draw(gfx, f, &text, p, px, color, pen.dpi);
            }
        }

        if view.sums {
            self.tree_sums(pen, t, clip);
        }
        let hover = self
            .hit(self.mouse)
            .and_then(|k| k.strip_prefix("tree-node "))
            .and_then(|i| i.parse::<usize>().ok());
        if let Some(view) = &mut self.tree {
            view.hover = hover;
        }

        // The band under the panels: the points left, the search, what it took, and what makes
        // the points put down stay.
        let foot_y = at.y + window.y - FOOT;
        let points = format!("{} {}", data::text("tree_points"), left);
        let points_at = Vec2::new(at.x + 18.0, (foot_y - PX / 2.0).round());
        pen.text(&self.font, &points, points_at, PX, super::MSG_BODY);
        if self.on_page {
            return;
        }
        let field_at = Vec2::new(
            at.x + window.x / 2.0 - SEARCH.x / 2.0,
            foot_y - SEARCH.y / 2.0,
        )
        .round();
        self.tree_found = (0..found.len()).filter(|&i| found[i]).collect();
        let finds = self.tree_found.len();
        self.tree_search_field(pen, field_at, finding.then_some(finds));
        let gives = |n: &data::Node| !n.give.is_empty() || n.kind == NodeKind::Keystone;
        let sums =
            (t.0.keys()).any(|key| tree().index(key).is_some_and(|i| gives(&tree().nodes[i])));
        let mut right = at.x + window.x - 18.0;
        let foot = [
            ("tree-confirm", data::text("tree_confirm")),
            ("tree-undo", data::text("tree_undo")),
            ("tree-sums", data::text("tree_sums")),
        ];
        for (key, label) in foot {
            let width = self.pill.width(label);
            right -= width;
            let pill_at = Vec2::new(right, (foot_y - PILL_H / 2.0).round());
            // Nothing to sum up yet, or to confirm.
            let off = match key {
                "tree-sums" => !sums,
                _ => plan.is_none(),
            };
            let look = if off {
                Look::Off
            } else {
                Look::held(self.held(key))
            };
            let size = self.pill.show(pen, pill_at, 0.0, label, look);
            if !off {
                self.touch(key, pill_at, size, true);
            }
            right -= 6.0;
        }
    }

    /// The search field: what's typed, a caret while it has focus, how many nodes it finds.
    fn tree_search_field(&mut self, pen: &mut Pen, at: Vec2, finds: Option<usize>) {
        pen.inset(at, SEARCH);
        self.hot.push(("tree-search".into(), at, SEARCH, true));
        let focused = self.chat_focus == ChatFocus::TreeSearch;
        let y = at.y + ((SEARCH.y - PX) / 2.0).floor();
        let pad = 5.0;
        let input = &self.tree_search;
        if input.text.is_empty() && !focused {
            let hint = data::text("tree_search");
            let color = [0.55, 0.58, 0.66, 1.0];
            pen.text(&self.font, hint, Vec2::new(at.x + pad, y), PX, color);
        } else {
            pen.text(&self.font, &input.text, Vec2::new(at.x + pad, y), PX, WHITE);
            if focused && (self.clock as u64 / 500).is_multiple_of(2) {
                let caret = self.font.width(&input.text[..input.cursor], PX);
                let x = (at.x + pad + caret).round();
                pen.fill(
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
            pen.text(&self.font, &count, p, PX, color);
        }
    }

    /// What all it took gives now, for the weapons held, and the keystones it bears.
    fn tree_sums(&mut self, pen: &mut Pen, t: &net::Tree, clip: (Vec2, Vec2)) {
        let kinds: Vec<&str> = self.worn_items().map(|i| i.kind_key.as_str()).collect();
        let mut sums = std::collections::BTreeMap::<Gift, i32>::new();
        let mut keystones = Vec::new();
        // Masteries of the weapons held, and of others: a name and what each gives or would.
        let (mut active, mut idle) = (Vec::new(), Vec::new());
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
            if !n.weapons.is_empty() {
                active.push(n.name.clone());
            }
            for (g, v) in gives {
                *sums.entry(g).or_default() += v;
            }
        }
        let mut lines: Vec<(String, [f32; 4])> = vec![(data::text("tree_sums").into(), kit::BRASS)];
        lines.extend(keystones.into_iter().map(|k| (k, [1.0, 0.55, 0.4, 1.0])));
        lines.extend(
            sums.into_iter()
                // Only whole ones count.
                .map(|(g, v)| (g, v / 10 * 10))
                .filter(|&(_, v)| v != 0)
                .map(|(g, v)| (g.line(v), [0.86, 0.89, 0.96, 1.0])),
        );
        let state = |name: &str, key| format!("{name}: {}", data::text(key));
        lines
            .extend((active.iter()).map(|name| (state(name, "tree_active"), [0.6, 0.9, 0.5, 1.0])));
        for (name, gives) in idle {
            lines.push((state(&name, "tree_inactive"), [0.6, 0.53, 0.38, 1.0]));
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
        pen.fill(at, size, [0.0, 0.01, 0.04, 0.82]);
        pen.outline(at, size, [0.62, 0.52, 0.32, 0.9]);
        self.hot.push(("tree-sums-panel".into(), at, size, true));
        let mut x = at.x + pad;
        for (column, w) in columns.iter().zip(&widths) {
            for (k, (text, color)) in column.iter().enumerate() {
                let p = Vec2::new(x, at.y + pad + k as f32 * line).round();
                pen.text(&self.font, text, p, PX, *color);
            }
            x += w + pad + 8.0;
        }
    }

    fn tree_quad(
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

    /// A class's start: its hero's silhouette lit from behind in a ring of light.
    fn tree_start(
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
            let halo = [1.0, 0.7, 0.35, 0.35 + 0.2 * pulse];
            Self::tree_glow(f, at, r * 3.4, halo, clip);
        }
        Self::tree_quad(
            f,
            DISC,
            at - r,
            Vec2::splat(2.0 * r),
            WHOLE,
            [0.01, 0.015, 0.04, 1.0],
            clip,
        );
        Self::tree_disc(f, GLOW, at, r * 1.15, WHOLE, light, clip, Soft::Light);
        let path = crate::create::silhouette(class, woman);
        if let Some((tex, uv)) = gfx.ground_tile(&path) {
            // Its head and shoulders: the picture's top square, a little room above.
            let side = tex.min_element() * 0.92;
            let x0 = (tex.x - side) / 2.0;
            let y0 = -0.05 * side;
            let crop = [
                x0 / tex.x,
                y0 / tex.y,
                (x0 + side) / tex.x,
                (y0 + side) / tex.y,
            ];
            let uv = kit::part_of(uv, crop);
            let s = if own || hover { 1.0 } else { 0.8 };
            Self::tree_disc(f, &path, at, r, uv, [s, s, s, 1.0], clip, Soft::Over);
        }
        let metal = if own {
            [0.98, 0.80, 0.42, 1.0]
        } else {
            [0.58, 0.64, 0.78, 1.0]
        };
        let px = (r / 100.0).clamp(0.5, 1.6);
        Self::tree_circle(f, at, r, 9.0 * px, [0.0, 0.0, 0.0, 0.8], clip);
        Self::tree_circle(f, at, r, 5.0 * px, metal, clip);
        Self::tree_circle(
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
                Self::tree_line(f, a, b, width, color);
            }
        }
    }

    /// A disc of a picture around `at`: `uv` is the square it fills.
    fn tree_disc(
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

    fn tree_glow(f: &mut Frame, at: Vec2, side: f32, color: [f32; 4], clip: (Vec2, Vec2)) {
        let size = Vec2::splat(side);
        if let Some((p, s, uv)) = clip_quad(at - size / 2.0, size, WHOLE, clip) {
            f.soft(GLOW, Soft::Light, &tinted(corners(p, s), uv, color));
        }
    }

    fn tree_line(f: &mut Frame, a: Vec2, b: Vec2, width: f32, color: [f32; 4]) {
        let n = (b - a).perp().normalize_or_zero() * width / 2.0;
        f.quad_points("white", [a + n, b + n, b - n, a - n], WHOLE, color);
    }

    /// A spark of light running from `a` to `b` every `every` ms, `phase` of the way on.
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
        Self::tree_glow(f, at, size, [r, g, b_, alpha * fade], clip);
    }

    /// A line of light: the glow's middle row stretched along it.
    fn tree_glow_line(f: &mut Frame, a: Vec2, b: Vec2, width: f32, color: [f32; 4]) {
        let n = (b - a).perp().normalize_or_zero() * width / 2.0;
        let points = [a + n, b + n, b - n, a - n];
        let verts = tinted(points, [0.5, 0.0, 0.5, 1.0], color);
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
        self.down = Some(key);
        Hit::Handled
    }

    /// Let go of what was pressed on the window: a click on a node raises it.
    pub(super) fn tree_release(&mut self, key: &str) -> Hit {
        if self.hit(self.mouse) != Some(key) {
            return Hit::Handled;
        }
        self.tree_click(key)
    }

    /// A click on the window's `key`.
    pub(super) fn tree_click(&mut self, key: &str) -> Hit {
        match key {
            "tree-close" => return self.toggle_tree(),
            "tree-search" => self.chat_focus = ChatFocus::TreeSearch,
            // The plan stands until the server's answer.
            "tree-confirm" => self.tree_acts.extend(self.tree_plan.clone()),
            "tree-undo" => self.tree_plan = None,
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
                let mut plan = self.planned_tree().clone();
                let Some(steps) = plan
                    .path_to(self.profession, i)
                    .filter(|s| s.len() as u32 <= plan.left(self.profession, self.level))
                else {
                    return Hit::Handled;
                };
                for i in steps {
                    plan.raise(self.profession, self.level, i);
                }
                self.tree_plan = Some(plan);
                self.sounds.push("sound/AddPoint.wav");
                return Hit::Handled;
            }
        }
        Hit::Click
    }

    /// The hero's tree with the points put on it that are not confirmed yet.
    fn planned_tree(&self) -> &net::Tree {
        self.tree_plan.as_ref().unwrap_or(&self.held_tree)
    }

    /// A right click on a node takes back a point that is not confirmed yet; true if the window
    /// took it.
    pub fn tree_right(&mut self) -> bool {
        if self.tree.is_none() {
            return false;
        }
        let Some(key) = self
            .hit(self.mouse)
            .filter(|key| *key == "0-tree" || key.starts_with("tree-"))
        else {
            return false;
        };
        if let Some(i) = key
            .strip_prefix("tree-node ")
            .and_then(|i| i.parse::<usize>().ok())
            && let Some(plan) = &mut self.tree_plan
            && plan.rank(i) > self.held_tree.rank(i)
        {
            if plan.lower(self.profession, i) {
                if *plan == self.held_tree {
                    self.tree_plan = None;
                }
                self.sounds.push("sound/AddPoint.wav");
            } else {
                self.refuse("tree_holds");
            }
        }
        true
    }

    pub fn scroll_tree(&mut self, lines: f32) -> bool {
        self.zoom_tree(1.15f32.powf(lines))
    }

    pub fn zoom_tree(&mut self, factor: f32) -> bool {
        if self.tree.is_none() || self.layer_at(self.mouse) != Some("tree") {
            return false;
        }
        let (at, size) = self.tree_view_rect();
        let center = at + size / 2.0;
        let view = self.tree.as_mut().unwrap();
        let under = view.look + (self.mouse - center) / view.zoom;
        view.zoom = (view.zoom * factor).clamp(ZOOM.0, ZOOM.2);
        view.look = under - (self.mouse - center) / view.zoom;
        if view.grab.is_some() {
            view.grab = Some((self.mouse, view.look));
        }
        true
    }

    /// Moves the tree by `by` of the window's pixels.
    pub(super) fn pan_tree(&mut self, by: Vec2) {
        if let Some(view) = &mut self.tree {
            view.look -= by / view.zoom;
        }
    }

    /// The node under the mouse, if the window is open.
    pub(super) fn tree_node(&self) -> Option<usize> {
        self.tree?.hover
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
        let t = self.planned_tree();
        let rank = t.rank(i);
        // What the next rank would change shows beside what this one gives.
        let rises = (1..n.ranks).contains(&rank);
        let mut lines = Vec::new();
        let cost = t.path_to(self.profession, i).map_or(0, |s| s.len());
        match &n.kind {
            NodeKind::Start(_) => lines.push(n.name.clone()),
            NodeKind::Skill(id) => {
                let magic = self.magics.get(id);
                lines.push(match magic.and_then(|m| m.key) {
                    Some(k) => {
                        let skill = crate::settings::Action::Skill(k);
                        let key = match self.pad {
                            Some(family) => self.prefs.pad_key(skill).word(family).into(),
                            None => self.prefs.cap(skill),
                        };
                        format!("{} ({key})", n.name)
                    }
                    None => n.name.clone(),
                });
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
                if let Some(m) = magic
                    && let Some(r) = m.ranks.get(level)
                {
                    let next = m.ranks.get(level + 1).filter(|_| rises).unwrap_or(r);
                    let prices = [r, next].map(|r| crate::skill::price(m, r));
                    lines.push(toward(&prices[0], &prices[1]));
                    lines.push(toward(&r.desc_ex, &next.desc_ex));
                }
            }
            _ => {
                if !n.name.is_empty() {
                    lines.push(n.name.clone());
                }
                match n.kind {
                    NodeKind::Notable => lines.push(data::text("tree_notable").into()),
                    NodeKind::Keystone => lines.push(data::text("tree_keystone").into()),
                    NodeKind::Mastery => lines.push(data::text("tree_mastery").into()),
                    _ => {}
                }
                if n.ranks > 1 {
                    lines.push(
                        data::text("tree_rank")
                            .replacen("%s", &rank.to_string(), 1)
                            .replacen("%s", &n.ranks.to_string(), 1),
                    );
                }
                let each = i32::from(rank.max(1));
                let next = each + i32::from(rises);
                lines.extend(
                    (n.give.iter()).map(|&(g, v)| toward(&g.line(v * each), &g.line(v * next))),
                );
                if !n.weapons.is_empty() {
                    let kinds: Vec<&str> = n
                        .weapons
                        .iter()
                        .filter_map(|w| data::try_text(&format!("kind_{w}")))
                        .collect();
                    lines.push(data::text("tree_weapons").replace("%s", &kinds.join(", ")));
                    if rank > 0 {
                        let worn = |i: &data::Item| n.weapons.contains(&i.kind_key);
                        let key = match self.worn_items().any(worn) {
                            true => "tree_active",
                            false => "tree_inactive",
                        };
                        lines.push(data::text(key).into());
                    }
                }
            }
        }
        if !rules::tree::open_to(self.profession, i) && !matches!(n.kind, NodeKind::Start(_)) {
            let mut left = n.until.iter();
            let left = left.find(|&&path| data::get().meets(self.profession, path));
            let left = left.and_then(|&path| data::get().profession(path));
            lines.push(match left {
                Some(path) => data::text("tree_left").replace("%s", &path.name),
                None => data::text("tree_owner").replace("%s", owner_name(n)),
            });
        }
        if rank > self.held_tree.rank(i) {
            let key = match t.clone().lower(self.profession, i) {
                true => "tree_refund",
                false => "tree_holds",
            };
            let click = match self.pad {
                Some(family) => crate::pad::Key::North.word(family),
                None => data::text("key_right_click"),
            };
            lines.push(data::text(key).replace("%s", click));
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
        let (at, size, uv) =
            clip_quad(Vec2::new(5.0, 5.0), Vec2::splat(10.0), WHOLE, view).unwrap();
        assert_eq!(
            (at, size, uv),
            (Vec2::splat(5.0), Vec2::splat(5.0), [0.0, 0.0, 0.5, 0.5])
        );
    }
}
