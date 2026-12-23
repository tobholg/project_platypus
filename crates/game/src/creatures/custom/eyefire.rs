//! What watchers shoot (`watcher.rs`), in flight and after:
//!
//! - **Tears**: heavy, lobbed high, each down on the spot it was aimed at
//!   (marked on the ground, filling as it comes). They splash, and leave a
//!   pool: blight, an elder's acid. Keep moving.
//! - **Shards** of its iris: straight and quick, a fan of them with a gap.
//!   They stick in rock, tick, and burst a moment later.
//! - **Bolts**, a pupil's (`pupil.rs`): slow. Struck, one goes back at the
//!   pupil that shot it, and hurts it more than it would have you.
//!
//! A blade across a tear or a shard breaks it in the air; a repulsor turns
//! any of them back; in a slow field they crawl. A dash goes through them,
//! a shield takes them: they're blows as any (`combat::Hit`).

use bevy::prelude::*;
use platypus_sim::CellPos;

use super::watcher::{ground, sees_through, solid};
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprites, Pixels};
use crate::creatures::{Harm, Kinematics, Team};
use crate::magic::runes::Emitter;
use crate::world::{ChunkLoader, SimWorld};

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
/// A tear takes this long to come down where it was aimed; it falls so fast
/// (cells/s²), and splashes this far about.
pub const TEAR_FLIES: f32 = 1.25;
const TEAR_FALLS: f32 = 300.0;
const SPLASH: f32 = 9.0;
/// A shard's pace (cells/s) and how long it flies; in rock, it bursts after
/// this long, this far about, for this share of its bite.
pub const SHARD_PACE: f32 = 260.0;
const SHARD_FLIES: f32 = 1.5;
pub const TICKS: f32 = 1.0;
const BURST: f32 = 7.0;
const BURST_SHARE: f32 = 0.7;
/// A bolt's pace, how long it flies; struck back: its pace, its bite (times
/// what it'd have done you).
pub const BOLT_PACE: f32 = 105.0;
const BOLT_FLIES: f32 = 3.2;
const BACK: (f32, f32) = (2.4, 2.2);

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    /// Where it'll land; whether it's acid.
    Tear { mark: Vec2, acid: bool },
    /// Stuck in rock this long (none: flying).
    Shard { stuck: Option<f32> },
    /// Turned back by one.
    Bolt { back: Option<Entity> },
}

#[derive(Clone, Debug)]
struct Shot {
    what: What,
    by: Entity,
    pos: Vec2,
    vel: Vec2,
    age: f32,
    hurts: f32,
    /// How big it is (1; an elder's more).
    size: f32,
}

/// All of them.
#[derive(Resource, Default)]
pub struct EyeShots(Vec<Shot>);

/// How a tear must leave `from` to be at `to` in `secs`.
fn lob(from: Vec2, to: Vec2, secs: f32) -> Vec2 {
    // (Its fall goes by steps, each a step ahead of the smooth curve.)
    (to - from) / secs + Vec2::Y * TEAR_FALLS * (secs + DT) * 0.5
}

/// The ways a fan of `many` shards goes about `aim`, `apart` (rad) from
/// each other, the one `gap` from the middle left out.
pub fn fan(aim: Vec2, many: i32, apart: f32, gap: i32) -> impl Iterator<Item = Vec2> {
    let half = many / 2;
    (-half..=half).filter(move |i| *i != gap).map(move |i| Vec2::from_angle(i as f32 * apart).rotate(aim))
}

impl EyeShots {
    /// A tear at the ground under (or at) `at`.
    pub fn tear(&mut self, sim: &SimWorld, by: Entity, from: Vec2, at: Vec2, hurts: f32, size: f32, acid: bool) {
        let mark = Vec2::new(at.x, ground(sim, at, 60).unwrap_or(at.y));
        self.0.push(Shot { what: What::Tear { mark, acid }, by, pos: from, vel: lob(from, mark, TEAR_FLIES), age: 0.0, hurts, size });
    }

