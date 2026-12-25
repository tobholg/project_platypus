//! Blood under pressure: what a watcher's eye bursts into (`watcher.rs`),
//! and an elder's eyes in the walls spit (`wall_eye.rs`). A jet's a string of
//! gouts, one a tick, each on its own way from there: so it hangs behind
//! where it's pointed as a hose's does, sags, and stops at what's in its way.
//! It scalds and shoves who it meets, bursts on rock, runs down it, and lies
//! there boiling (`boiling_blood`) till it's blood and steam.
//!
//! A dash goes through it; rock stops it. It's not a blow: nobody's given a
//! moment's grace by it, and it goes on hurting as long as they're in it.

use bevy::prelude::*;
use platypus_sim::{CellPos, WorldEdit};

use super::watcher::solid;
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprites, Pixels};
use crate::creatures::{Harm, Health, Kinematics, Team, Tugged};
use crate::magic::runes::Emitter;
use crate::world::{ChunkLoader, SimWorld};

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
/// A gout falls this fast (cells/s²), and is spray after this long (s).
const FALLS: f32 = 150.0;
const FLIES: f32 = 1.1;
/// It shoves who's in it along at this (cells/s; a run's about 100).
const SHOVES: f32 = 55.0;
/// One gout in so many leaves blood where it bursts, this much of it.
const LEAVES: (u64, i32) = (2, 1);
/// Two of a jet's further apart than this aren't joined up (cells).
const JOINS: f32 = 16.0;

#[derive(Clone, Debug)]
struct Gout {
    by: Entity,
    /// Which jet it's of, and which of that jet's it is (by tick).
    jet: u32,
    nth: u64,
    pos: Vec2,
    vel: Vec2,
    age: f32,
    /// What it does to who it meets, and how thick it is (cells, half).
    hurts: f32,
    wide: f32,
}

/// All that's in the air.
#[derive(Resource, Default)]
pub struct Jets {
    gouts: Vec<Gout>,
    tick: u64,
    /// The last jet's number.
    jets: u32,
}

impl Jets {
    /// A new jet's number.
    pub fn open(&mut self) -> u32 {
        self.jets += 1;
        self.jets
    }

    /// This tick's gout of `jet`.
    pub fn spurt(&mut self, by: Entity, jet: u32, pos: Vec2, vel: Vec2, hurts: f32, wide: f32) {
        self.gouts.push(Gout { by, jet, nth: self.tick, pos, vel, age: 0.0, hurts, wide });
    }

    /// Burst: `many` of them, all ways.
    pub fn burst(&mut self, by: Entity, at: Vec2, from: f32, many: u32, pace: f32, hurts: f32) {
        for i in 0..many {
            let way = Vec2::from_angle((i as f32 + 0.5 * (i % 3) as f32) / many as f32 * std::f32::consts::TAU);
            // (Each a jet of one: they aren't joined up.)
            let jet = self.open();
            self.spurt(by, jet, at + way * from, way * pace * (0.6 + 0.4 * ((i * 7 % 5) as f32 / 4.0)) + Vec2::Y * 40.0, hurts, 2.2);
        }
    }

    /// Where it lights the dark from: every so often along it.
    pub fn lights(&self) -> impl Iterator<Item = Vec2> + '_ {
        self.gouts.iter().filter(|g| g.nth.is_multiple_of(7)).map(|g| g.pos)
    }
}

fn spray(count: f32) -> Emitter {
    Emitter { count, life: (0.2, 0.7), colors: vec![(255, 120, 90), (196, 22, 26), (110, 8, 14)], speed: 85.0, spread: 1.1, gravity: 320.0, drag: 1.4, size: 1.3, jitter: 1.0, glow: false }
}

/// Steam off it.
fn steam() -> Emitter {
    Emitter { count: 1.0, life: (0.5, 1.2), colors: vec![(226, 200, 196), (196, 160, 158), (150, 112, 112)], speed: 16.0, spread: 0.9, gravity: -34.0, drag: 1.6, size: 2.2, jitter: 3.0, glow: false }
}

