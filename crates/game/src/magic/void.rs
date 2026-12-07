//! Void magic (DESIGN §7b): space itself.
//!
//! - Blink (`Payload::Blink`): the caster is where the spell lands (beside
//!   the wall, if it hit one), moving as they were.
//! - Rifts (`Carrier::Rift`): a tear in the air where you aim, in pairs.
//!   The first of a caster's pair pulls what's near into it (creatures,
//!   by their heft; spells and arrows; drops, rubble in flight; the water
//!   and sand at its mouth). What goes into either comes out of the
//!   other, going the way it was and faster, and isn't pulled again till
//!   it's clear.
//!   Cast again, the older is replaced. One alone only pulls. A rift
//!   closes after twenty seconds.
//! - Swap (`Payload::Swap`): the caster and the body the spell hit change
//!   places.
//! - Stasis (`Payload::Stasis`): a bubble where it lands, for a few
//!   seconds: bodies and spells inside stop where they are, and go on as
//!   they were when it bursts (freeze a fireball, walk round it).

use std::collections::HashMap;

use bevy::prelude::*;
use platypus_physics::{Grid, Occupancy};
use platypus_sim::rng::Rng;
use platypus_sim::{CellPos, Kind, Particle};

use super::Spell;
use crate::creatures::{Kinematics, WorldGrid};
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprite, CanvasSprites};
use crate::light::LightSource;
use crate::vfx::Sparks;
use crate::world::{ChunkLoader, SimWorld, TICK_HZ};

const DT: f32 = (1.0 / TICK_HZ) as f32;
/// A rift's radius (cells), and how near its heart a body's middle goes in.
const RIFT: f32 = 18.0;
const RIFT_IN: f32 = 12.0;
/// Seconds a rift stays open, and to open and to close.
const PORTAL_LIFE: f32 = 20.0;
const RIFT_OPENS: f32 = 0.25;
/// Seconds before something that went through can go through again (or
/// be pulled: it's thrown clear first).
const COOLDOWN: f32 = 1.5;
/// How far the way in pulls from (cells), and how hard at its heart
/// (cells/s², a body of heft 1; spells and arrows as hard again), less the
/// further off.
const PULL_REACH: f32 = 110.0;
const PULL: f32 = 3200.0;
/// The share of its speed something dragged keeps, a tick.
const DRAG_KEPT: f32 = 0.985;
/// What comes out is this much faster than it went in, and no slower than
/// this (cells/s).
const OUT_FASTER: f32 = 1.4;
const OUT_LEAST: f32 = 200.0;
/// Cells of liquid or sand a rift takes in a tick, at most.
const POUR: usize = 63;
/// How fast what pours out leaves (cells a tick).
const POUR_SPEED: f32 = 2.4;
/// How far back from where a blink lands it looks for room (cells).
const BLINK_BACK: i32 = 60;
/// Rift colours: the way in, the way out.
const COLORS: [(u8, u8, u8); 2] = [(130, 110, 255), (255, 150, 50)];
/// Above the light overlay (as beams are).
const Z_VOID: f32 = 15.7;

/// What void spells did this tick (from `fly`), carried out after it.
pub enum Act {
    Blink { caster: Entity, at: Vec2, dir: Vec2 },
    Portal { caster: Entity, at: Vec2 },
    Swap { caster: Entity, with: Entity },
    Stasis { at: Vec2, radius: f32, secs: f32 },
}

#[derive(Resource, Default)]
pub struct Acts(pub Vec<Act>);

/// A rift: where, whose, and which of their pair (0 the way in, 1 the
/// way out); seconds left, and open.
#[derive(Component)]
pub struct Portal {
    pub owner: Entity,
    pub at: Vec2,
    pub which: usize,
    left: f32,
    age: f32,
}

impl Portal {
    /// How big it is now (cells): opening, open, closing.
    fn radius(&self) -> f32 {
        RIFT * (self.age / RIFT_OPENS).min(self.left / RIFT_OPENS).clamp(0.0, 1.0)
    }
}

/// Each caster's pair: the portals open (by which), and which opens next.
#[derive(Resource, Default)]
pub struct Pairs(HashMap<Entity, ([Option<Entity>; 2], usize)>);

/// A stasis bubble.
#[derive(Component)]
pub struct Stasis {
    pub at: Vec2,
    pub radius: f32,
    left: f32,
}

