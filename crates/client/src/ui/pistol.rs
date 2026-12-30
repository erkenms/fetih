//! A pirate's rounds: his pistol's cylinder as he looks at it, the barrel at its top.

use glam::Vec2;
use rules::gear::Cylinder;

use super::{Pen, WHITE};

/// As high as the steed's button, with its crest above.
const WIDE: f32 = 45.0;
/// The pictures', the wheel in the lower 256 of their height.
const PICTURE: Vec2 = Vec2::new(256.0, 316.0);
/// Of the wheel's half: from its middle to a chamber's, and half a round.
const CHAMBER: f32 = 0.545;
const ROUND: f32 = 0.195;
const ROUNDS: usize = Cylinder::ROUNDS as usize;
/// The wheel as it turns to the next chamber, picture by picture.
const TURNS: [&str; 4] = [
    "art/pistol_0.png",
    "art/pistol_1.png",
    "art/pistol_2.png",
    "art/pistol_3.png",
];
const TURN_MS: f64 = 180.0;

/// Draws `cylinder`, whose last shot goes off at `shot`, up and right from `foot`.
pub(super) fn draw(pen: &mut Pen, foot: Vec2, cylinder: &Cylinder, shot: f64, now: f64) {
    let part = |t: f64| (t / TURN_MS).clamp(0.0, 1.0);
    // The chambers lie in the order they are shot; each is at the top once those before it are.
    let (full, turn) = match cylinder.loading(now) {
        Some(since) => {
            let each = Cylinder::LOAD_MS / ROUNDS as f64;
            let (k, into) = ((since / each).floor(), since % each);
            let loaded = k as usize + usize::from(into > each / 3.0);
            (0..loaded, k + part(into - (each - TURN_MS)))
        }
        None => match ROUNDS - cylinder.rounds(now) as usize {
            0 => (0..ROUNDS, 0.0),
            fired if now < shot => (fired - 1..ROUNDS, fired as f64 - 1.0),
            fired => (fired..ROUNDS, fired as f64 - 1.0 + part(now - shot)),
        },
    };
    let step = (turn * TURNS.len() as f64).floor() as usize;
    let size = PICTURE * (WIDE / PICTURE.x);
    let at = foot - Vec2::Y * size.y;
    let wheel = TURNS[step % TURNS.len()];
    pen.gfx.texture_size(wheel);
    pen.picture(wheel, at, size);
    let half = WIDE / 2.0;
    let middle = foot + Vec2::new(half, -half);
    let turned = step as f32 / TURNS.len() as f32;
    for k in full {
        let angle = (k as f32 - turned) * std::f32::consts::TAU / ROUNDS as f32;
        let place = middle + Vec2::from_angle(angle).rotate(Vec2::NEG_Y) * CHAMBER * half;
        let path = match k + 1 {
            ROUNDS => "art/pistol_last.png",
            _ => "art/pistol_round.png",
        };
        if pen.gfx.texture_size(path).is_some() {
            let round = Vec2::splat(ROUND * half);
            let whole = [0.0, 0.0, 1.0, 1.0];
            pen.f.quad(path, place - round, round * 2.0, whole, WHITE);
        }
    }
}