/// How far it's dropped, `secs` on its way (cells).
pub fn drops(secs: f32) -> f32 {
    0.5 * FALLS * secs * secs
}

/// How a gout moves in a tick.
fn step(pos: Vec2, vel: &mut Vec2) -> Vec2 {
    vel.y -= FALLS * DT;
    pos + *vel * DT
}

pub(super) fn fly(
    mut commands: Commands,
    mut jets: ResMut<Jets>,
    mut sim: ResMut<SimWorld>,
    mut bodies: Query<(Entity, &Kinematics, &mut Health, &Team, Has<crate::combat::Invulnerable>)>,
    names: Query<&crate::creatures::body::animation::Animator>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
) {
    jets.tick += 1;
    if jets.gouts.is_empty() {
        return;
    }
    let mut stains = Vec::new();
    jets.gouts.retain_mut(|g| {
        g.age += DT;
        let (was, to) = (g.pos, step(g.pos, &mut g.vel));
        let dir = g.vel.normalize_or(Vec2::NEG_Y);
        if (g.nth + (g.age / DT) as u64).is_multiple_of(11) {
            sparks.emit(&steam(), 1, g.pos, Vec2::Y, g.vel * 0.15);
        }
        let n = was.distance(to).ceil().max(1.0) as i32;
        for i in 1..=n {
            let p = was.lerp(to, i as f32 / n as f32);
            if let Some((who, k, mut h, ..)) = bodies.iter_mut().find(|(e, k, h, t, safe)| *e != g.by && t.hunted() && !safe && h.hp > 0.0 && ((p - k.body.pos).abs() - k.body.half).max(Vec2::ZERO).length() < g.wide) {
                let dealt = h.linger(g.hurts, Harm::Fire, || {
                    let name = names.get(g.by).map_or("Something".into(), |a| a.def.name.clone());
                    crate::death::Cause::new(name, "scalded")
                });
                crate::creatures::body::hurt::spell(&mut commands, who, &h, g.hurts, dealt, Harm::Fire, p, dir, true);
                commands.entity(who).try_insert(Tugged { to: k.body.pos + dir * 60.0, speed: SHOVES, left: 0.05 });
                sparks.emit(&spray(0.0), 3, p, -dir + Vec2::Y * 0.4, Vec2::ZERO);
                return false;
            }
            if solid(&sim, p) {
                sparks.emit(&spray(0.0), 4, g.pos, -dir + Vec2::Y * 0.5, Vec2::ZERO);
                sparks.emit(&steam(), 1, g.pos, Vec2::Y, Vec2::ZERO);
                if g.nth.is_multiple_of(9) {
                    sounds.write(crate::sound::PlaySound::at("splash", p).pitch(0.8).volume(0.5));
                }
                if g.nth.is_multiple_of(LEAVES.0) {
                    stains.push(g.pos);
                }
                return false;
            }
            g.pos = p;
        }
        if g.age > FLIES {
            sparks.emit(&spray(0.0), 2, g.pos, dir, g.vel * 0.5);
        }
        g.age <= FLIES
    });
    if let Some(blood) = sim.materials().id("boiling_blood") {
        for at in stains {
            sim.queue(WorldEdit::Paint { center: CellPos::from_world(at.x, at.y), radius: LEAVES.1, material: blood, overwrite: false });
        }
    }
}

/// Over the dark: it glows of its own heat.
#[derive(Resource)]
pub struct JetCanvas(Canvas);

impl Default for JetCanvas {
    fn default() -> Self {
        JetCanvas(Canvas::new("Blood jets", 15.65))
    }
}

/// A round of it at `p`, `r` across (half).
fn dab(px: &mut Pixels, p: Vec2, r: f32, a: f32, col: [u8; 3]) {
    let n = r.ceil() as i32;
    for y in -n..=n {
        for x in -n..=n {
            if Vec2::new(x as f32, y as f32).length() <= r.max(0.5) {
                let c = (p + Vec2::new(x as f32, y as f32)).floor().as_ivec2();
                px.over(c.x, c.y, col, a);
            }
        }
    }
}

