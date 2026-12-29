//! A pirate's rounds: the cylinder of his pistol as he looks at it, the barrel at its top.

use glam::Vec2;
use rules::gear::Cylinder;

use super::{Pen, WHITE};

pub(super) const SIZE: f32 = 56.0;
/// Of the cylinder's half: from its middle to a chamber's, and half a round.
const CHAMBER: f32 = 0.555;
const ROUND: f32 = 0.215;
const ALL: usize = Cylinder::ROUNDS as usize;

/// When each part of loading begins, in ms from the last shot, and how long before its end the
/// cylinder closes.
const OPENS: f64 = 300.0;
const EJECTS: f64 = 550.0;
const LOADS: f64 = 950.0;
const CLOSES: f64 = 450.0;

#[derive(Clone, Copy, PartialEq)]
enum Chamber {
    Empty,
    Spent,
    /// How far a round is in, from 0 to 1.
    Live(f32),
}

fn part(t: f64, from: f64, ms: f64) -> f32 {
    ((t - from) / ms).clamp(0.0, 1.0) as f32
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}

/// Turned a chamber on, it goes a little too far and settles.
fn click(x: f32) -> f32 {
    let x = x - 1.0;
    1.0 + 2.7 * x * x * x + 1.7 * x * x
}

fn picture(pen: &mut Pen, path: &str, at: Vec2, half: Vec2, turn: f32, alpha: f32) {
    pen.gfx.texture_size(path);
    let way = Vec2::from_angle(turn);
    let corners = [
        -Vec2::ONE,
        Vec2::new(1.0, -1.0),
        Vec2::ONE,
        Vec2::new(-1.0, 1.0),
    ];
    let points = corners.map(|c| at + way.rotate(c * half));
    let [r, g, b, _] = WHITE;
    let quad = [(points, [0.0, 0.0, 1.0, 1.0])];
    pen.f.quad_list(path, quad, [r, g, b, alpha]);
}

/// Draws `cylinder`, whose last shot goes off at `shot`, in a square of `SIZE` at `pos`.
pub(super) fn draw(pen: &mut Pen, pos: Vec2, cylinder: &Cylinder, shot: f64, now: f64) {
    let half = SIZE / 2.0;
    let mut middle = pos + half;
    let since = now - shot;
    let loading = now < cylinder.loaded_at;
    let rested = now - cylinder.shot_at - Cylinder::RESTED_MS;
    let mut chambers = [Chamber::Live(1.0); ALL];
    let fired = if loading {
        ALL
    } else {
        cylinder.fired as usize
    };
    // In chambers. Six are a whole turn, so it rests at none.
    let mut turn = 0.0;
    if rested < 0.0 && fired > 0 {
        let gone = fired - usize::from(since < 0.0);
        chambers[..gone].fill(Chamber::Spent);
        turn = fired as f32 - 1.0 + click(part(since, 30.0, 190.0));
    } else if rested < 700.0 && fired > 0 {
        turn = fired as f32 + (ALL - fired) as f32 * ease_out(part(rested, 0.0, 600.0));
        for (k, chamber) in chambers[..fired].iter_mut().enumerate() {
            *chamber = Chamber::Live(part(rested, k as f64 * 60.0, 200.0));
        }
    }
    let mut size = 1.0;
    if loading && since >= EJECTS {
        let closes = cylinder.loaded_at - shot - CLOSES;
        let each = (closes - LOADS) / ALL as f64;
        for (k, chamber) in chambers.iter_mut().enumerate() {
            let into = part(since, LOADS + k as f64 * each, 160.0);
            *chamber = match into > 0.0 {
                true => Chamber::Live(into),
                false => Chamber::Empty,
            };
        }
        turn = 2.0 * ALL as f32 * ease_out(part(since, closes, CLOSES));
    }
    if loading {
        let closes = cylinder.loaded_at - shot - CLOSES;
        let open = ease_out(part(since, OPENS, 220.0)) - ease_out(part(since, closes, 160.0));
        middle += Vec2::new(7.0, -4.0) * open;
        size += 0.07 * open;
    }
    let kick = (since >= 0.0).then(|| (-since / 70.0).exp() as f32);
    middle.y += 4.0 * kick.unwrap_or(0.0);

    // Every chamber is as the next, so its light stays where it is.
    let step = std::f32::consts::TAU / ALL as f32;
    let half = half * size;
    let shown = -turn.rem_euclid(1.0) * step;
    let steel = "art/revolver_cylinder.png";
    picture(pen, steel, middle, Vec2::splat(half), shown, 1.0);
    let place = |k: usize| {
        middle + Vec2::from_angle((k as f32 - turn) * step).rotate(Vec2::NEG_Y) * CHAMBER * half
    };
    for (k, chamber) in chambers.into_iter().enumerate() {
        let (path, into) = match chamber {
            Chamber::Empty => continue,
            Chamber::Spent => ("art/revolver_spent.png", 1.0),
            Chamber::Live(into) => ("art/revolver_round.png", into),
        };
        let near = 1.0 + 1.1 * (1.0 - ease_out(into));
        let at = place(k) - Vec2::Y * 9.0 * (1.0 - ease_out(into));
        let alpha = (into * 3.0).min(1.0);
        picture(pen, path, at, Vec2::splat(ROUND * half * near), 0.0, alpha);
    }
    if loading && (EJECTS..EJECTS + 800.0).contains(&since) {
        let secs = ((since - EJECTS) / 1000.0) as f32;
        for k in 0..ALL {
            let out = (place(k) - middle) / half;
            let way = Vec2::new(out.x * 95.0 + 25.0, out.y * 60.0 - 120.0);
            let at = place(k) + way * secs + Vec2::Y * 330.0 * secs * secs;
            let spin = k as f32 * 1.3 + (9.0 + k as f32) * secs;
            let alpha = (1.0 - secs / 0.8) * 2.0;
            let casing = "art/revolver_casing.png";
            picture(pen, casing, at, Vec2::splat(9.0), spin, alpha.min(1.0));
        }
    }
    let flash = 1.0 - part(since, 0.0, 130.0);
    if since >= 0.0 && flash > 0.0 {
        let at = middle - Vec2::Y * CHAMBER * half;
        let wide = Vec2::splat(half * (1.3 - 0.5 * flash));
        picture(pen, "art/revolver_flash.png", at, wide, fired as f32, flash);
    }
}