/// A body held in stasis: where it's held, and how it was moving.
#[derive(Component)]
pub struct Held {
    pos: Vec2,
    vel: Vec2,
}

/// Things that just went through a portal (seconds before they can again).
/// And what a rift's dragging, and how fast.
#[derive(Resource, Default)]
pub struct Recent(HashMap<Entity, f32>, HashMap<Entity, Vec2>);

/// Room for a box of half size `half` at `at`: nothing solid in it.
fn fits(grid: &WorldGrid, at: Vec2, half: Vec2) -> bool {
    let (lo, hi) = ((at - half).floor().as_ivec2(), (at + half - Vec2::splat(0.01)).floor().as_ivec2());
    (lo.y..=hi.y).all(|y| (lo.x..=hi.x).all(|x| matches!(grid.occupancy(x, y), Occupancy::Empty | Occupancy::Liquid)))
}

/// Carry out the void spells that landed this tick.
#[allow(clippy::too_many_arguments)]
pub fn act(
    mut commands: Commands,
    sim: Res<SimWorld>,
    mut acts: ResMut<Acts>,
    mut pairs: ResMut<Pairs>,
    mut sparks: ResMut<Sparks>,
    mut bodies: Query<&mut Kinematics>,
    portals: Query<&Portal>,
) {
    let grid = WorldGrid(&sim.world);
    for a in std::mem::take(&mut acts.0) {
        match a {
            Act::Blink { caster, at, dir } => {
                let Ok(mut k) = bodies.get_mut(caster) else { continue };
                let half = k.body.half;
                // Back along the way it came until there's room (standing up
                // off what it landed on, if need be).
                let back = dir.normalize_or(Vec2::X);
                let lift = (half.y * 2.0 + 3.0) as i32;
                let Some(to) = (0..BLINK_BACK).flat_map(|i| (0..=lift).map(move |l| at - back * (half.max_element() * 0.5 + i as f32) + Vec2::Y * l as f32)).find(|&p| fits(&grid, p, half)) else { continue };
                sparks.emit(&BLINK, BLINK.count as usize, k.body.pos, Vec2::Y, Vec2::ZERO);
                sparks.emit(&BLINK, BLINK.count as usize, to, Vec2::Y, Vec2::ZERO);
                k.body.pos = to;
                k.prev_pos = to;
            }
            Act::Portal { caster, at } => {
                let (open, next) = pairs.0.entry(caster).or_default();
                let which = *next;
                if let Some(old) = open[which].take()
                    && portals.get(old).is_ok()
                {
                    commands.entity(old).despawn();
                }
                let (r, g, b) = COLORS[which];
                let e = commands
                    .spawn((
                        Name::new("Rift"),
                        Portal { owner: caster, at, which, left: PORTAL_LIFE, age: 0.0 },
                        LightSource { color: [r as f32 / 255.0 * 1.8, g as f32 / 255.0 * 1.8, b as f32 / 255.0 * 1.8], flicker: 0.15 },
                        Transform::from_translation(at.extend(0.0)),
                    ))
                    .id();
                open[which] = Some(e);
                *next = 1 - which;
                sparks.emit(&BLINK, BLINK.count as usize, at, Vec2::Y, Vec2::ZERO);
            }
            Act::Swap { caster, with } => {
                // Each where the other stood (feet where its feet were),
                // if there's room for both; moving as they were.
                let Ok([mut a, mut b]) = bodies.get_many_mut([caster, with]) else { continue };
                let stand = |who: &Kinematics, at: &Kinematics| Vec2::new(at.body.pos.x, at.body.pos.y - at.body.half.y + who.body.half.y);
                let room = |want: Vec2, half: Vec2| (0..=8).map(|l| want + Vec2::Y * l as f32).find(|&p| fits(&grid, p, half));
                let (Some(pa), Some(pb)) = (room(stand(&a, &b), a.body.half), room(stand(&b, &a), b.body.half)) else { continue };
                for (k, to) in [(&mut *a, pa), (&mut *b, pb)] {
                    sparks.emit(&BLINK, BLINK.count as usize, k.body.pos, Vec2::Y, Vec2::ZERO);
                    k.body.pos = to;
                    k.prev_pos = to;
                }
            }
            Act::Stasis { at, radius, secs } => {
                commands.spawn((Name::new("Stasis"), Stasis { at, radius, left: secs }, LightSource { color: [0.5, 0.35, 0.9], flicker: 0.05 }, Transform::from_translation(at.extend(0.0))));
            }
        }
    }
}