/// Its rim, its body: each this much of its thickness, all of one before any
/// of the next (so it runs together).
const LAYERS: [(f32, [u8; 3]); 2] = [(1.0, [74, 4, 12]), (0.68, [158, 12, 18])];
/// What of it is hot enough to shine: flecks of it, here and there.
const FLECK: [u8; 3] = [236, 84, 58];

/// Any gout's own number (0..1), its `k`th.
fn own(g: &Gout, k: u64) -> f32 {
    ((g.nth.wrapping_mul(2_654_435_761).wrapping_add(k.wrapping_mul(40_503_977)) >> 9) % 1000) as f32 / 1000.0
}

pub(super) fn draw(mut commands: Commands, mut canvas: ResMut<JetCanvas>, mut images: ResMut<Assets<Image>>, camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>, jets: Res<Jets>, mut sprites: CanvasSprites) {
    let Ok((cam, loader)) = camera.single() else { return };
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, !jets.gouts.is_empty()) else { return };
    // (It swells as it slows and frays; lumps in it, no two the same.)
    let thick = |g: &Gout| g.wide * (0.7 + 0.7 * g.age) * (0.55 + 0.75 * own(g, 0));
    // (In the order they left it, each jet's by itself: each joined to the
    // one after it.)
    for (share, col) in LAYERS {
        for (i, g) in jets.gouts.iter().enumerate() {
            let next = jets.gouts[i + 1..].iter().find(|o| o.jet == g.jet).filter(|o| o.nth - g.nth <= 2 && o.pos.distance(g.pos) < JOINS);
            let fade = (1.0 - (g.age / FLIES).powi(4)).clamp(0.0, 1.0);
            let Some(o) = next else {
                dab(&mut px, g.pos, thick(g) * share, fade, col);
                continue;
            };
            let n = g.pos.distance(o.pos).ceil().max(1.0) as i32;
            for s in 0..n {
                let u = s as f32 / n as f32;
                dab(&mut px, g.pos.lerp(o.pos, u), (thick(g) + (thick(o) - thick(g)) * u) * share, fade, col);
            }
        }
    }
    for g in &jets.gouts {
        let (way, fade) = (g.vel.normalize_or(Vec2::X), (1.0 - (g.age / FLIES).powi(4)).clamp(0.0, 1.0));
        if own(g, 1) < 0.4 {
            let from = g.pos + way.perp() * (own(g, 2) - 0.3) * g.wide * 0.7;
            for s in 0..(2.0 + own(g, 3) * 5.0) as i32 {
                let c = (from + way * s as f32).floor().as_ivec2();
                px.over(c.x, c.y, FLECK, fade);
            }
        }
        // Gobs torn off its sides, further out the longer it's flown.
        if own(g, 4) < 0.45 {
            let side = if own(g, 5) < 0.5 { 1.0 } else { -1.0 };
            let off = way.perp() * side * g.wide * (0.9 + g.age * (2.0 + 5.0 * own(g, 6))) - Vec2::Y * g.age * g.age * 30.0;
            let r = 0.6 + 1.1 * own(g, 7);
            dab(&mut px, g.pos + off, r + 0.6, fade, LAYERS[0].1);
            dab(&mut px, g.pos + off, r * 0.7, fade, LAYERS[1].1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shot along the level it reaches across a room before it's spray, and
    /// hasn't dropped out from under itself.
    #[test]
    fn it_reaches_across_a_room() {
        let (mut p, mut v) = (Vec2::ZERO, Vec2::X * 330.0);
        while p.x < 200.0 {
            p = step(p, &mut v);
        }
        assert!(p.y > -40.0, "down {} at 200", p.y);
        assert!(330.0 * FLIES > 250.0);
    }

    #[test]
    fn gouts_of_a_burst_go_all_ways() {
        let mut jets = Jets::default();
        jets.burst(Entity::PLACEHOLDER, Vec2::ZERO, 5.0, 24, 160.0, 2.0);
        for way in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
            assert!(jets.gouts.iter().any(|g| g.pos.dot(way) > 4.0));
        }
        // (Each its own: nothing joins them up.)
        assert!(jets.gouts.windows(2).all(|w| w[0].jet != w[1].jet));
    }
}
