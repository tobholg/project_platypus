//! The vortex a watcher charges in (`watcher.rs`: `Watcher::whirl`): it
//! draws in who's near, and grinds who's in it, a little every tick, on top
//! of what the eye does if it meets them. It bends the air round it, throws
//! off sparks, and leaves its trail. Each bounce takes some of it; what's
//! left is how long it has yet.
//!
//! Also the light watchers give off as they fight (`glow`): the vortex,
//! tears falling, blood.

use bevy::prelude::*;

use super::bloodjet::Jets;
use super::eyefire::EyeShots;
use super::watcher::{Watcher, clear};
use crate::canvas::Pixels;
use crate::creatures::{Harm, Health, Kinematics, Team, Tugged};
use crate::light::LightSource;
use crate::magic::runes::Emitter;
use crate::world::SimWorld;

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
/// It draws in who's within this many of its breadths, at this at most
/// (cells/s: a run gets away from it, standing doesn't).
const DRAWS: (f32, f32) = (1.75, 62.0);

/// A vortex, now.
#[derive(Clone, Copy, Debug)]
pub struct Whirl {
    pub at: Vec2,
    /// How far out it grinds (cells).
    pub reach: f32,
    /// How strong (0..1), and what it does a second at its heart (nothing
    /// yet, winding up).
    pub much: f32,
    pub hurts: f32,
    /// How far round it's turned (rad), which way.
    pub turn: f32,
    pub color: (u8, u8, u8),
}

/// How near who's `off` cells from its middle is to its heart (0 at its
/// edge, 1).
fn within(w: &Whirl, off: f32) -> f32 {
    (1.0 - off / w.reach.max(1.0)).clamp(0.0, 1.0)
}

pub(super) fn grind(
    mut commands: Commands,
    sim: Res<SimWorld>,
    eyes: Query<(Entity, &Watcher)>,
    mut bodies: Query<(Entity, &Kinematics, &mut Health, &Team, Has<crate::combat::Invulnerable>), Without<Watcher>>,
    names: Query<&crate::creatures::body::animation::Animator>,
) {
    for (eye, o) in &eyes {
        let Some(w) = o.whirl().filter(|w| w.hurts > 0.0) else { continue };
        for (who, k, mut h, team, safe) in &mut bodies {
            let b = &k.body;
            let near = ((w.at - b.pos).abs() - b.half).max(Vec2::ZERO).length();
            if !team.hunted() || h.hp <= 0.0 || near > w.reach * DRAWS.0 || !clear(&sim, w.at, b.pos) {
                continue;
            }
            // (Untouchable, they're through it.)
            if safe {
                continue;
            }
            let pull = 1.0 - near / (w.reach * DRAWS.0);
            commands.entity(who).try_insert(Tugged { to: w.at, speed: DRAWS.1 * w.much * (0.35 + 0.65 * pull), left: 0.05 });
            let deep = within(&w, near);
            if deep > 0.0 {
                let meant = w.hurts * w.much * (0.45 + 0.55 * deep) * DT;
                let dealt = h.linger(meant, Harm::Void, || crate::death::Cause::new(names.get(eye).map_or("A watcher".into(), |a| a.def.name.clone()), "torn apart in its vortex"));
                let round = (b.pos - w.at).perp().normalize_or(Vec2::X) * w.turn.signum();
                crate::creatures::body::hurt::spell(&mut commands, who, &h, meant, dealt, Harm::Void, b.pos, round, true);
            }
        }
    }
}

fn motes(color: (u8, u8, u8)) -> Emitter {
    let (r, g, b) = color;
    let pale = |c: u8| 255 - (255 - c) / 4;
    Emitter { count: 0.0, life: (0.2, 0.55), colors: vec![(pale(r), pale(g), pale(b)), color, (r / 2, g / 3, b / 2)], speed: 26.0, spread: 0.5, gravity: 0.0, drag: 1.6, size: 1.2, jitter: 1.0, glow: true }
}

/// What it draws in as it winds up, and flings off as it goes.
pub(super) fn sparks(eyes: Query<&Watcher>, mut sparks: ResMut<crate::vfx::Sparks>, mut n: Local<u32>) {
    for o in &eyes {
        let Some(w) = o.whirl() else { continue };
        *n = n.wrapping_add(1);
        for i in 0..2 {
            let way = Vec2::from_angle((*n as f32 * 2.399 + i as f32 * 2.7) % std::f32::consts::TAU);
            let round = way.perp() * w.turn.signum();
            if w.hurts > 0.0 {
                // (Off its rim, the way it turns.)
                sparks.emit(&motes(w.color), 1, w.at + way * w.reach * 0.9, round + way * 0.5, round * 110.0 * w.much);
            } else {
                // (In from round about.)
                sparks.emit(&motes(w.color), 1, w.at + way * w.reach * 1.9, round * 0.5 - way, -way * 90.0 * w.much + round * 45.0);
            }
        }
    }
}

