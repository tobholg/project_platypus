//! Slung webs (silk held by its own tension: a `strung` material, laid by
//! worldgen across a spiders' den, `lairs::orbs`): what moves on one sets
//! it swinging, and the wave runs out along its threads and dies away. For
//! the eye only (the cells never move, as the grass's sway): a grid of
//! springs, a node every few cells, only where there's web, each pulled
//! back to its place and toward its neighbours; `render` draws each web
//! cell off its place by them.
//!
//! Who isn't at home on it wades through it (`WebWalker`), tears it as they
//! struggle, and is felt: every spider about hears a web plucked.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use platypus_sim::{Cell, CellPos, World};

use crate::creatures::{Dormant, Kinematics, Team, WebWalker};
use crate::world::{SimWorld, TICK_HZ};

/// Cells to a node, each way (a power of two: this many bits).
const NODE_BITS: i32 = 2;
const NODE: f32 = (1 << NODE_BITS) as f32;
/// How hard a node's pulled toward its neighbours (the wave runs at the
/// root of this, nodes a second), to its place, and slowed.
const TENSION: f32 = 1500.0;
const HOME: f32 = 55.0;
const DAMP: f32 = 2.6;
/// A node swings at most this far (cells); at most this many at once.
const MOST: f32 = 3.4;
const NODES: usize = 5_000;
/// A wave spreads to a node beside it while it's this high; one that's come
/// to less than this is still.
const SPREADS: f32 = 0.12;
const STILL: f32 = 0.05;
/// Bodies move webs within this of a player (cells).
const NEAR: f32 = 700.0;
/// A body on it: carried along by its going (a share a second), weighing it
/// down (cells/s² a size of 24), plucking it this hard (cells/s) as a foot
/// comes down, once in so many cells.
const DRAG: f32 = 7.0;
const WEIGHT: f32 = 170.0;
const PLUCK: f32 = 58.0;
const STRIDE: f32 = 9.0;
/// Struggling through, each cell of it on them tears with this chance a
/// tick, from this fast (cells/s); a plucked web's heard this far, this
/// often (s).
const TEARS: u32 = 45;
const STRUGGLES: f32 = 8.0;
const FELT: (f32, f32) = (320.0, 0.6);

#[derive(Clone, Copy, Default)]
struct Node {
    disp: Vec2,
    vel: Vec2,
}

#[derive(Resource, Default)]
pub struct WebRipples {
    nodes: HashMap<(i32, i32), Node>,
}

/// Whether there's strung silk at a cell.
#[inline]
pub fn strung(world: &World, x: i32, y: i32) -> bool {
    world.get(CellPos::new(x, y)).is_some_and(|c| !c.is_air() && world.materials().phys(c.material).strung)
}

/// The silk in a node nearest its middle, if there's any in it.
fn web_in(world: &World, (nx, ny): (i32, i32)) -> bool {
    let n = 1 << NODE_BITS;
    (0..n).any(|y| (0..n).any(|x| strung(world, (nx << NODE_BITS) + x, (ny << NODE_BITS) + y)))
}

impl WebRipples {
    pub fn still(&self) -> bool {
        self.nodes.is_empty()
    }

    /// How many nodes are swinging, and the furthest of them (a readout).
    pub fn swing(&self) -> (usize, f32) {
        (self.nodes.len(), self.nodes.values().map(|n| n.disp.length()).fold(0.0, f32::max))
    }

    /// How far off its place the web at a cell is drawn.
    pub fn off(&self, x: i32, y: i32) -> Vec2 {
        let p = (Vec2::new(x as f32, y as f32) + 0.5) / NODE - 0.5;
        let (b, f) = (p.floor(), p - p.floor());
        let at = |dx: i32, dy: i32| self.nodes.get(&(b.x as i32 + dx, b.y as i32 + dy)).map(|n| n.disp);
        // (Of the nodes round it that swing: where there's no web, no say.)
        let (mut sum, mut w) = (Vec2::ZERO, 0.0);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            if let Some(d) = at(dx, dy) {
                let k = if dx == 0 { 1.0 - f.x } else { f.x } * if dy == 0 { 1.0 - f.y } else { f.y };
                (sum, w) = (sum + d * k, w + k);
            }
        }
        if w > 0.05 { sum / w * w.min(0.5) * 2.0 } else { Vec2::ZERO }
    }

    /// Sets the web near `at` going (cells/s), if there's web there.
    pub fn kick(&mut self, world: &World, at: Vec2, by: Vec2) {
        let k = ((at.x.floor() as i32) >> NODE_BITS, (at.y.floor() as i32) >> NODE_BITS);
        if self.nodes.contains_key(&k) || self.nodes.len() < NODES && web_in(world, k) {
            let n = self.nodes.entry(k).or_default();
            n.vel = (n.vel + by).clamp_length_max(160.0);
        }
    }

    fn step(&mut self, world: &World, dt: f32) {
        let old = self.nodes.clone();
        let mut spread: Vec<(i32, i32)> = Vec::new();
        for (&(x, y), n) in &mut self.nodes {
            let mut pull = Vec2::ZERO;
            for d in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let k = (x + d.0, y + d.1);
                match old.get(&k) {
                    Some(o) => pull += o.disp - n.disp,
                    // (Web there that's still: it's pulled at, and pulls. No
                    // web there: nothing to pull at.)
                    None if n.disp.length_squared() > SPREADS * SPREADS => spread.push(k),
                    None => {}
                }
            }
            n.vel += (pull * TENSION - n.disp * HOME * 4.0 - n.vel * DAMP) * dt;
        }
        for n in self.nodes.values_mut() {
            n.disp = (n.disp + n.vel * dt).clamp_length_max(MOST);
        }
        self.nodes.retain(|_, n| n.disp.length() > STILL || n.vel.length() > 0.8);
        for k in spread {
            if self.nodes.len() >= NODES {
                break;
            }
            if !self.nodes.contains_key(&k) && web_in(world, k) {
                self.nodes.insert(k, Node::default());
            }
        }
    }
}