/// Rifts age and close; a pair whose rift closed opens that one next.
pub fn age(mut commands: Commands, mut pairs: ResMut<Pairs>, mut portals: Query<(Entity, &mut Portal)>, mut recent: ResMut<Recent>) {
    for (e, mut p) in &mut portals {
        p.left -= DT;
        p.age += DT;
        if p.left <= 0.0 {
            commands.entity(e).despawn();
            if let Some((open, next)) = pairs.0.get_mut(&p.owner) {
                open[p.which] = None;
                *next = p.which;
            }
        }
    }
    recent.0.retain(|_, t| {
        *t -= DT;
        *t > 0.0
    });
}

/// The other of a portal's pair, if it's open.
fn twin<'a>(pairs: &Pairs, portals: &'a Query<(Entity, &Portal)>, p: &Portal) -> Option<&'a Portal> {
    let (open, _) = pairs.0.get(&p.owner)?;
    open[1 - p.which].and_then(|e| portals.get(e).ok()).map(|(_, q)| q)
}

/// Out of a rift at `out`: something that went into its twin going at
/// `v` comes out going the same way, faster (`OUT_FASTER`, `OUT_LEAST` at
/// least; straight up if it was hardly moving), `clear` from its heart.
fn carry(out: Vec2, v: Vec2, clear: f32) -> (Vec2, Vec2) {
    let dir = if v.length() > 20.0 { v.normalize() } else { Vec2::Y };
    (out + dir * clear, dir * (v.length() * OUT_FASTER).max(OUT_LEAST))
}

/// How hard the way in at `rift` pulls what's at `p` (cells/s², toward
/// it): none past its reach, most at its heart.
fn pull(rift: Vec2, p: Vec2) -> Vec2 {
    let to = rift - p;
    let d = to.length();
    if d >= PULL_REACH || d < 0.5 {
        return Vec2::ZERO;
    }
    to / d * PULL * (1.0 - d / PULL_REACH)
}

type Traveller<'a> = (Entity, &'a mut Kinematics, Has<Held>, Option<&'a crate::creatures::body::animation::Animator>);