/// Paint it: arms of light winding in to a dark heart, its rim torn. The
/// eye itself shows through its middle (`eye`: how far out that is).
pub(super) fn paint(px: &mut Pixels, w: &Whirl, eye: f32, fade: f32) {
    let n = (w.reach * 1.12).ceil() as i32;
    let (cr, cg, cb) = (w.color.0 as f32, w.color.1 as f32, w.color.2 as f32);
    let hand = if w.turn < 0.0 { -1.0 } else { 1.0 };
    for y in -n..=n {
        for x in -n..=n {
            let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let r = d.length();
            if r < eye * 0.9 || r > n as f32 {
                continue;
            }
            let (u, a) = (r / w.reach, d.y.atan2(d.x) * hand);
            // Four arms, winding tighter toward its heart; finer ones
            // between, going round faster.
            let wind = (u.max(0.05)).ln() * 3.4;
            let turn = w.turn.abs();
            let arm = (0.5 + 0.5 * ((a - turn) * 4.0 + wind * 4.0 * 0.62).sin()).powf(2.6);
            let fine = (0.5 + 0.5 * ((a - turn * 1.7) * 9.0 + wind * 6.0).sin()).powi(6);
            // (Its rim's ragged.)
            let edge = 1.0 + 0.10 * ((a - turn * 1.2) * 5.0).sin() + 0.05 * ((a - turn * 2.3) * 13.0).sin();
            let out = ((edge - u) / 0.28).clamp(0.0, 1.0);
            // (Dark round the eye, and between its arms.)
            let heart = ((r - eye * 0.9) / (eye * 0.35)).clamp(0.0, 1.0);
            let lit = (arm * (1.15 - 0.55 * u) + fine * 0.45) * heart;
            let hot = (lit - 0.62).max(0.0) * 2.2;
            let mix = |c: f32| ((c * (0.35 + 0.65 * lit.min(1.0)) + (255.0 - c) * hot.min(0.85)) as i32).clamp(0, 255) as u8;
            let alpha = (0.30 + 0.70 * lit.min(1.0)) * out * w.much * fade;
            let c = (w.at + d).floor().as_ivec2();
            px.over(c.x, c.y, [mix(cr), mix(cg), mix(cb)], alpha);
        }
    }
}

/// The lights watchers' doings give off, one for each: no lamps (a lamp
/// makes one squint).
#[derive(Component)]
pub struct Eyeglow;

#[allow(clippy::type_complexity)]
pub(super) fn glow(mut commands: Commands, eyes: Query<&Watcher>, shots: Res<EyeShots>, jets: Res<Jets>, mut lamps: Query<(Entity, &mut LightSource, &mut Transform), With<Eyeglow>>) {
    let mut want: Vec<(Vec2, [f32; 3])> = Vec::new();
    for o in &eyes {
        want.extend(o.shines());
    }
    want.extend(shots.lights());
    want.extend(jets.lights().map(|p| (p, [0.85, 0.16, 0.08])));
    let mut have = lamps.iter_mut();
    for (at, color) in want {
        match have.next() {
            Some((_, mut l, mut t)) => {
                l.color = color;
                t.translation = at.extend(0.0);
            }
            None => {
                commands.spawn((Name::new("Eye glow"), Eyeglow, LightSource { color, flicker: 0.0 }, Transform::from_translation(at.extend(0.0))));
            }
        }
    }
    for (e, ..) in have {
        commands.entity(e).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_grinds_hardest_at_its_heart_and_a_run_gets_away() {
        let w = Whirl { at: Vec2::ZERO, reach: 24.0, much: 1.0, hurts: 16.0, turn: 1.0, color: (200, 120, 40) };
        assert!(within(&w, 0.0) == 1.0 && within(&w, 24.0) == 0.0 && within(&w, 12.0) > within(&w, 20.0));
        // (A player runs about 100 cells/s.)
        assert!(DRAWS.1 < 80.0 && DRAWS.0 > 1.3);
    }
}
