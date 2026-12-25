//! The empty crown lifts loose loot and a fan of stone fragments. The
//! dangerous stones have a committed flight path. Loot remains collectible.
use super::*;
use crate::sound::PlaySound;

#[derive(Debug, Clone)]
pub(super) struct Stone {
    root: Vec2,
    locked: Option<Vec2>,
    at: Vec2,
    slot: f32,
    velocity: Vec2,
    life: f32,
}
const LIFT: f32 = 1.45;
pub(super) const RELEASE: f32 = 1.95;

pub(super) fn gather(d: &mut Dread, sim: &SimWorld, feet: Vec2) {
    d.rocks.clear();
    for i in -2..=2 {
        let slot = i as f32;
        let x = feet.x + slot * 39. + if i < 0 { -16. } else { 16. };
        let Some(at) = (0..78)
            .map(|n| Vec2::new(x, feet.y + 24. - n as f32))
            .find(|p| solid(sim, *p - Vec2::Y * 6.) && !solid(sim, *p))
        else {
            continue;
        };
        if !crate::creatures::moves::unwalled(sim, feet + Vec2::Y * 30., at) {
            continue;
        }
        d.rocks.push(Stone {
            root: at,
            locked: None,
            at,
            slot,
            velocity: Vec2::ZERO,
            life: 1.7,
        });
    }
}

pub(super) fn lift(
    q: Query<(&Dread, &Kinematics)>,
    mut loose: Query<&mut Kinematics, (With<crate::hands::Dropped>, Without<Dread>)>,
    sim: Res<SimWorld>,
) {
    for (d, k) in &q {
        let Doing::Gravity(t) = d.doing else { continue };
        if t >= RELEASE {
            continue;
        }
        for mut drop in &mut loose {
            let off = k.body.pos + Vec2::Y * 32. - drop.body.pos;
            if off.length() > 138. || !crate::creatures::moves::unwalled(&sim, drop.body.pos, k.body.pos) {
                continue;
            }
            if t < LIFT {
                drop.body.vel = off.clamp_length_max(78.) + Vec2::Y * 30.;
            } else if t < LIFT + DT {
                drop.body.vel = -off.normalize_or(Vec2::X) * 165. + Vec2::Y * 93.;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn tick(
    d: &mut Dread,
    owner: Entity,
    pos: Vec2,
    sim: &SimWorld,
    player: Option<(Entity, &Kinematics)>,
    hits: &mut MessageWriter<crate::combat::Hit>,
    sparks: &mut crate::vfx::Sparks,
    sounds: &mut MessageWriter<PlaySound>,
) {
    let phase = if let Doing::Gravity(t) = d.doing { Some(t) } else { None };
    d.rocks.retain_mut(|s| {
        if s.velocity == Vec2::ZERO {
            let Some(t) = phase else { return false };
            let u = (t / LIFT).min(1.);
            let nest = pos + Vec2::new(s.slot * 27., 66. - s.slot.abs() * 14. + (t * 7. + s.slot).sin() * 3.);
            let next = s.root.lerp(nest, u * u * (3. - 2. * u));
            if !crate::creatures::moves::unwalled(sim, s.at, next) {
                return false;
            }
            s.at = next;
            if t >= LIFT && s.locked.is_none() {
                // All five commit at the same instant. Moving now always helps.
                let Some((_, target)) = player else { return false };
                let aim = target.body.pos + Vec2::X * s.slot * 31.;
                s.locked = Some((aim - s.at).normalize_or(Vec2::NEG_Y));
            }
            if t >= RELEASE {
                s.velocity = s.locked.unwrap_or(Vec2::NEG_Y) * 264.;
                sounds.write(PlaySound::at("cast", s.at).volume(0.24).pitch(0.73 + s.slot * 0.07));
            }
            return true;
        }
        s.life -= DT;
        let (next, blocked) = flail::sweep(sim, s.at, s.at + s.velocity * DT, 4.);
        if let Some((me, k)) = player
            && captain::sweep_hits(s.at, next, k, 4.)
            && crate::creatures::moves::unwalled(sim, next, k.body.pos)
        {
            captain::strike(hits, owner, me, next, k.body.pos, 19.);
            s.life = 0.;
        }
        if blocked || s.life <= 0. {
            sparks.emit(&void_motes(), 10, next, -s.velocity.normalize_or_zero(), Vec2::splat(3.));
            return false;
        }
        s.at = next;
        true
    });
}

pub(super) fn draw(px: &mut crate::canvas::Pixels, d: &Dread) {
    for s in &d.rocks {
        let at = s.at;
        if s.velocity == Vec2::ZERO
            && let Some(dir) = s.locked
        {
            for i in [8., 12., 17., 23.] {
                let p = at + dir * i;
                disc(px, p, 1., [226, 200, 250, 255], [182, 151, 219, 255]);
            }
        }
        let r = 4.6 + s.slot.abs() * 0.35;
        disc(px, at, r + 1., [40, 26, 49, 255], [139, 106, 181, 255]);
        for j in -5i32..=5 {
            for i in -5i32..=5 {
                let cut = i + 2 * j;
                if i * i + j * j > r.powi(2) as i32 || cut < -8 {
                    continue;
                }
                let col = match j - i {
                    5.. => [211, 202, 211, 255],
                    2.. => [148, 140, 158, 255],
                    -3.. => [88, 78, 100, 255],
                    _ => [44, 38, 56, 255],
                };
                px.put(
                    at.x.floor() as i32 + i,
                    at.y.floor() as i32 + j,
                    if cut == 1 { [189, 144, 222, 255] } else { col },
                );
            }
        }
    }
}