/// What moves on a web, or through it, sets it swinging: bodies (their
/// weight, each step they take), arrows, strands and bolts.
fn excite(
    time: Res<Time>,
    sim: Res<SimWorld>,
    mut webs: ResMut<WebRipples>,
    bodies: Query<(&Kinematics, Has<WebWalker>), Without<Dormant>>,
    players: Query<&Kinematics, With<crate::creatures::player::LocalPlayer>>,
    arrows: Query<(&Transform, &crate::archery::Arrow)>,
    bolts: Query<&crate::magic::Spell>,
) {
    let dt = time.delta_secs().min(0.05);
    let world = &sim.world;
    let near: Vec<Vec2> = players.iter().map(|k| k.body.pos).collect();
    let by_us = |p: Vec2| near.iter().any(|n| n.distance(p) < NEAR);
    for (k, walker) in &bodies {
        let b = &k.body;
        if !by_us(b.pos) {
            continue;
        }
        let moved = (b.pos - k.prev_pos) * TICK_HZ as f32;
        let held = if walker && k.loco.clinging().is_some() { 1.0 } else { 0.35 };
        let push = moved.clamp_length_max(260.0) * DRAG * dt * held - Vec2::Y * WEIGHT * held * (b.half.x / 12.0).min(2.0) * dt;
        let (nx, ny) = ((b.half.x / NODE).ceil() as i32, (b.half.y / NODE).ceil() as i32);
        for y in -ny..=ny {
            for x in -nx..=nx {
                webs.kick(world, b.pos + Vec2::new(x as f32, y as f32) * NODE, push);
            }
        }
        // (A foot down, a pluck: out at its edge, one side then the other,
        // across the way it goes.)
        let gone = |p: Vec2| ((p.x + p.y * 1.3) / STRIDE).floor();
        if moved.length() > 12.0 && gone(b.pos) != gone(k.prev_pos) {
            let side = if gone(b.pos).rem_euclid(2.0) < 1.0 { 1.0 } else { -1.0 };
            let (way, across) = (moved.normalize(), moved.normalize().perp() * side);
            let at = b.pos + way * b.half.x + across * b.half.y;
            for d in [Vec2::ZERO, way * NODE, -way * NODE, across * NODE] {
                webs.kick(world, at + d, -across * PLUCK);
            }
        }
    }
    for (t, a) in &arrows {
        if a.flying() && by_us(t.translation.truncate()) {
            webs.kick(world, t.translation.truncate(), a.vel * 0.12);
        }
    }
    for b in &bolts {
        let (pos, vel) = b.flight();
        if by_us(pos) {
            webs.kick(world, pos, vel * 0.12);
        }
    }
    if webs.nodes.is_empty() {
        return;
    }
    // (Small steps: steady at any frame rate.)
    let steps = (dt / 0.0085).ceil().max(1.0);
    for _ in 0..steps as i32 {
        webs.step(world, dt / steps);
    }
}

/// Who wades through one tears it, and is felt by what lives on it.
fn struggle(mut sim: ResMut<SimWorld>, bodies: Query<(&Kinematics, Option<&Team>), (Without<WebWalker>, Without<Dormant>)>, players: Query<&Kinematics, With<crate::creatures::player::LocalPlayer>>, mut alerts: MessageWriter<crate::creatures::brain::senses::SoundAlert>, mut sounds: MessageWriter<crate::sound::PlaySound>, (mut tick, mut quiet): (Local<u64>, Local<f32>)) {
    *tick += 1;
    *quiet -= 1.0 / TICK_HZ as f32;
    let near: Vec<Vec2> = players.iter().map(|k| k.body.pos).collect();
    let mut torn: Vec<CellPos> = Vec::new();
    for (k, team) in &bodies {
        let b = &k.body;
        if k.body.vel.length() < STRUGGLES || !near.iter().any(|n| n.distance(b.pos) < NEAR) {
            continue;
        }
        let (lo, hi) = b.cells_at(b.pos);
        let mut on = false;
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                if strung(&sim.world, x, y) {
                    on = true;
                    if platypus_sim::rng::hash(&[*tick, x as u64, y as u64]).is_multiple_of(TEARS as u64) {
                        torn.push(CellPos::new(x, y));
                    }
                }
            }
        }
        if on && team.is_some_and(|t| t.hunted()) && *quiet <= 0.0 {
            *quiet = FELT.1;
            alerts.write(crate::creatures::brain::senses::SoundAlert { at: b.pos, reach: FELT.0, sure: 0.6 });
            sounds.write(crate::sound::PlaySound::at("silk", b.pos).pitch(1.7).volume(0.3));
        }
    }
    for p in torn {
        sim.world.set(p, Cell::AIR);
    }
}

pub struct WebsPlugin;

impl Plugin for WebsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WebRipples>().add_systems(Update, excite).add_systems(FixedUpdate, struggle);
    }
}