    pub fn shard(&mut self, by: Entity, from: Vec2, way: Vec2, hurts: f32, size: f32) {
        self.0.push(Shot { what: What::Shard { stuck: None }, by, pos: from, vel: way * SHARD_PACE, age: 0.0, hurts, size });
    }

    pub fn bolt(&mut self, by: Entity, from: Vec2, way: Vec2, hurts: f32) {
        self.0.push(Shot { what: What::Bolt { back: None }, by, pos: from, vel: way * BOLT_PACE, age: 0.0, hurts, size: 1.0 });
    }

    /// Where its shards are stuck in rock, about to burst (a scenario's).
    pub fn stuck(&self) -> impl Iterator<Item = Vec2> + '_ {
        self.0.iter().filter(|s| matches!(s.what, What::Shard { stuck: Some(_) })).map(|s| s.pos)
    }

    /// How many there are: tears, shards flying, shards in rock, bolts, and
    /// bolts struck back (a scenario's log).
    pub fn count(&self) -> [usize; 5] {
        let mut n = [0; 5];
        for s in &self.0 {
            n[match s.what {
                What::Tear { .. } => 0,
                What::Shard { stuck: None } => 1,
                What::Shard { .. } => 2,
                What::Bolt { back: None } => 3,
                What::Bolt { .. } => 4,
            }] += 1;
        }
        n
    }

    /// The nearest bolt coming at `p` (a scenario strikes it).
    pub fn bolt_near(&self, p: Vec2) -> Option<Vec2> {
        self.0.iter().filter(|s| matches!(s.what, What::Bolt { back: None })).map(|s| s.pos).min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
    }
}

fn spray(colors: [(u8, u8, u8); 3], speed: f32, gravity: f32) -> Emitter {
    Emitter { count: 0.0, life: (0.15, 0.5), colors: colors.to_vec(), speed, spread: 1.5, gravity, drag: 1.5, size: 1.3, jitter: 0.0, glow: true }
}

const BLIGHT: [(u8, u8, u8); 3] = [(235, 190, 255), (150, 50, 200), (60, 20, 90)];
const ACID: [(u8, u8, u8); 3] = [(225, 255, 170), (120, 230, 50), (40, 110, 20)];
const CRYSTAL: [(u8, u8, u8); 3] = [(255, 250, 230), (240, 190, 90), (120, 70, 30)];
const BOLT: [(u8, u8, u8); 3] = [(255, 215, 215), (235, 60, 90), (90, 14, 40)];

