//! Thrown about: a creature knocked off its feet spins as it flies
//! (`Tumble`), set going by the blow (`spin_of`: harder blows, faster; a
//! heavy body less), and rights itself once it's down. A body that dies
//! keeps its spin (`hands::corpses`). Looks only: the body's box doesn't
//! turn.

use bevy::prelude::*;

use crate::creatures::Kinematics;

/// How far it's turned from upright (radians, counter-clockwise), and how
/// fast it's turning.
#[derive(Component, Default, Clone, Copy, Debug)]
pub struct Tumble {
    pub angle: f32,
    pub omega: f32,
}

/// Spin per cell/s of knock over the body's heft (radians/s), the most, and
/// the knock (over heft) below which it doesn't spin at all. (Tuned down:
/// a broadsword flipped a troll head over heels.)
const SPIN_PER_KNOCK: f32 = 0.009;
const SPIN_MOST: f32 = 11.0;
const SPIN_FROM: f32 = 160.0;
/// Down again, it rights itself this fast (per second).
const RIGHTING: f32 = 14.0;

/// The spin a knock gives a body of `heft`: over backwards, away from the
/// blow; a heavy body barely, a light knock not at all.
pub fn spin_of(knock: Vec2, heft: f32) -> f32 {
    let k = knock.length() / heft.max(1.0);
    if k < SPIN_FROM {
        return 0.0;
    }
    (-knock.x.signum() * (k - SPIN_FROM * 0.5) * SPIN_PER_KNOCK).clamp(-SPIN_MOST, SPIN_MOST)
}

/// Between -π and π.
pub fn wrap(a: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    (a + std::f32::consts::PI).rem_euclid(tau) - std::f32::consts::PI
}

/// Spinning in the air; down (or airborne flyers/phasing spirits), righted upright again.
pub fn spin(
    time: Res<Time>,
    mut q: Query<(&Kinematics, &mut Tumble, Has<crate::creatures::Phasing>, Option<&crate::creatures::MoveStats>)>,
) {
    let dt = time.delta_secs();
    for (k, mut t, phasing, stats) in &mut q {
        let flyer = phasing || stats.is_some_and(|s| s.0.fly_speed > 0.0);
        // (Down and not rising: the tick it's knocked it's still on its
        // feet, going up.)
        let down = k.loco.grounded() && k.body.vel.y <= 0.0;
        if flyer {
            // Spectral/flying creatures (wraiths, bats, etc.) never land on the ground,
            // so damp spin quickly and smoothly right them upright instead of locking crooked!
            if t.omega.abs() > 0.5 {
                t.angle = wrap(t.angle + t.omega * dt * 0.45);
                t.omega *= (-dt * 8.0).exp();
            } else {
                t.omega = 0.0;
            }
            t.angle = wrap(t.angle) * (-dt * RIGHTING * 0.65).exp();
            if t.angle.abs() < 0.01 && t.omega.abs() < 0.05 {
                t.angle = 0.0;
                t.omega = 0.0;
            }
        } else if !down && t.omega.abs() > 0.35 {
            t.angle = wrap(t.angle + t.omega * dt);
            t.omega *= (1.0 - 0.5 * dt).max(0.0);
        } else if t.angle != 0.0 || t.omega != 0.0 {
            t.omega = 0.0;
            t.angle = wrap(t.angle) * (-dt * RIGHTING).exp();
            if t.angle.abs() < 0.01 {
                t.angle = 0.0;
            }
        }
    }
}