/// The way in pulls what's near it; what reaches its heart comes out of
/// the way out: bodies, spells, arrows, what's flying, and the liquid and
/// sand at its mouth.
#[allow(clippy::too_many_arguments)]
pub fn through(
    mut sim: ResMut<SimWorld>,
    pairs: Res<Pairs>,
    mut recent: ResMut<Recent>,
    mut sparks: ResMut<Sparks>,
    portals: Query<(Entity, &Portal)>,
    mut bodies: Query<Traveller>,
    mut spells: Query<(Entity, &mut Spell)>,
    mut arrows: Query<(Entity, &mut Transform, &mut crate::archery::Arrow)>,
) {
    if portals.is_empty() {
        return;
    }
    let pairs = &*pairs;
    let recent = &mut *recent;
    let mut seen = Vec::new();
    for (pe, a) in &portals {
        if a.radius() < RIFT * 0.9 {
            continue;
        }
        // (Either is a way through to the other; only the first pulls.)
        let pulls = a.which == 0;
        let out = twin(pairs, &portals, a).filter(|b| b.radius() >= RIFT * 0.9).map(|b| b.at);
        // Bodies: dragged in (not its caster, who walks in), and through.
        for (e, mut k, held, anim) in &mut bodies {
            if held || recent.0.contains_key(&e) {
                continue;
            }
            let k = &mut *k;
            let d = k.body.pos.distance(a.at);
            let half = k.body.half;
            if d < RIFT_IN + half.min_element() {
                let Some(out) = out else { continue };
                let grid = WorldGrid(&sim.world);
                let clear = RIFT + half.length() * 0.5;
                // (Out the way it was going, or any way there's room.)
                let ways = std::iter::once(k.body.vel).chain((0..8).map(|i| Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_4) * k.body.vel.length().max(1.0)));
                let Some((pos, vel)) = ways.map(|v| carry(out, v, clear)).find(|&(p, _)| fits(&grid, p, half)) else { continue };
                sparks.emit(&BLINK, 12, k.body.pos, Vec2::Y, Vec2::ZERO);
                sparks.emit(&BLINK, 12, pos, vel, Vec2::ZERO);
                k.body.pos = pos;
                k.prev_pos = pos;
                k.loco.knock(&mut k.body, vel, 0.25);
                recent.0.insert(e, COOLDOWN);
            } else if pulls && e != a.owner {
                let heft = anim.map_or(1.0, |an| an.def.heft.max(0.5).sqrt());
                let acc = pull(a.at, k.body.pos) / heft;
                // (Hard enough to move it: it's off its feet and dragged,
                // faster and faster, its own legs and its weight no help
                // (the drag is kept here: on the ground a stunned body
                // stops dead each tick). Too heavy, it only leans.)
                if acc.length() > 250.0 {
                    let v = recent.1.get(&e).copied().unwrap_or(k.body.vel) * DRAG_KEPT + acc * DT;
                    recent.1.insert(e, v);
                    seen.push(e);
                    k.loco.knock(&mut k.body, v, DT * 3.0);
                } else {
                    k.body.vel += acc * DT;
                }
            }
        }
        // Spells and arrows in flight: bent toward it, and through.
        for (e, mut s) in &mut spells {
            if recent.0.contains_key(&e) {
                continue;
            }
            if s.pos.distance(a.at) < RIFT_IN {
                let Some(out) = out else { continue };
                let (pos, vel) = carry(out, s.vel, RIFT);
                s.pos = pos;
                s.prev = pos;
                s.vel = vel;
                recent.0.insert(e, COOLDOWN);
            } else if pulls {
                let acc = pull(a.at, s.pos) * 2.0;
                s.vel += acc * DT;
            }
        }
        for (e, mut tf, mut arrow) in &mut arrows {
            if !arrow.flying() || recent.0.contains_key(&e) {
                continue;
            }
            let p = tf.translation.truncate();
            if p.distance(a.at) < RIFT_IN {
                let Some(out) = out else { continue };
                let (pos, vel) = carry(out, arrow.vel, RIFT);
                tf.translation = pos.extend(tf.translation.z);
                arrow.vel = vel;
                recent.0.insert(e, COOLDOWN);
            } else if pulls {
                let acc = pull(a.at, p) * 2.0;
                arrow.vel += acc * DT;
            }
        }
        // What's flying (drops, rubble, sparks of the world): the same,
        // the first's way only (as the liquid and sand at its mouth).
        if !pulls {
            continue;
        }
        let world = &mut sim.world;
        let mut rng = Rng::seeded(&[world.tick(), pe.to_bits(), 0x9087]);
        let mut any = || rng.next_u32() as f32 / u32::MAX as f32;
        // (The sim's particles move in cells a tick.)
        let per_tick = DT * DT;
        for q in world.particles_mut() {
            let p = Vec2::from(q.pos);
            if p.distance(a.at) < RIFT_IN {
                if let Some(out) = out {
                    let way = Vec2::from_angle(any() * std::f32::consts::TAU);
                    q.pos = (out + way * RIFT * 0.6).into();
                    q.vel = (way * POUR_SPEED * (0.5 + any())).into();
                }
            } else {
                let acc = pull(a.at, p) * per_tick * 1.5;
                q.vel = [q.vel[0] + acc.x, q.vel[1] + acc.y];
            }
        }
        // The liquid and sand at its mouth pour out of the other.
        let Some(out) = out else { continue };
        let mats = world.materials().clone();
        let r = RIFT as i32 + 2;
        let mut poured = 0;
        'mouth: for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy > r * r {
                    continue;
                }
                let q = CellPos::from_world(a.at.x + dx as f32, a.at.y + dy as f32);
                let Some(c) = world.get(q) else { continue };
                if c.is_air() || !matches!(mats.phys(c.material).kind, Kind::Liquid | Kind::Powder) {
                    continue;
                }
                let Some(c) = world.pluck(q) else { continue };
                let way = Vec2::from_angle(any() * std::f32::consts::TAU);
                let at = out + way * RIFT * 0.6;
                let v = way * POUR_SPEED * (0.5 + any());
                world.emit(Particle::new([at.x, at.y], [v.x, v.y], c, 120, platypus_sim::Landing::Settle));
                poured += 1;
                if poured >= POUR {
                    break 'mouth;
                }
            }
        }
    }
    recent.1.retain(|e, _| seen.contains(e));
}

