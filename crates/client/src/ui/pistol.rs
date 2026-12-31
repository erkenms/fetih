//! A pirate's rounds: his pistol's cylinder as he looks at it, the barrel at its top.

use glam::Vec2;
use rules::gear::Cylinder;

use super::{Pen, WHITE};

/// From the bronze of the steed's button at its top to that at its foot.
pub(super) const WIDE: f32 = 50.0;
/// Of the wheel's half: from its middle to a chamber's, and half a round.
const CHAMBER: f32 = 0.572;
const ROUND: f32 = 0.262;
const ROUNDS: usize = Cylinder::ROUNDS as usize;
/// In one picture, three to a row: the wheel as it turns to the next chamber, a round, and the
/// last. Apart, those not shown for a while would have to load again as it turns.
const ART: &str = "art/pistol.png";
const TURNS: usize = 4;

/// Draws `cylinder`, whose last shot goes off at `shot`, up and right from `foot`.
pub(super) fn draw(pen: &mut Pen, foot: Vec2, cylinder: &Cylinder, shot: f64, now: f64) {
    let part = |t: f64| (t / Cylinder::TURN_MS).clamp(0.0, 1.0);
    // The chambers lie in the order they are shot; each is at the top once those before it are.
    // Loading turns the wheel back over the empty ones.
    let (full, turn) = match cylinder.loading(now) {
        Some((fired, through)) => {
            let (put, since) = Cylinder::put(fired, through);
            let turning = if put > 0 { 1.0 - part(since) } else { 0.0 };
            (
                (fired - put) as usize..ROUNDS,
                f64::from(fired - put) + turning,
            )
        }
        None => match ROUNDS - cylinder.rounds(now) as usize {
            0 => (0..ROUNDS, 0.0),
            fired if now < shot => (fired - 1..ROUNDS, fired as f64 - 1.0),
            fired => (fired..ROUNDS, fired as f64 - 1.0 + part(now - shot)),
        },
    };
    if pen.gfx.texture_size(ART).is_none() {
        return;
    }
    let drum = [0.0, 0.0, 1.0 / 3.0, 0.5];
    let foot = foot - Vec2::Y;
    pen.deep_shadow(|pen| {
        let at = foot - Vec2::Y * WIDE;
        pen.f.quad(ART, at, Vec2::splat(WIDE), drum, WHITE);
    });
    let mut part = |n: usize, middle: Vec2, half: f32| {
        let at = Vec2::new((n % 3) as f32, (n / 3) as f32);
        let uv = [
            at.x / 3.0,
            at.y / 2.0,
            (at.x + 1.0) / 3.0,
            (at.y + 1.0) / 2.0,
        ];
        let half = Vec2::splat(half);
        pen.f.quad(ART, middle - half, half * 2.0, uv, WHITE);
    };
    let step = (turn * TURNS as f64).floor() as usize;
    let half = WIDE / 2.0;
    let middle = foot + Vec2::new(half, -half);
    part(step % TURNS, middle, half);
    let turned = step as f32 / TURNS as f32;
    for k in full {
        let angle = (k as f32 - turned) * std::f32::consts::TAU / ROUNDS as f32;
        let place = middle + Vec2::from_angle(angle).rotate(Vec2::NEG_Y) * CHAMBER * half;
        part(TURNS + usize::from(k + 1 == ROUNDS), place, ROUND * half);
    }
}