/// How far a point is off a body's box.
fn off(k: &Kinematics, p: Vec2) -> f32 {
    ((p - k.body.pos).abs() - k.body.half).max(Vec2::ZERO).length()
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn fly(
    mut shots: ResMut<EyeShots>,
    mut sim: ResMut<SimWorld>,
    mut fields: ResMut<crate::magic::field::Fields>,
    blades: Res<crate::combat::LiveBlades>,
    bodies: Query<(Entity, &Kinematics, &Team, Has<crate::combat::Invulnerable>)>,
    (mut hits, mut sounds): (MessageWriter<crate::combat::Hit>, MessageWriter<crate::sound::PlaySound>),
    mut sparks: ResMut<crate::vfx::Sparks>,
) {
    let where_is = |e: Entity| bodies.get(e).ok().map(|b| b.1.body.pos);
    let mut pools = Vec::new();
    shots.0.retain_mut(|s| {
        let dt = DT * if fields.slow_at(s.pos) { crate::magic::field::SLOW } else { 1.0 };
        s.age += dt;
        // What it can hurt: those it hunts (or, struck back, its own side).
        let turned = matches!(s.what, What::Bolt { back: Some(_) });
        let foe = |t: &Team| t.hunted() != turned;
        let mut strike = |who: Entity, damage: f32, harm: Harm, at: Vec2, dir: Vec2, by: Entity, weight: f32| {
            hits.write(crate::combat::Hit { by: Some(by), target: who, damage, harm, knock: Vec2::new(dir.x * 60.0, 30.0), stun: 0.08, at, dir, weight, crit: false });
        };
        // In rock: ticking, then it bursts.
        if let What::Shard { stuck: Some(t) } = &mut s.what {
            *t += dt;
            if *t < TICKS {
                return true;
            }
            sparks.emit(&spray(CRYSTAL, 150.0, 60.0), 16, s.pos, -s.vel.normalize_or_zero(), Vec2::ZERO);
            sounds.write(crate::sound::PlaySound::at("snap", s.pos).pitch(1.5).volume(0.5));
            for (who, k, t, safe) in &bodies {
                if t.hunted() && !safe && off(k, s.pos) < BURST * s.size && sees_through(&sim, s.pos - s.vel.normalize_or_zero() * 2.0, k.body.pos) {
                    strike(who, s.hurts * BURST_SHARE, Harm::Pierce, s.pos, (k.body.pos - s.pos).normalize_or(Vec2::Y), s.by, 0.6);
                }
            }
            return false;
        }
        if matches!(s.what, What::Tear { .. }) {
            s.vel.y -= TEAR_FALLS * dt;
        }
        let (was, now) = (s.pos, s.pos + s.vel * dt);
        // A repulsor turns it.
        if fields.turns(was, now) {
            s.vel = -s.vel;
            sounds.write(crate::sound::PlaySound::at("thoom", was).volume(0.6).pitch(1.3));
            if let What::Bolt { back } = &mut s.what {
                *back = Some(s.by);
            }
            return true;
        }
        // A blade across it.
        let struck = blades.0.iter().find(|b| bodies.get(b.who).is_ok_and(|w| w.2.hunted()) && b.cells.iter().any(|c| c.distance(now) < 3.5 + s.size || c.distance(was) < 3.5 + s.size)).map(|b| (b.who, b.dir));
        match (struck, &mut s.what) {
            (Some((who, dir)), What::Bolt { back }) if back.is_none() => {
                // Back at the one that shot it (gone: the way the blow went).
                let way = where_is(s.by).map_or(dir, |p| p - was).normalize_or(-s.vel.normalize_or(Vec2::X));
                *back = Some(who);
                (s.vel, s.age, s.hurts) = (way * BOLT_PACE * BACK.0, 0.0, s.hurts * BACK.1);
                sounds.write(crate::sound::PlaySound::at("parry", was).pitch(1.4).volume(0.8));
                sparks.emit(&spray(BOLT, 120.0, 0.0), 14, was, way, Vec2::ZERO);
                return true;
            }
            (Some((_, dir)), What::Tear { acid, .. }) => {
                sounds.write(crate::sound::PlaySound::at("splash", was).pitch(1.5).volume(0.6));
                sparks.emit(&spray(if *acid { ACID } else { BLIGHT }, 130.0, 260.0), 22, was, dir, Vec2::ZERO);
                return false;
            }
            (Some((_, dir)), What::Shard { .. }) => {
                sounds.write(crate::sound::PlaySound::at("snap", was).pitch(1.9).volume(0.6));
                sparks.emit(&spray(CRYSTAL, 130.0, 160.0), 12, was, dir, Vec2::ZERO);
                return false;
            }
            _ => {}
        }
        // On its way, a cell at a time.
        let n = (was.distance(now)).ceil().max(1.0) as i32;
        let dir = s.vel.normalize_or(Vec2::NEG_Y);
        for i in 1..=n {
            let p = was.lerp(now, i as f32 / n as f32);
            let body = bodies.iter().find(|(e, k, t, safe)| foe(t) && !safe && off(k, p) < 1.0 + s.size && (*e != s.by || turned));
            let rock = solid(&sim, p);
            match s.what {
                What::Tear { acid, .. } if rock || body.is_some() => {
                    for (who, k, t, safe) in &bodies {
                        if t.hunted() && !safe && off(k, s.pos) < SPLASH * s.size {
                            strike(who, s.hurts, if acid { Harm::Acid } else { Harm::Poison }, s.pos, (k.body.pos - s.pos).normalize_or(Vec2::Y), s.by, 0.8);
                        }
                    }
                    // (Acid eats down as it lies: a little of it, for a dip
                    // in the floor and not a shaft you can't get out of.)
                    let wide = if acid { 1.5 } else { 3.5 };
                    pools.push((s.pos, (wide * s.size).round() as i32, if acid { "acid" } else { "blight" }));
                    sparks.emit(&spray(if acid { ACID } else { BLIGHT }, 150.0, 260.0), 34, s.pos, Vec2::Y, Vec2::ZERO);
                    sounds.write(crate::sound::PlaySound::at("splash", s.pos).pitch(0.8).volume(0.9));
                    return false;
                }
                What::Shard { .. } | What::Bolt { .. } if body.is_some() => {
                    let (who, ..) = body.unwrap();
                    let (harm, by, colors) = match s.what {
                        What::Bolt { back } => (Harm::Void, back.unwrap_or(s.by), BOLT),
                        _ => (Harm::Pierce, s.by, CRYSTAL),
                    };
                    strike(who, s.hurts, harm, p, dir, by, 0.9);
                    sparks.emit(&spray(colors, 130.0, 80.0), 16, p, -dir, Vec2::ZERO);
                    return false;
                }
                What::Shard { .. } if rock => {
                    s.what = What::Shard { stuck: Some(0.0) };
                    sounds.write(crate::sound::PlaySound::at("frost_set", s.pos).pitch(1.3).volume(0.6));
                    return true;
                }
                What::Bolt { .. } if rock => {
                    sparks.emit(&spray(BOLT, 90.0, 40.0), 12, s.pos, -dir, Vec2::ZERO);
                    sounds.write(crate::sound::PlaySound::at("spit", s.pos).pitch(1.7).volume(0.4));
                    return false;
                }
                _ => s.pos = p,
            }
        }
        match s.what {
            What::Tear { acid, .. } => sparks.trail(&spray(if acid { ACID } else { BLIGHT }, 14.0, 120.0), 0.6, s.pos, -s.vel, Vec2::ZERO),
            What::Shard { .. } => sparks.trail(&spray(CRYSTAL, 8.0, 0.0), 0.4, s.pos, -s.vel, Vec2::ZERO),
            What::Bolt { .. } => sparks.trail(&spray(BOLT, 10.0, 0.0), 0.6, s.pos, -s.vel, Vec2::ZERO),
        }
        s.age < match s.what {
            What::Tear { .. } => 5.0,
            What::Shard { .. } => SHARD_FLIES,
            What::Bolt { .. } => BOLT_FLIES,
        }
    });
    for (at, radius, material) in pools {
        if let Some(material) = sim.materials().id(material) {
            sim.queue(platypus_sim::WorldEdit::Paint { center: CellPos::from_world(at.x, at.y), radius, material, overwrite: false });
        }
    }
}

/// Over the dark: they're to be seen coming.
#[derive(Resource)]
pub struct EyeShotsCanvas(Canvas);

impl Default for EyeShotsCanvas {
    fn default() -> Self {
        EyeShotsCanvas(Canvas::new("Watchers' shots", 15.7))
    }
}

/// A blob at `c`: `long` along `way`, `wide` across, its middle hot.
fn blob(px: &mut Pixels, c: Vec2, way: Vec2, long: f32, wide: f32, taper: f32, colors: [(u8, u8, u8); 3]) {
    let n = long.max(wide).ceil() as i32 + 1;
    for y in -n..=n {
        for x in -n..=n {
            let p = (c + Vec2::new(x as f32, y as f32)).floor() + 0.5;
            let d = p - c;
            let (u, v) = (d.dot(way) / long, d.dot(way.perp()));
            if u.abs() > 1.0 {
                continue;
            }
            // (Round ahead, drawn out behind.)
            let half = wide * (1.0 - u * u).sqrt() * (1.0 - taper * (0.5 - u * 0.5));
            if v.abs() > half {
                continue;
            }
            let r = (u * u + (v / wide).powi(2)).sqrt();
            let (r8, g8, b8) = if r < 0.42 { colors[0] } else if r < 0.8 { colors[1] } else { colors[2] };
            px.put(p.x as i32, p.y as i32, [r8, g8, b8, 255]);
        }
    }
}

pub(super) fn draw(mut commands: Commands, mut canvas: ResMut<EyeShotsCanvas>, mut images: ResMut<Assets<Image>>, camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>, shots: Res<EyeShots>, mut sprites: CanvasSprites) {
    let Ok((cam, loader)) = camera.single() else { return };
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, !shots.0.is_empty()) else { return };
    for s in &shots.0 {
        let way = s.vel.normalize_or(Vec2::NEG_Y);
        match s.what {
            What::Tear { mark, acid } => {
                // Where it'll land: a flat ring, a fuller one closing on it.
                let (r, u) = (SPLASH * s.size, (s.age / TEAR_FLIES).min(1.0));
                let (cr, cg, cb) = if acid { ACID[1] } else { (200, 90, 245) };
                let n = (r * 7.0) as i32;
                for i in 0..n {
                    let a = Vec2::from_angle(i as f32 / n as f32 * std::f32::consts::TAU);
                    for (r, alpha) in [(r, 210.0), (r * (2.2 - 1.2 * u), 60.0 + 140.0 * u)] {
                        let p = (mark + Vec2::new(a.x * r, a.y * r * 0.24 + 1.0)).floor().as_ivec2();
                        px.put(p.x, p.y, [cr, cg, cb, alpha as u8]);
                    }
                }
                blob(&mut px, s.pos, way, 7.0 * s.size, 4.4 * s.size, 0.8, if acid { ACID } else { BLIGHT });
            }
            What::Shard { stuck } => {
                // (Ticking, it flashes: faster as it's nearly up.)
                let hot = stuck.is_some_and(|t| (t * t * 9.0).fract() < 0.4);
                let c = if hot { [(255, 255, 255), (255, 235, 180), (255, 160, 70)] } else { CRYSTAL };
                blob(&mut px, s.pos, way, 5.0 * s.size, 1.7 * s.size, 0.3, c);
            }
            What::Bolt { .. } => {
                blob(&mut px, s.pos, way, 4.0, 3.2, 0.3, BOLT);
                // (Its slit of a pupil.)
                for y in -1..=1 {
                    let p = s.pos.floor().as_ivec2();
                    px.put(p.x, p.y + y, [30, 4, 14, 255]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tear_lands_where_its_marked() {
        let (from, to) = (Vec2::new(100.0, 90.0), Vec2::new(20.0, 0.0));
        let (mut p, mut v, mut t) = (from, lob(from, to, TEAR_FLIES), 0.0);
        while t < TEAR_FLIES {
            v.y -= TEAR_FALLS * DT;
            p += v * DT;
            t += DT;
        }
        assert!(p.distance(to) < 6.0, "{p}");
    }

    #[test]
    fn a_fan_leaves_its_gap_open() {
        let apart = 0.2;
        for gap in [-1, 0, 1] {
            let ways: Vec<Vec2> = fan(Vec2::X, 7, apart, gap).collect();
            assert_eq!(ways.len(), 6);
            let through = Vec2::from_angle(gap as f32 * apart);
            // (Nothing within a slot of its middle.)
            assert!(ways.iter().all(|w| w.angle_to(through).abs() > apart * 0.99));
        }
    }
}