/// Stasis: what's inside a bubble is held where it is (spells stop too:
/// `fly` skips them); when the bubble bursts it goes on as it was.
#[allow(clippy::too_many_arguments)]
pub fn stasis(
    mut commands: Commands,
    mut bubbles: Query<(Entity, &mut Stasis)>,
    mut bodies: Query<(Entity, &mut Kinematics, Option<&Held>)>,
    mut spells: Query<&mut Spell>,
    mut sparks: ResMut<Sparks>,
) {
    let mut live = Vec::new();
    for (e, mut s) in &mut bubbles {
        s.left -= DT;
        if s.left <= 0.0 {
            commands.entity(e).despawn();
            sparks.emit(&BLINK, 40, s.at, Vec2::Y, Vec2::ZERO);
        } else {
            live.push((s.at, s.radius));
        }
    }
    let inside = |p: Vec2| live.iter().any(|(at, r)| p.distance(*at) <= *r);
    for (e, mut k, held) in &mut bodies {
        match (held, inside(k.body.pos)) {
            (None, true) => {
                commands.entity(e).try_insert(Held { pos: k.body.pos, vel: k.body.vel });
                k.body.vel = Vec2::ZERO;
            }
            (Some(h), true) => {
                let k = &mut *k;
                k.body.pos = h.pos;
                k.prev_pos = h.pos;
                k.body.vel = Vec2::ZERO;
                // (No control while held: a creature can't walk off.)
                k.loco.knock(&mut k.body, Vec2::ZERO, DT * 2.0);
            }
            (Some(h), false) => {
                // Let go: as it was.
                k.body.vel = h.vel;
                commands.entity(e).remove::<Held>();
            }
            (None, false) => {}
        }
    }
    for mut s in &mut spells {
        s.held = inside(s.pos);
    }
}

/// Pin held bodies after everything has moved this tick (movement ran on
/// them anyway).
pub fn pin(mut bodies: Query<(&mut Kinematics, &Held)>) {
    for (mut k, h) in &mut bodies {
        k.body.pos = h.pos;
        k.prev_pos = h.pos;
        k.body.vel = Vec2::ZERO;
    }
}

#[derive(Resource)]
pub struct VoidCanvas(Canvas);

impl Default for VoidCanvas {
    fn default() -> Self {
        VoidCanvas(Canvas::new("Void", Z_VOID))
    }
}

/// Rifts (a swirling tear in the air) and stasis bubbles, a cell at a time.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    mut commands: Commands,
    time: Res<Time>,
    mut canvas: ResMut<VoidCanvas>,
    mut images: ResMut<Assets<Image>>,
    camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>,
    portals: Query<&Portal>,
    bubbles: Query<&Stasis>,
    mut sprites: CanvasSprites,
    held: Query<&Transform, (With<Held>, Without<CanvasSprite>)>,
) {
    let Ok((cam, loader)) = camera.single() else { return };
    let any = !portals.is_empty() || !bubbles.is_empty();
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, any) else { return };
    let t = time.elapsed_secs();
    for p in &portals {
        let (r, g, b) = COLORS[p.which];
        let big = p.radius();
        if big < 0.5 {
            continue;
        }
        // A tear in the air: a dark heart, arms of its colour winding
        // round it (in, the way in; out, the way out), a bright ragged
        // rim; and motes spiralling the same way, in from far off or out.
        let turn = if p.which == 0 { 1.0 } else { -1.0 };
        let pale = [r, g, b].map(|c| ((c as u16 + 255) / 2) as u8);
        let n = big.ceil() as i32 + 2;
        for dy in -n..=n {
            for dx in -n..=n {
                let v = Vec2::new(dx as f32, dy as f32);
                let (d, a) = (v.length(), v.y.atan2(v.x));
                let rim = big + (a * 5.0 + t * 6.0 * turn).sin() * 0.9 + (a * 11.0 - t * 9.0).sin() * 0.5;
                if d > rim {
                    continue;
                }
                let c = (p.at + v).floor().as_ivec2();
                let arm = (a * 3.0 + d * 0.55 * turn + t * 7.0 * turn).sin();
                let col = if d > rim - 1.4 {
                    [pale[0], pale[1], pale[2], 255]
                } else if arm > 0.55 {
                    let k = d / big;
                    [(r as f32 * k) as u8, (g as f32 * k) as u8, (b as f32 * k) as u8, 255]
                } else {
                    [6, 3, 14, 245]
                };
                px.put(c.x, c.y, col);
            }
        }
        for i in 0..22u32 {
            let seed = i.wrapping_mul(2654435761);
            let phase = ((t * 0.9 + (seed % 1000) as f32 / 1000.0) % 1.0) * if p.which == 0 { 1.0 } else { -1.0 };
            let k = if p.which == 0 { 1.0 - phase } else { -phase };
            let far = if p.which == 0 { PULL_REACH * 0.6 } else { RIFT * 2.6 };
            let d = big + (far - big) * k;
            let a = (seed >> 10) as f32 * 0.01 + (1.0 - k) * 5.0 * turn;
            let c = (p.at + Vec2::from_angle(a) * d).floor().as_ivec2();
            px.put(c.x, c.y, [pale[0], pale[1], pale[2], (60.0 + 190.0 * (1.0 - k)) as u8]);
        }
    }
    for s in &bubbles {
        // A thin shimmering shell and a faint violet haze.
        let n = (s.radius * 6.0) as i32;
        for i in 0..n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU + t * 0.6;
            let wobble = (a * 5.0 + t * 3.0).sin() * 0.6;
            let c = (s.at + Vec2::from_angle(a) * (s.radius + wobble)).floor().as_ivec2();
            let bright = (((a * 3.0 - t * 2.0).sin() * 0.5 + 0.5) * 120.0) as u8;
            px.put(c.x, c.y, [150 + bright / 2, 110 + bright / 3, 255, 200]);
        }
        let r = s.radius as i32;
        for y in -r..=r {
            for x in -r..=r {
                if !((x * 7 + y * 13) as u32).wrapping_mul(2654435761).is_multiple_of(9) || x * x + y * y > r * r {
                    continue;
                }
                let c = (s.at + Vec2::new(x as f32, y as f32)).floor().as_ivec2();
                px.put(c.x, c.y, [120, 90, 220, 60]);
            }
        }
    }
    // What's held glints.
    for tf in &held {
        let c = tf.translation.truncate().floor().as_ivec2();
        px.put(c.x, c.y + 14, [200, 180, 255, 200]);
    }
}

/// A blink's (and a portal's) flash of violet.
static BLINK: std::sync::LazyLock<super::runes::Emitter> = std::sync::LazyLock::new(|| super::runes::Emitter {
    count: 30.0,
    life: (0.2, 0.6),
    colors: vec![(240, 220, 255), (170, 120, 255), (80, 40, 160)],
    speed: 105.0,
    spread: std::f32::consts::PI,
    gravity: 0.0,
    drag: 3.0,
    size: 1.2,
    jitter: 0.0,
    glow: true,
});

#[cfg(test)]
mod tests {
    use super::*;

    /// What goes into a rift comes out of the other going the same way,
    /// faster, clear of its heart; hardly moving, it's thrown up out of it.
    #[test]
    fn out_of_a_rift_the_way_it_went_in_and_faster() {
        let out = Vec2::new(100.0, 50.0);
        let (pos, vel) = carry(out, Vec2::new(0.0, -300.0), 14.0);
        assert!((pos - Vec2::new(100.0, 36.0)).length() < 1e-3, "below its heart, still falling: {pos}");
        assert!((vel - Vec2::new(0.0, -420.0)).length() < 1e-3, "and faster: {vel}");
        let (_, slow) = carry(out, Vec2::new(5.0, 0.0), 14.0);
        assert!((slow - Vec2::new(0.0, OUT_LEAST)).length() < 1e-3, "dragged in slowly: thrown up out of it: {slow}");
    }

    /// The way in pulls toward itself, harder the nearer, not past its reach.
    #[test]
    fn a_rift_pulls_what_is_near_it() {
        let at = Vec2::new(0.0, 0.0);
        let (near, far) = (pull(at, Vec2::new(PULL_REACH * 0.25, 0.0)), pull(at, Vec2::new(PULL_REACH * 0.75, 0.0)));
        assert!(near.x < 0.0 && far.x < 0.0 && near.length() > far.length() * 2.0, "near {near}, far {far}");
        assert_eq!(pull(at, Vec2::new(PULL_REACH + 1.0, 0.0)), Vec2::ZERO);
    }
}
