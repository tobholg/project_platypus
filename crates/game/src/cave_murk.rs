//! The cave murk: the murk's heavier kin, deep under the ground. Where the
//! space murk is a cloud, this one's a liquid: its motes have weight, so
//! it pours.
//!
//! - **It pours.** Its motes fall, press on each other (so it spreads and
//!   pools, taking the shape of what it's in) and are drawn to its heart.
//!   Its heart leads the way, a little ahead of its mass; the mass flows
//!   after it.
//! - **It falls.** Off a ledge, down a shaft, it just drops, splats flat
//!   and pulls itself back together.
//! - **It clings.** Motes against rock stick, so it creeps up walls and
//!   hangs from ceilings.
//! - **It squeezes.** Points, not cells: it finds its way through cracks
//!   a cell wide, a trickle at a time, where you can't follow.
//! - **Its edge smoulders** a dull ember (the space one's is violet).
//!
//! (Stage 1: how it moves. Not yet: what it does to you, what hurts it,
//! the lights it eats, where it lives.)
//!
//! Like the space murk, not in the cell grid: points, reading the grid for
//! rock, drawn a cell at a time on a canvas.

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use platypus_sim::rng::hash;
use platypus_sim::{CellPos, Kind};

use crate::creatures::{Harm, Health, Kinematics};
use crate::creatures::player::LocalPlayer;
use crate::light::LightSource;
use crate::magic::runes::Emitter;
use crate::world::{SimWorld, TICK_HZ, TickSet};

pub struct CaveMurkPlugin;

/// Its name in the dev menu's Creatures tab.
pub const KIND: &str = "cave_murk";

impl Plugin for CaveMurkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CaveMurks>()
            .init_resource::<CaveCanvas>()
            .add_systems(FixedUpdate, live.in_set(TickSet::Bodies).after(crate::creatures::move_creatures))
            .add_systems(Update, numbers)
            .add_systems(PostUpdate, show.before(bevy::transform::TransformSystems::Propagate));
    }
}

/// Motes in it.
const MOTES: usize = 1500;
/// Its motes' weight (cells/s²; you fall at 1350).
const GRAVITY: f32 = 480.0;
/// Motes closer than this (cells) push apart, this hard; and drag each
/// other along (how thick it is, as a liquid).
const PRESS_R: f32 = 1.7;
const PRESS: f32 = 1400.0;
const THICKNESS: f32 = 9.0;
/// Drawn to its heart: so hard a cell off, no harder than at so far.
const PULL: f32 = 55.0;
const PULL_FAR: f32 = 24.0;
/// Against rock: what's left of its weight (it sticks), and how much it
/// drags (s⁻¹). Climbing, it gathers itself: none of its weight against
/// rock, this much off it (it hauls itself up its own film), drawn to its
/// heart so much harder.
const CLING: f32 = 0.12;
const CLIMB_WEIGHT: f32 = 0.08;
const CLIMB_PULL: f32 = 1.8;
const STICKY: f32 = 3.5;
/// Its heart: how fast it goes (cells/s), how hard it's held to its mass.
/// It goes on while so much of it's this near its heart (cells).
const KEEP: f32 = 0.22;
const KEEP_R: f32 = 14.0;
const CRAWL: f32 = 34.0;
const HELD: f32 = 6.0;
/// Waited this long (s) for its mass, its heart goes back to it.
const WAIT: f32 = 2.5;
/// Behind its heart (more than this far back along its way: its cost,
/// two a cell), it flows along its way this fast (cells/s), so hard.
const FLOW_BEHIND: u32 = 16;
const FLOW_FROM: f32 = 22.0;
const FLOW: f32 = 120.0;
const FLOW_K: f32 = 5.0;
/// Its heart's hollow (cells), and its glow.
const CORE_R: f32 = 4.5;
/// It looks for its way (to you) every so many ticks; it comes for you
/// from so far (cells).
const PATH_EVERY: u64 = 12;
/// Its motes it finds the way for, no further off its mass than this.
const SPREAD_MOST: i32 = 220;
/// And round it all so far (cells): a way out round the long way.
const MARGIN: i32 = 64;
const AGGRO: f32 = 260.0;
/// Once after you, it gives up only this far off.
const LEASH: f32 = 420.0;
/// Its way: the point so many cells along it.
const AHEAD: usize = 14;
/// Falling this fast (cells/s), then stopped: a splat.
const SPLAT_FROM: f32 = 100.0;
/// Fastest a mote goes (cells/s).
const TOP: f32 = 520.0;
/// Its middle: its motes so near its heart (cells).
const MASS_R: f32 = 34.0;
/// Over you: so many of its motes on you, it eats at you (health/s) and
/// holds you (drag, s⁻¹).
const ENGULF: usize = 40;
const ENGULF_HIT: f32 = 8.0;
const ENGULF_DRAG: f32 = 5.0;
/// It starts eating at you with so few of its motes on you (more, harder,
/// full at `ENGULF`); this near you (cells), it reaches for you: its motes
/// so near you climb you, this hard.
const ENGULF_FROM: usize = 6;
const REACH: f32 = 18.0;
const GRAB_R: f32 = 12.0;
const GRAB: f32 = 900.0;
/// Cut off from its body (no drop touching it back to its heart), a drop
/// barely feels its heart (it falls, it doesn't fly back); cut off this
/// long (s), it seeps back to it through the rock this fast (cells/s);
/// touching it again, it's its body again.
const LOOSE: f32 = 0.08;
/// Its body's told block by block, so big (cells).
const BLOCK: f32 = 4.0;
const SEEP_AFTER: f32 = 2.0;
const SEEP: f32 = 45.0;
/// Its health; a blow at its heart does half as much again. Torn, it
/// keeps this share of its motes at the least (the rest go as it's hurt).
const HP: f32 = 600.0;
const HEART_HIT: f32 = 1.5;
const LEAST: f32 = 0.35;
/// Where shots read it: motes counted in squares this big (cells); a
/// square with this many is thick (a shot stops there).
const BIN: f32 = 2.0;
const THICK: u16 = 2;
/// A blade cuts it once a swing (ticks before the same blade may again).
const CUT_AGAIN: u64 = 18;
/// Dead: it spills apart and fades this long (s).
const DIE: f32 = 2.2;
/// Eating at you, it gulps every so often (s): what it's eaten since.
const GULP: f32 = 0.5;
/// Its attacks: the first so long (s) after it's after you, then one every
/// so often (s, and up to so much more).
const ATTACK_FIRST: f32 = 2.0;
const ATTACK_EVERY: (f32, f32) = (3.0, 2.5);
/// Lunging: from this near to this far (cells). It coils so long (s),
/// gathering itself (drawn so much harder to its heart), then flies at
/// about this speed (cells/s), its motes this near its heart with it; it
/// hits so hard, flinging you.
const LUNGE_R: (f32, f32) = (14.0, 60.0);
const COIL: f32 = 0.6;
const COIL_PULL: f32 = 2.5;
const LUNGE_SPEED: f32 = 150.0;
const LUNGE_TAKES: f32 = 16.0;
const LUNGE_HIT: f32 = 12.0;
const LUNGE_KNOCK: f32 = 260.0;
/// Globs: so many, so many motes each, from this near to this far
/// (cells), about so fast; each hurts so much and slimes you: drags you
/// (s⁻¹) so long (s).
const GLOBS: usize = 3;
const GLOB_MOTES: usize = 30;
const GLOB_R: (f32, f32) = (22.0, 120.0);
const GLOB_SPEED: f32 = 170.0;
const GLOB_HIT: f32 = 4.0;
const SLIME: f32 = 4.0;
const SLIMED: f32 = 1.6;
/// Over you (this far across, this far up), it lets go and falls on you,
/// hitting so hard where it lands, so near.
const DROP_ACROSS: f32 = 12.0;
const DROP_UP: (f32, f32) = (10.0, 90.0);
const DROP_HIT: f32 = 16.0;
const DROP_NEAR: f32 = 12.0;

/// A glob of it in flight, so many motes.
struct Glob {
    pos: Vec2,
    vel: Vec2,
    n: usize,
    /// Below nought: not thrown yet.
    age: f32,
}

/// Thrown from `from` to land on `to`, about so fast: the velocity.
fn lob(from: Vec2, to: Vec2, speed: f32) -> Vec2 {
    let d = to - from;
    let t = (d.length() / speed).clamp(0.25, 1.1);
    d / t + Vec2::Y * 0.5 * GRAVITY * t
}

fn unit(seed: &[u64]) -> f32 {
    (hash(seed) % 100_000) as f32 / 100_000.0
}

/// Rock (or anything solid) at `p`; unloaded is rock too (it doesn't go
/// where the world isn't).
fn solid_cell(sim: &SimWorld, p: IVec2) -> bool {
    let mats = sim.world.materials();
    sim.world.get(CellPos::new(p.x, p.y)).is_none_or(|c| !c.is_air() && matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder))
}

/// Nothing solid on the straight line from `a` to `b`.
fn clear(sim: &SimWorld, a: Vec2, b: Vec2) -> bool {
    let n = (a.distance(b) * 2.0).ceil().max(1.0) as usize;
    (0..=n).all(|i| !solid(sim, a.lerp(b, i as f32 / n as f32)))
}

fn solid(sim: &SimWorld, p: Vec2) -> bool {
    solid_cell(sim, p.floor().as_ivec2())
}

#[derive(Clone, Copy, Debug)]
struct Mote {
    pos: Vec2,
    vel: Vec2,
    /// Against rock last tick.
    stuck: bool,
    /// On a floor (rock under it) last tick: no sticking there, it slides.
    floor: bool,
    /// Off its body this long (s): past `SEEP_AFTER`, it seeps back
    /// through the rock to it.
    apart: f32,
    seep: bool,
    /// In rock (seeping) last tick: drawn as an ember vein in it.
    buried: bool,
}

pub struct CaveMurk {
    heart: Vec2,
    /// Its mass's middle (near its heart), and how fast that went.
    mass: Vec2,
    mass_vel: Vec2,
    motes: Vec<Mote>,
    /// Where it's going: the way there (cells, from its heart on), and
    /// what it was going to.
    way: Vec<IVec2>,
    goal: Option<Vec2>,
    /// Each cell round it, the next toward where it's going, and how far
    /// (what's behind its heart flows along this).
    field: Option<Field>,
    /// Its heart's falling this fast (cells/s).
    fall: f32,
    /// Its heart's waited for its mass this long.
    waited: f32,
    /// Just splatted (fading), where.
    splat: f32,
    light: Entity,
    seed: u64,
    age: f32,
    /// Eating at you: since its last gulp (s), and what it's eaten since.
    ate: f32,
    owed: f32,
    /// Its motes cut off from it (not seeping yet), last tick.
    cut: usize,
    hp: f32,
    /// Just hurt (fading: it flares).
    hurt: f32,
    /// Dead this long: spilling apart, fading.
    dying: Option<f32>,
    /// Till its next attack (s). Coiling to lunge (s left); lunging (its
    /// heart's flight); let go over you (s), to slam where it lands.
    next: f32,
    coil: Option<f32>,
    leap: Option<Vec2>,
    letgo: f32,
    slam: bool,
    /// Its globs in flight; you, slimed by them (s left).
    globs: Vec<Glob>,
    slimed: f32,
}

#[derive(Resource, Default)]
pub struct CaveMurks {
    list: Vec<CaveMurk>,
    /// Where scenarios want it to go instead of to you.
    pub goal: Option<Vec2>,
    /// Motes a square (`BIN`), for shots; what's met it since.
    bins: HashMap<IVec2, u16>,
    hits: Vec<crate::murk::MurkHit>,
    /// Where shots struck lately, and when (tick): a shot's own blast isn't
    /// a second blow.
    lately: Vec<(Vec2, u64)>,
    /// Blades that cut it lately, and when (tick).
    cut_by: Vec<(Entity, u64)>,
    /// Numbers to float up off it: where, how much, at its heart.
    numbers: Vec<(Vec2, f32, bool)>,
}

impl CaveMurks {
    /// Thick with motes here, or its heart: a shot stops in it.
    pub fn thick(&self, p: Vec2) -> bool {
        !self.list.is_empty() && (self.bins.get(&(p / BIN).floor().as_ivec2()).is_some_and(|n| *n >= THICK) || self.list.iter().any(|m| m.dying.is_none() && m.heart.distance(p) < CORE_R))
    }

    /// A shot met it (`thick`): what it does is done next tick.
    pub fn struck(&mut self, hit: crate::murk::MurkHit) {
        self.hits.push(hit);
    }

    /// Each one's health (for the scenarios).
    pub fn health(&self) -> Vec<f32> {
        self.list.iter().map(|m| m.hp).collect()
    }

    /// One at `at`, now.
    pub fn summon(&mut self, commands: &mut Commands, at: Vec2, seed: u64) {
        let light = commands.spawn((Name::new("Cave murk heart"), CaveLight, LightSource { color: HEART_LIGHT, flicker: 0.15 }, Transform::from_translation(at.extend(0.0)))).id();
        let r = (MOTES as f32 / std::f32::consts::PI).sqrt();
        let motes = (0..MOTES)
            .map(|i| {
                let i = i as u64;
                let pos = at + Vec2::from_angle(unit(&[seed, i, 1]) * std::f32::consts::TAU) * unit(&[seed, i, 2]).sqrt() * r;
                Mote { pos, vel: Vec2::ZERO, stuck: false, floor: false, apart: 0.0, seep: false, buried: false }
            })
            .collect();
        self.list.push(CaveMurk { heart: at, mass: at, mass_vel: Vec2::ZERO, motes, way: Vec::new(), goal: None, field: None, fall: 0.0, waited: 0.0, splat: 0.0, light, seed, age: 0.0, ate: 0.0, owed: 0.0, cut: 0, hp: HP, hurt: 0.0, dying: None, next: ATTACK_FIRST, coil: None, leap: None, letgo: 0.0, slam: false, globs: Vec::new(), slimed: 0.0 });
    }

    /// Each: its heart, its mass's middle, how many of its motes are
    /// against rock, its way's length (for the scenarios).
    pub fn about(&self) -> Vec<(Vec2, Vec2, usize, usize)> {
        self.list.iter().map(|m| (m.heart, m.mass, m.motes.iter().filter(|o| o.stuck).count(), m.way.len())).collect()
    }

    /// Each one's motes off its body (not seeping), and seeping back.
    pub fn strays(&self) -> Vec<(usize, usize)> {
        self.list.iter().map(|m| (m.cut, m.motes.iter().filter(|o| o.seep).count())).collect()
    }

    /// Each one's motes past `x` (for the scenarios: through the crack).
    /// Each one's cells covered by its motes (how spread out it is).
    pub fn cover(&self) -> Vec<usize> {
        self.list.iter().map(|m| m.motes.iter().map(|o| o.pos.floor().as_ivec2()).collect::<std::collections::HashSet<_>>().len()).collect()
    }

    pub fn past(&self, x: f32) -> Vec<usize> {
        self.list.iter().map(|m| m.motes.iter().filter(|o| o.pos.x > x).count()).collect()
    }
}

#[derive(Component)]
struct CaveLight;

/// The search's results: over the cells from `lo`, `w` across, each one's
/// next toward the goal and its cost there.
struct Field {
    lo: IVec2,
    w: usize,
    h: usize,
    next: Vec<u32>,
    cost: Vec<u32>,
}

impl Field {
    fn idx(&self, p: IVec2) -> Option<usize> {
        let q = p - self.lo;
        (q.x >= 0 && q.y >= 0 && (q.x as usize) < self.w && (q.y as usize) < self.h).then(|| q.y as usize * self.w + q.x as usize)
    }

    /// From `p`: the way on (a step), and how far it is to go.
    fn on(&self, p: Vec2) -> Option<(Vec2, u32)> {
        let i = self.idx(p.floor().as_ivec2())?;
        let n = self.next[i];
        if n == u32::MAX || n as usize == i {
            return None;
        }
        let q = self.lo + IVec2::new((n as usize % self.w) as i32, (n as usize / self.w) as i32);
        Some(((q.as_vec2() + Vec2::splat(0.5) - p).normalize_or_zero(), self.cost[i]))
    }
}

/// Its heart's glow: a dull ember.
const HEART_LIGHT: [f32; 3] = [0.3, 0.12, 0.03];

/// Splatting: dark flecks, a few embers.
static SPLAT: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 14.0,
    life: (0.25, 0.6),
    colors: vec![(20, 10, 6), (40, 18, 10), (255, 150, 60), (200, 80, 30)],
    speed: 120.0,
    spread: 1.3,
    gravity: 500.0,
    drag: 2.0,
    size: 1.0,
    jitter: 0.5,
    glow: false,
});

/// What a cell along its way costs: on a floor, up a wall, over a
/// ceiling; dropping straight down; across open air.
const ROAD: u32 = 2;
const WALL: u32 = 3;
const CEILING: u32 = 7;
const FALL: u32 = 1;
const AIR: u32 = 14;
/// Up through open air: it can't (it falls back), but a cell or two up
/// off a floor to you, it can reach.
const UP_AIR: u32 = 48;

/// Its way to `to`, from `from`: the cells, through a crack a cell wide,
/// keeping to rock (along floors, up walls, over ceilings: it creeps, it
/// doesn't fly). Dropping straight down's cheap (it falls); across open
/// air, dear (a short gap it'll bridge, not the middle of a cavern).
fn find_way(sim: &SimWorld, from: Vec2, to: Vec2, spread: (Vec2, Vec2)) -> (Vec<IVec2>, Option<Field>) {
    let (a, b) = (from.floor().as_ivec2(), to.floor().as_ivec2());
    // (Round it all: it, where it's going, and all of its motes (no
    // further off it than `SPREAD_MOST`).)
    let lo = a.min(b).min(spread.0.floor().as_ivec2().max(a - IVec2::splat(SPREAD_MOST))) - IVec2::splat(MARGIN);
    let hi = a.max(b).max(spread.1.floor().as_ivec2().min(a + IVec2::splat(SPREAD_MOST))) + IVec2::splat(MARGIN);
    let (w, h) = ((hi.x - lo.x + 1) as usize, (hi.y - lo.y + 1) as usize);
    let idx = |p: IVec2| -> Option<usize> {
        let q = p - lo;
        (q.x >= 0 && q.y >= 0 && (q.x as usize) < w && (q.y as usize) < h).then(|| q.y as usize * w + q.x as usize)
    };
    let at = |i: usize| lo + IVec2::new((i % w) as i32, (i / w) as i32);
    let open: Vec<bool> = (0..w * h).map(|i| !solid_cell(sim, at(i))).collect();
    let steps = [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y];
    // (Open, against rock: its road. On a floor's cheapest; up a wall,
    // dearer; over a ceiling, dearer still. Open air: none.)
    let shut = |p: IVec2| idx(p).is_none_or(|j| !open[j]);
    let road: Vec<u32> = (0..w * h)
        .map(|i| {
            let p = at(i);
            if !open[i] {
                0
            } else if shut(p - IVec2::Y) {
                ROAD
            } else if shut(p + IVec2::X) || shut(p - IVec2::X) {
                WALL
            } else if shut(p + IVec2::Y) {
                CEILING
            } else {
                0
            }
        })
        .collect();
    // (If you're in rock, or it is, the nearest open cell.)
    let near_open = |p: IVec2| (0..6).flat_map(|r| (-r..=r).flat_map(move |dy| (-r..=r).map(move |dx| p + IVec2::new(dx, dy)))).find_map(|q| idx(q).filter(|&i| open[i]));
    let (Some(bi), Some(ai)) = (near_open(b), near_open(a)) else { return (Vec::new(), None) };
    // (Out from where it's going, cheapest first (a bucket a cost), so the
    // way's read back from its heart: each cell's next toward it. All of
    // it round: what's behind it needs its way too.)
    let flood = |bi: usize| {
        let mut cost = vec![u32::MAX; w * h];
        let mut next = vec![u32::MAX; w * h];
        let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); 64];
        cost[bi] = 0;
        next[bi] = bi as u32;
        buckets[0].push(bi as u32);
        let mut c = 0u32;
        let mut left = 1usize;
        while left > 0 {
            let slot = (c % 64) as usize;
            let Some(qi) = buckets[slot].pop() else {
                c += 1;
                continue;
            };
            left -= 1;
            let qi = qi as usize;
            if cost[qi] != c {
                continue;
            }
            let q = at(qi);
            for s in steps {
                // (From `p` to `q`: a step back along the way.)
                let p = q - s;
                let Some(pi) = idx(p) else { continue };
                if !open[pi] {
                    continue;
                }
                let step = if road[qi] > 0 { road[qi] } else if s == IVec2::NEG_Y { FALL } else if s == IVec2::Y { UP_AIR } else { AIR };
                let k = c + step;
                if k < cost[pi] {
                    cost[pi] = k;
                    next[pi] = qi as u32;
                    buckets[(k % 64) as usize].push(pi as u32);
                    left += 1;
                }
            }
        }
        (cost, next)
    };
    let (mut cost, mut next) = flood(bi);
    let mut bi = bi;
    // (No way to you from here (you're in another cave, or round further
    // than it looks): as near you as it can get, then; it waits there.)
    if next[ai] == u32::MAX {
        let mut seen = vec![false; w * h];
        let mut todo = vec![ai];
        seen[ai] = true;
        let mut best = (at(ai).distance_squared(b), ai);
        while let Some(qi) = todo.pop() {
            for s in steps {
                let Some(pi) = idx(at(qi) + s).filter(|&j| open[j] && !seen[j]) else { continue };
                seen[pi] = true;
                best = best.min((at(pi).distance_squared(b), pi));
                todo.push(pi);
            }
        }
        if best.1 == ai {
            return (Vec::new(), None);
        }
        (cost, next) = flood(best.1);
        bi = best.1;
    }
    if next[ai] == u32::MAX {
        return (Vec::new(), None);
    }
    let mut way = vec![at(ai)];
    let mut i = ai;
    while i != bi && way.len() < 6000 {
        i = next[i] as usize;
        way.push(at(i));
    }
    (way, Some(Field { lo, w, h, next, cost }))
}

/// Each cave murk's life, a tick: its way, its heart, its motes.
#[allow(clippy::too_many_arguments)]
fn live(
    mut commands: Commands,
    mut sim: ResMut<SimWorld>,
    mut murks: ResMut<CaveMurks>,
    mut player: Query<(&mut Kinematics, &mut Health), With<LocalPlayer>>,
    mut hearts: Query<&mut Transform, With<CaveLight>>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut booms: MessageReader<crate::fx::Explosion>,
    mut trauma: ResMut<crate::fx::Trauma>,
    (blades, mut stop): (Res<crate::combat::LiveBlades>, ResMut<crate::combat::HitStop>),
) {
    if murks.list.is_empty() {
        murks.bins.clear();
        murks.hits.clear();
        booms.clear();
        return;
    }
    let sim = &mut *sim;
    let dt = 1.0 / TICK_HZ as f32;
    let tick = sim.world.tick();
    let you = player.single().ok().map(|(k, _)| k.body.pos);
    let goal = murks.goal.or(you);
    // What struck it: shots (`struck`), blades through it (a cut a swing,
    // where it's nearest its heart), blasts (not a shot's own, just after
    // it struck).
    let mut hits = std::mem::take(&mut murks.hits);
    murks.lately.retain(|(_, at)| tick.saturating_sub(*at) < 4);
    murks.lately.extend(hits.iter().map(|h| (h.at, tick)));
    murks.cut_by.retain(|(_, at)| tick.saturating_sub(*at) < CUT_AGAIN);
    let mut cuts = false;
    for b in &blades.0 {
        if murks.cut_by.iter().any(|(w, _)| *w == b.who) {
            continue;
        }
        let near = |c: &Vec2| murks.list.iter().map(|m| m.heart.distance(*c)).fold(f32::MAX, f32::min);
        let Some(at) = b.cells.iter().copied().filter(|c| murks.thick(*c)).min_by(|a, b| near(a).total_cmp(&near(b))) else { continue };
        hits.push(crate::murk::MurkHit { at, dir: b.dir, damage: b.damage, blast: 0.0, shown: true });
        murks.cut_by.push((b.who, tick));
        cuts = true;
    }
    if cuts {
        stop.hit(crate::combat::STOP);
        trauma.0 = (trauma.0 + 0.12).min(1.0);
    }
    let lately = &murks.lately;
    let blasts: Vec<_> = booms.read().filter(|b| lately.iter().all(|(s, _)| s.distance(b.at) > 6.0)).map(|b| crate::murk::MurkHit { at: b.at, dir: Vec2::ZERO, damage: b.power * 0.4, blast: b.radius, shown: true }).collect();
    hits.extend(blasts);
    let mut numbers = Vec::new();
    for m in &mut murks.list {
        m.age += dt;
        m.splat = (m.splat - dt * 1.5).max(0.0);
        m.hurt = (m.hurt - dt * 2.5).max(0.0);
        // Dead: its drops fall, scatter and fade.
        if let Some(d) = &mut m.dying {
            *d += dt;
            for o in &mut m.motes {
                o.vel.y -= GRAVITY * dt;
                o.vel *= 1.0 - dt;
                let p = o.pos + o.vel * dt;
                if solid(sim, p) {
                    o.vel = Vec2::ZERO;
                } else {
                    o.pos = p;
                }
            }
            continue;
        }
        for h in &hits {
            if let Some(n) = take(m, h, &mut sparks, &mut sounds) {
                if n.2 {
                    trauma.0 = (trauma.0 + 0.25).min(1.0);
                }
                numbers.push(n);
            }
        }
        if m.hp <= 0.0 {
            m.dying = Some(0.0);
            info!("cave murk: dead at ({:.0}, {:.0})", m.heart.x, m.heart.y);
            for (i, o) in m.motes.iter_mut().enumerate() {
                let out = (o.pos - m.heart).normalize_or(Vec2::from_angle(i as f32));
                o.vel += out * (40.0 + 110.0 * unit(&[m.seed, i as u64, 0xDE])) + Vec2::Y * 60.0;
                o.seep = false;
            }
            sparks.emit(&SPLAT, 40, m.heart, Vec2::Y, Vec2::ZERO);
            sounds.write(crate::sound::PlaySound::at("murk_death", m.heart).volume(0.8).pitch(0.6));
            trauma.0 = (trauma.0 + 0.4).min(1.0);
            continue;
        }
        // Its way: to you, when you're near enough.
        let target = goal.filter(|g| g.distance(m.heart) < if m.goal.is_some() { LEASH } else { AGGRO });
        if (tick + m.seed).is_multiple_of(PATH_EVERY) || target.is_some() != m.goal.is_some() {
            let spread = m.motes.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), o| (lo.min(o.pos), hi.max(o.pos)));
            // (From its mass, unless there's rock between it and its heart
            // (it's draped over a ledge): from its heart, then.)
            let from = if clear(sim, m.heart, m.mass) { m.mass } else { m.heart };
            (m.way, m.field) = target.map_or((Vec::new(), None), |g| find_way(sim, from, g, spread));
            m.goal = target;
        }
        // (Moving on along it as the heart goes.)
        if let Some(n) = m.way.iter().take(40).position(|c| c.as_vec2().distance(m.heart) < 1.5) {
            m.way.drain(..n);
        }
        // Its mass's middle: what's near its heart (a trickle off through a
        // crack isn't it).
        let (sum, n) = m.motes.iter().filter(|o| !o.seep && o.pos.distance(m.heart) < MASS_R).fold((Vec2::ZERO, 0.0), |(s, n), o| (s + o.pos, n + 1.0));
        let mass = if n > 0.0 { sum / n } else { m.motes.iter().fold(Vec2::ZERO, |s, o| s + o.pos) / m.motes.len().max(1) as f32 };
        let vel = (mass - m.mass) / dt;
        // (Falling fast, then not: it splats.)
        if m.mass_vel.y < -SPLAT_FROM && vel.y > -SPLAT_FROM * 0.3 && m.age > 0.5 {
            m.splat = 1.0;
            sparks.emit(&SPLAT, 3, mass, Vec2::Y, Vec2::ZERO);
            sounds.write(crate::sound::PlaySound::at("murk_hit", mass).volume(0.5).pitch(0.5));
            debug!("cave murk: splat at {:.0} cells/s", -m.mass_vel.y);
        }
        m.mass_vel = m.mass_vel.lerp(vel, 0.5);
        m.mass = mass;
        // Its heart: ahead of its mass along its way (no further); held to
        // it, so it falls with it.
        let ahead = m.way.get(AHEAD.min(m.way.len().saturating_sub(1))).map(|c| c.as_vec2() + Vec2::splat(0.5));
        // (Climbing: its way goes up from here.)
        // (Or over its lip: its heart up there, its mass still hanging
        // below.)
        let climbing = ahead.is_some_and(|a| a.y > m.heart.y + 3.0) || (ahead.is_some() && m.heart.y > mass.y + 5.0);
        // (Cell by cell along its way, while its mass keeps up; too far
        // ahead of it, it waits; left behind (it fell), back to it.)
        let on = m.way.get(3.min(m.way.len().saturating_sub(1))).map(|c| c.as_vec2() + Vec2::splat(0.5));
        // (Its mass keeps up: so much of it round its heart.)
        let round = m.motes.iter().filter(|o| !o.seep && o.pos.distance_squared(m.heart) < KEEP_R * KEEP_R).count() as f32 / m.motes.iter().filter(|o| !o.seep).count().max(1) as f32;
        // (Off a ledge, nothing round it: it drops, its mass with it.)
        let hc = m.heart.floor().as_ivec2();
        let unheld = ![IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y, IVec2::new(0, -2)].iter().any(|s| solid_cell(sim, hc + *s));
        let landed = solid_cell(sim, hc - IVec2::Y) || solid_cell(sim, hc - IVec2::new(0, 2));
        // Its attacks, after you (not while it's eating you, falling or
        // flying): over you, it lets go and falls on you; near, it coils
        // and lunges; further, it lobs globs of itself.
        m.slimed = (m.slimed - dt).max(0.0);
        m.letgo = (m.letgo - dt).max(0.0);
        if m.goal.is_none() {
            m.next = m.next.max(ATTACK_FIRST);
        }
        m.next -= dt;
        if let Some(y) = you.filter(|_| m.next <= 0.0 && m.goal.is_some() && m.coil.is_none() && m.leap.is_none() && m.fall == 0.0 && m.ate == 0.0) {
            let d = y - m.heart;
            let seen = clear(sim, m.heart, y);
            let roll = unit(&[m.seed, tick, 0xA7]);
            let rest = ATTACK_EVERY.0 + ATTACK_EVERY.1 * unit(&[m.seed, tick, 0xA8]);
            if seen && d.x.abs() < DROP_ACROSS && -d.y > DROP_UP.0 && -d.y < DROP_UP.1 && !landed {
                m.letgo = 1.5;
                m.slam = true;
                m.fall = 1.0;
                m.next = rest;
                sounds.write(crate::sound::PlaySound::at("murk_hit", m.heart).volume(0.5).pitch(0.4));
                debug!("cave murk: lets go over you");
            } else if seen && d.length() > LUNGE_R.0 && d.length() < LUNGE_R.1 && roll < 0.6 {
                m.coil = Some(COIL);
                m.next = rest;
                sounds.write(crate::sound::PlaySound::at("murk_death", m.heart).volume(0.3).pitch(0.5));
                debug!("cave murk: coils");
            } else if d.length() > GLOB_R.0 && d.length() < GLOB_R.1 && clear(sim, m.heart + Vec2::Y * 3.0, m.heart + Vec2::Y * 3.0 + d.normalize_or_zero() * 12.0) && m.motes.len() > GLOBS * GLOB_MOTES * 4 {
                let dir = d.normalize_or_zero();
                for g in 0..GLOBS {
                    // (Torn off its side toward you.)
                    let from = m.heart + dir * 3.0;
                    let mut near: Vec<(usize, f32)> = m.motes.iter().enumerate().filter(|(_, o)| !o.seep).map(|(i, o)| (i, o.pos.distance_squared(from))).collect();
                    near.select_nth_unstable_by(GLOB_MOTES - 1, |a, b| a.1.total_cmp(&b.1));
                    let mut gone: Vec<usize> = near[..GLOB_MOTES].iter().map(|n| n.0).collect();
                    gone.sort_unstable_by(|a, b| b.cmp(a));
                    for i in gone {
                        m.motes.swap_remove(i);
                    }
                    let at = m.heart + Vec2::Y * 3.0 + dir * 4.0;
                    let off = Vec2::new(unit(&[m.seed, tick, g as u64, 1]) - 0.5, unit(&[m.seed, tick, g as u64, 2]) - 0.5) * 14.0;
                    let speed = GLOB_SPEED * (0.85 + 0.3 * unit(&[m.seed, tick, g as u64, 3]));
                    m.globs.push(Glob { pos: at, vel: lob(at, y + off, speed) * (1.0 + 0.06 * g as f32), n: GLOB_MOTES, age: -0.12 * g as f32 });
                }
                m.next = rest;
                sounds.write(crate::sound::PlaySound::at("murk_hit", m.heart).volume(0.6).pitch(1.3));
                debug!("cave murk: lobs globs");
            } else {
                m.next = 0.4;
            }
        }
        // (Coiled: it springs at you, its heart and what's round it.)
        if let Some(c) = &mut m.coil {
            *c -= dt;
            if *c <= 0.0 {
                m.coil = None;
                if let Some(y) = you {
                    let v = lob(m.heart, y + Vec2::Y * 2.0, LUNGE_SPEED);
                    m.leap = Some(v);
                    for (i, o) in m.motes.iter_mut().enumerate() {
                        if !o.seep && o.pos.distance_squared(m.heart) < LUNGE_TAKES * LUNGE_TAKES {
                            o.vel = v * (0.85 + 0.25 * unit(&[m.seed, tick, i as u64, 0xB1]));
                        }
                    }
                    sounds.write(crate::sound::PlaySound::at("murk_hit", m.heart).volume(0.7).pitch(0.8));
                    debug!("cave murk: lunges");
                }
            }
        }
        // (Its way drops here: straight down, cell after cell.)
        let sheer = m.way.len() > 4 && m.way[..5].windows(2).all(|p| p[1] - p[0] == IVec2::NEG_Y);
        let dropping = (unheld && sheer) || (m.fall > 0.0 && !landed);
        m.fall = if dropping { (m.fall + GRAVITY * dt).min(TOP) } else { 0.0 };
        let (want, speed) = match on {
            _ if m.coil.is_some() => (m.heart, 0.0),
            _ if dropping => (m.heart - Vec2::Y * 50.0, m.fall.max(CRAWL)),
            Some(n) if round > KEEP => (n, CRAWL),
            Some(_) if round > KEEP * 0.3 && m.waited < WAIT => (m.heart, 0.0),
            _ => (mass, CRAWL.max(m.mass_vel.length()) * 1.5),
        };
        m.waited = if speed == 0.0 { m.waited + dt } else if round > KEEP { 0.0 } else { m.waited };
        // (Lunging: it flies, falling, till it lands or meets rock.)
        if let Some(v) = &mut m.leap {
            v.y -= GRAVITY * dt;
        }
        let step = m.leap.unwrap_or(((want - m.heart) * HELD).clamp_length_max(speed)) * dt;
        // (Less than a cell at a time, an axis at a time: it lands on what
        // it falls onto, however fast.)
        let n = (step.abs().max_element() / 0.8).ceil().max(1.0) as usize;
        let s = step / n as f32;
        for _ in 0..n {
            if !solid(sim, Vec2::new(m.heart.x + s.x, m.heart.y)) {
                m.heart.x += s.x;
            } else if let Some(v) = &mut m.leap {
                v.x *= -0.2;
            }
            if !solid(sim, Vec2::new(m.heart.x, m.heart.y + s.y)) {
                m.heart.y += s.y;
            } else if s.y < 0.0 {
                m.fall = 0.0;
                if m.leap.take().is_some() {
                    m.splat = 1.0;
                    sparks.emit(&SPLAT, 3, m.heart, Vec2::Y, Vec2::ZERO);
                }
                break;
            } else if let Some(v) = &mut m.leap {
                v.y = 0.0;
            }
        }
        // Its motes: pressing apart, dragging each other, drawn to its
        // heart, weighed down (less against rock: it sticks).
        let mut grid: HashMap<IVec2, Vec<u16>> = HashMap::default();
        for (i, o) in m.motes.iter().enumerate() {
            grid.entry((o.pos / PRESS_R).floor().as_ivec2()).or_default().push(i as u16);
        }
        let heart = m.heart;
        let (letgo, coiling) = (m.letgo > 0.0, m.coil.is_some());
        let age = m.age;
        let field = m.field.as_ref();
        let here = field.and_then(|f| f.on(heart)).map_or(0, |(_, c)| c);
        // (You, near enough: it reaches for you.)
        let grab = you.filter(|y| y.distance_squared(heart) < REACH * REACH);
        // (Its body: the most of it that hangs together, block to block (a
        // gap of a few cells is still it: spray, a stream). What isn't is
        // cut off: it falls, and after a while seeps back.)
        let block = |p: Vec2| (p / BLOCK).floor().as_ivec2();
        let mut cells: HashMap<IVec2, u32> = HashMap::default();
        for o in m.motes.iter().filter(|o| !o.seep) {
            *cells.entry(block(o.pos)).or_default() += 1;
        }
        let mut seen: HashSet<IVec2> = HashSet::default();
        let mut body: HashSet<IVec2> = HashSet::default();
        let mut most = 0;
        for &c0 in cells.keys() {
            if seen.contains(&c0) {
                continue;
            }
            let (mut part, mut n, mut todo) = (HashSet::default(), 0, vec![c0]);
            while let Some(c) = todo.pop() {
                if !seen.insert(c) {
                    continue;
                }
                n += cells[&c];
                part.insert(c);
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let q = c + IVec2::new(dx, dy);
                        if cells.contains_key(&q) && !seen.contains(&q) {
                            todo.push(q);
                        }
                    }
                }
            }
            if n > most {
                (most, body) = (n, part);
            }
        }
        let whole = body.is_empty();
        let joined = |p: Vec2| whole || body.contains(&block(p));
        // (Touching it: in a block of it, or next to one.)
        let touching = |p: Vec2| whole || (-1..=1).any(|dy| (-1..=1).any(|dx| body.contains(&(block(p) + IVec2::new(dx, dy)))));
        m.cut = m.motes.iter().filter(|o| !o.seep && !joined(o.pos)).count();
        let mut acc = vec![Vec2::ZERO; m.motes.len()];
        for (i, o) in m.motes.iter().enumerate() {
            let c = (o.pos / PRESS_R).floor().as_ivec2();
            let mut a = Vec2::ZERO;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let Some(near) = grid.get(&(c + IVec2::new(dx, dy))) else { continue };
                    for &j in near {
                        let j = j as usize;
                        if j == i {
                            continue;
                        }
                        let p = m.motes[j];
                        let d = o.pos - p.pos;
                        let l = d.length();
                        if l >= PRESS_R {
                            continue;
                        }
                        let k = 1.0 - l / PRESS_R;
                        let away = if l > 1e-4 { d / l } else { Vec2::from_angle(unit(&[m.seed, i as u64, j as u64]) * std::f32::consts::TAU) };
                        a += away * PRESS * k + (p.vel - o.vel) * THICKNESS * k;
                    }
                }
            }
            let to = heart - o.pos;
            let l = to.length();
            // (Seeping back: straight to its heart through rock and air
            // alike, slow, wavering: embers drifting home.)
            if o.seep {
                let waver = Vec2::new(to.y, -to.x).normalize_or_zero() * (age * 3.0 + i as f32 * 0.37).sin() * 0.6;
                acc[i] = ((to.normalize_or_zero() + waver) * SEEP - o.vel) * 8.0;
                continue;
            }
            // (Reaching for you: climbing you.)
            if let Some(y) = grab.filter(|y| o.pos.distance_squared(*y) < GRAB_R * GRAB_R) {
                acc[i] = a + ((y - o.pos).normalize_or_zero() * GRAB - o.vel * 4.0);
                continue;
            }
            // (Behind its heart along its way, in its body or creeping over
            // rock: flowing along it, round corners, up walls, through
            // cracks; with it: drawn to it. Cut off, in the open: it falls.)
            let behind = field.filter(|_| (o.stuck || joined(o.pos)) && o.pos.distance_squared(heart) > FLOW_FROM * FLOW_FROM).and_then(|f| f.on(o.pos)).filter(|(_, c)| *c > here + FLOW_BEHIND);
            if let Some((dir, _)) = behind {
                a += (dir * FLOW - o.vel) * FLOW_K;
            } else {
                let loose = if joined(o.pos) { 1.0 } else { LOOSE };
                a += to.normalize_or_zero() * PULL * l.min(PULL_FAR) * loose * if coiling { COIL_PULL } else if climbing { CLIMB_PULL } else { 1.0 };
            }
            let weight = match (o.stuck, climbing) {
                _ if letgo => 1.0,
                (true, true) => 0.0,
                (true, false) => CLING,
                (false, true) => CLIMB_WEIGHT,
                (false, false) => 1.0,
            };
            a.y -= GRAVITY * weight;
            if o.stuck && !o.floor && !letgo {
                a -= o.vel * STICKY;
            }
            acc[i] = a;
        }
        // (Moved a cell at most a step, an axis at a time: stopped by
        // rock, sliding along it.)
        for (o, a) in m.motes.iter_mut().zip(acc) {
            o.vel = (o.vel + a * dt).clamp_length_max(TOP);
            let d = o.vel * dt;
            // (Off its body too long: it seeps back; back in it, it's its
            // body again, once it's out of the rock.)
            let far = !joined(o.pos) && grab.is_none_or(|y| o.pos.distance_squared(y) > GRAB_R * GRAB_R);
            o.apart = if far { o.apart + dt } else { 0.0 };
            if o.apart > SEEP_AFTER {
                o.seep = true;
            }
            if o.seep {
                o.pos += d;
                o.buried = solid(sim, o.pos);
                if !o.buried && (touching(o.pos) || o.pos.distance_squared(heart) < KEEP_R * KEEP_R) {
                    o.seep = false;
                    o.apart = 0.0;
                    o.vel *= 0.3;
                }
                o.stuck = false;
                o.floor = false;
                continue;
            }
            o.buried = false;
            let n = (d.abs().max_element() / 0.8).ceil().max(1.0) as usize;
            let s = d / n as f32;
            for _ in 0..n {
                let x = Vec2::new(o.pos.x + s.x, o.pos.y);
                if solid(sim, x) {
                    o.vel.x *= -0.05;
                    o.vel.y *= 0.9;
                } else {
                    o.pos.x = x.x;
                }
                let y = Vec2::new(o.pos.x, o.pos.y + s.y);
                if solid(sim, y) {
                    o.vel.y *= -0.05;
                    o.vel.x *= 0.9;
                } else {
                    o.pos.y = y.y;
                }
            }
            // (In rock, somehow (it closed round it): out to the nearest
            // open cell.)
            if solid(sim, o.pos) {
                let c = o.pos.floor().as_ivec2();
                match [IVec2::Y, IVec2::NEG_X, IVec2::X, IVec2::NEG_Y, IVec2::new(1, 1), IVec2::new(-1, 1)].iter().map(|s| c + *s).find(|q| !solid_cell(sim, *q)) {
                    Some(q) => o.pos = q.as_vec2() + Vec2::splat(0.5),
                    // (Deep in it: back at its heart.)
                    None => o.pos = heart + Vec2::new(unit(&[m.seed, tick, o.pos.x.to_bits() as u64]) - 0.5, 0.0),
                }
                o.vel = Vec2::ZERO;
            }
            let c = o.pos.floor().as_ivec2();
            o.floor = solid_cell(sim, c - IVec2::Y);
            o.stuck = o.floor || [IVec2::X, IVec2::NEG_X, IVec2::Y].iter().any(|s| solid_cell(sim, c + *s));
        }
        // Over you: it eats at you, and holds you in it.
        if let Ok((mut k, mut h)) = player.single_mut() {
            // (On you, or under your feet, a cell or two round.)
            let (lo, hi) = (k.body.pos - k.body.half - Vec2::splat(2.0), k.body.pos + k.body.half + Vec2::splat(2.0));
            let on = m.motes.iter().filter(|o| !o.seep && o.pos.cmpge(lo).all() && o.pos.cmple(hi).all()).count();
            if on >= ENGULF_FROM {
                let much = (on as f32 / ENGULF as f32).min(1.0);
                let k = &mut *k;
                k.body.vel *= 1.0 - (ENGULF_DRAG * much * dt).min(1.0);
                // (A gulp at a time, not a trickle.)
                m.owed += ENGULF_HIT * much * dt;
                m.ate += dt;
                if m.ate > GULP {
                    m.ate = 0.0;
                    h.harm_by(std::mem::take(&mut m.owed), Harm::Void, || crate::death::Cause::new("The cave murk", "swallowed by the cave murk"));
                    sounds.write(crate::sound::PlaySound::at("murk_hit", k.body.pos).volume(0.45).pitch(0.6));
                }
            } else {
                m.ate = 0.0;
                m.owed = 0.0;
            }
            let k = &mut *k;
            let (you, half) = (k.body.pos, k.body.half);
            let inside = |p: Vec2, r: f32| ((p - you).abs() - half).max_element() < r;
            let cause = || crate::death::Cause::new("The cave murk", "crushed by the cave murk");
            // (Lunging into you: a blow, flinging you; it stops there, on
            // you.)
            if m.leap.is_some() && inside(m.heart, 3.0) {
                let v = m.leap.take().unwrap_or_default();
                h.harm_by(LUNGE_HIT, Harm::Void, cause);
                k.body.vel += (v.normalize_or_zero() * LUNGE_KNOCK).with_y(LUNGE_KNOCK * 0.5);
                m.splat = 1.0;
                sparks.emit(&SPLAT, 3, m.heart, Vec2::Y, Vec2::ZERO);
                sounds.write(crate::sound::PlaySound::at("murk_death", m.heart).volume(0.7).pitch(0.7));
            }
            // (Let go over you, landed: a slam, near you.)
            if m.slam && m.fall == 0.0 && m.letgo < 1.45 {
                m.slam = false;
                if m.heart.distance(you) < DROP_NEAR + half.y {
                    h.harm_by(DROP_HIT, Harm::Void, cause);
                    k.body.vel.x += (you.x - m.heart.x).signum() * 120.0;
                    sounds.write(crate::sound::PlaySound::at("murk_death", m.heart).volume(0.7).pitch(0.5));
                }
            }
            // (Its globs: falling, stuck to what they meet (you: slimed, and
            // hurt), back to motes there (cut off: they seep home).)
            let mut landed: Vec<(Vec2, Vec2, usize)> = Vec::new();
            m.globs.retain_mut(|g| {
                g.age += dt;
                if g.age < 0.0 {
                    g.pos = m.heart + Vec2::Y * 3.0;
                    return true;
                }
                g.vel.y -= GRAVITY * dt;
                let d = g.vel * dt;
                let n = (d.abs().max_element() / 0.8).ceil().max(1.0) as usize;
                for _ in 0..n {
                    let p = g.pos + d / n as f32;
                    if inside(p, 1.5) {
                        h.harm_by(GLOB_HIT, Harm::Void, cause);
                        m.slimed = SLIMED;
                        sounds.write(crate::sound::PlaySound::at("murk_hit", p).volume(0.5).pitch(1.1));
                        landed.push((p, Vec2::ZERO, g.n));
                        return false;
                    }
                    if solid(sim, p) || g.age > 3.0 {
                        landed.push((g.pos, -g.vel * 0.05, g.n));
                        return false;
                    }
                    g.pos = p;
                }
                true
            });
            for (at, vel, n) in landed {
                sparks.emit(&SPLAT, 2, at, Vec2::Y, Vec2::ZERO);
                for i in 0..n {
                    let j = Vec2::new(unit(&[m.seed, tick, i as u64, 0xC1]) - 0.5, unit(&[m.seed, tick, i as u64, 0xC2]) - 0.5) * 2.0;
                    let p = if solid(sim, at + j) { at } else { at + j };
                    m.motes.push(Mote { pos: p, vel, stuck: false, floor: false, apart: 0.0, seep: false, buried: false });
                }
            }
            if m.slimed > 0.0 {
                k.body.vel *= 1.0 - (SLIME * dt).min(1.0);
            }
        }
        if let Ok(mut tf) = hearts.get_mut(m.light) {
            tf.translation = m.heart.extend(tf.translation.z);
        }
    }
    // (Dead and faded: gone.)
    murks.list.retain(|m| {
        let gone = m.dying.is_some_and(|d| d > DIE);
        if gone {
            commands.entity(m.light).despawn();
        }
        !gone
    });
    murks.numbers.extend(numbers);
    let CaveMurks { list, bins, .. } = &mut *murks;
    bins.clear();
    for o in list.iter().filter(|m| m.dying.is_none()).flat_map(|m| m.motes.iter().filter(|o| !o.seep)) {
        *bins.entry((o.pos / BIN).floor().as_ivec2()).or_default() += 1;
    }
}

/// A blow in it: at its heart, twice as hard. It's torn: the drops nearest
/// the blow go (down to what its health leaves it), those round it thrown
/// back; a spray of it, a wet tear of a sound. What it did, to float up:
/// where, how much, at its heart.
fn take(m: &mut CaveMurk, h: &crate::murk::MurkHit, sparks: &mut crate::vfx::Sparks, sounds: &mut MessageWriter<crate::sound::PlaySound>) -> Option<(Vec2, f32, bool)> {
    let heart = h.at.distance(m.heart) < CORE_R + 1.5 + h.blast * 0.5;
    let r = 4.0 + h.blast * 2.0;
    if !heart && !m.motes.iter().any(|o| !o.seep && o.pos.distance_squared(h.at) < r * r) {
        return None;
    }
    let damage = (h.damage + h.blast * 2.0) * if heart { HEART_HIT } else { 1.0 };
    m.hp -= damage;
    m.hurt = if heart { 1.0 } else { m.hurt.max(0.5) };
    let keep = (MOTES as f32 * (LEAST + (1.0 - LEAST) * (m.hp / HP).max(0.0))) as usize;
    let tear = m.motes.len().saturating_sub(keep);
    if tear > 0 {
        let mut near: Vec<(usize, f32)> = m.motes.iter().enumerate().map(|(i, o)| (i, o.pos.distance_squared(h.at))).collect();
        near.select_nth_unstable_by(tear - 1, |a, b| a.1.total_cmp(&b.1));
        let mut gone = vec![false; m.motes.len()];
        for &(i, _) in &near[..tear] {
            gone[i] = true;
        }
        let mut i = 0;
        m.motes.retain(|_| {
            i += 1;
            !gone[i - 1]
        });
    }
    for o in &mut m.motes {
        let d = o.pos.distance(h.at);
        if d < r * 1.5 {
            let away = if h.blast > 0.0 { (o.pos - h.at).normalize_or(Vec2::Y) } else { (h.dir + (o.pos - h.at).normalize_or_zero() * 0.5).normalize_or(Vec2::Y) };
            o.vel += away * 140.0 * (1.0 - d / (r * 1.5));
        }
    }
    sparks.emit(&SPLAT, (6 + tear).min(30), h.at, -h.dir, Vec2::ZERO);
    if h.blast > 0.0 {
        sounds.write(crate::sound::PlaySound::at(if heart { "murk_death" } else { "murk_hit" }, h.at).volume(0.4).pitch(if heart { 0.9 } else { 0.7 }));
    } else if h.shown {
        sounds.write(h.strike(heart));
    }
    h.shown.then_some((h.at, damage, heart))
}

/// What blows did to it, floating up (with damage numbers on): ember for
/// its body (a stream of shots adds up on one), big gold with a "!" for
/// its heart.
fn numbers(mut commands: Commands, display: Res<crate::display::Display>, mut murks: ResMut<CaveMurks>, mut q: Query<(&mut crate::creatures::body::hurt::DamageNumber, &mut Text2d)>, mut last: Local<Option<Entity>>, mut n: Local<u32>) {
    for (at, amount, heart) in std::mem::take(&mut murks.numbers) {
        if !display.damage_numbers || amount <= 0.0 {
            continue;
        }
        *n = n.wrapping_add(1);
        let at = at + Vec2::new((*n % 5) as f32 * 3.0 - 6.0, 7.0);
        let color = if heart { Color::srgb(1.0, 0.82, 0.2) } else { Color::srgb(1.0, 0.6, 0.3) };
        crate::creatures::body::hurt::float_number(&mut commands, &mut q, &mut last, at, amount, color, heart);
    }
}

#[derive(Resource)]
struct CaveCanvas(crate::canvas::Canvas);

impl Default for CaveCanvas {
    fn default() -> Self {
        CaveCanvas(crate::canvas::Canvas::new("Cave murk", Z_MURK))
    }
}

/// As the space murk's: over the light's glow, under glowfish.
const Z_MURK: f32 = 15.55;
/// Its edge's glow: how far out (cells), how much rim near makes it full,
/// how strong.
const GLOW_R: f32 = 4.0;
const GLOW_FULL: f32 = 18.0;
const GLOW: f32 = 0.3;
/// Its body, drawn whole: this many motes in the 5×5 round a cell (less
/// is spray, drawn drop by drop).
const BODY: u16 = 7;

fn show(
    mut commands: Commands,
    time: Res<Time>,
    murks: Res<CaveMurks>,
    mut canvas: ResMut<CaveCanvas>,
    mut images: ResMut<Assets<Image>>,
    camera: Query<(&GlobalTransform, &crate::world::ChunkLoader), With<crate::camera::MainCamera>>,
    mut sprites: crate::canvas::CanvasSprites,
) {
    let Ok((cam, loader)) = camera.single() else { return };
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, !murks.list.is_empty()) else { return };
    let t = time.elapsed_secs();
    for m in &murks.list {
        // (Dead: fading.)
        let fade = m.dying.map_or(1.0, |d| (1.0 - d / DIE).max(0.0));
        let rgba = |c: [f32; 3], a: f32| [c[0].min(255.0) as u8, c[1].min(255.0) as u8, c[2].min(255.0) as u8, (a.clamp(0.0, 1.0) * fade * 255.0) as u8];
        let (lo, hi) = m.motes.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), o| (lo.min(o.pos), hi.max(o.pos)));
        if lo.x > hi.x {
            continue;
        }
        let lo = lo.floor().as_ivec2() - IVec2::splat(2 + GLOW_R as i32);
        let hi = hi.floor().as_ivec2() + IVec2::splat(2 + GLOW_R as i32);
        let (w, h) = ((hi.x - lo.x + 1) as usize, (hi.y - lo.y + 1) as usize);
        if w * h > 1_500_000 {
            continue;
        }
        // How thick, cell by cell: motes in each, then in the 5×5 round it
        // (smooth: its body's whole, what's thinner is spray).
        let mut here = vec![0u8; w * h];
        for o in m.motes.iter().filter(|o| !o.seep) {
            let c = o.pos.floor().as_ivec2() - lo;
            if c.x >= 0 && c.y >= 0 && (c.x as usize) < w && (c.y as usize) < h {
                let i = c.y as usize * w + c.x as usize;
                here[i] = here[i].saturating_add(1);
            }
        }
        let mut rows = vec![0u16; w * h];
        for y in 0..h {
            for x in 0..w {
                rows[y * w + x] = (x.saturating_sub(2)..(x + 3).min(w)).map(|i| here[y * w + i] as u16).sum();
            }
        }
        let mut thick = vec![0u16; w * h];
        for y in 0..h {
            for x in 0..w {
                thick[y * w + x] = (y.saturating_sub(2)..(y + 3).min(h)).map(|j| rows[j * w + x]).sum();
            }
        }
        let at = |x: i32, y: i32| if x < 0 || y < 0 || x as usize >= w || y as usize >= h { 0 } else { thick[y as usize * w + x as usize] };
        let rim: Vec<u8> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as i32, (i / w) as i32);
                u8::from(thick[i] >= BODY && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| at(x + dx, y + dy) < BODY))
            })
            .collect();
        // (Its glow: how much rim is near, out past it, a smoulder.)
        let gr = GLOW_R as usize;
        let mut rows = vec![0u16; w * h];
        for y in 0..h {
            for x in 0..w {
                rows[y * w + x] = (x.saturating_sub(gr)..(x + gr + 1).min(w)).map(|i| rim[y * w + i] as u16).sum();
            }
        }
        let glow: Vec<u16> = (0..w * h).map(|i| ((i / w).saturating_sub(gr)..(i / w + gr + 1).min(h)).map(|j| rows[j * w + i % w]).sum()).collect();
        let breathe = 0.8 + 0.2 * (t * 1.7 + m.seed as f32).sin();
        let flare = m.splat.max(m.hurt).max(m.coil.map_or(0.0, |c| 1.0 - c / COIL));
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let (d, n) = (thick[i], here[i]);
                let (cx, cy) = (lo.x + x as i32, lo.y + y as i32);
                if d < BODY {
                    if n > 0 {
                        // (Spray, a drop: dark, lit on its top.)
                        let lit = at(x as i32, y as i32 + 1) == 0 || here.get(i + w).is_some_and(|u| *u == 0);
                        px.put(cx, cy, if lit { rgba([200.0, 84.0, 22.0], 0.95) } else { rgba([22.0, 9.0, 5.0], 0.95) });
                        continue;
                    }
                    let g = glow[i];
                    if g > 0 {
                        let k = (g as f32 / GLOW_FULL).min(1.0);
                        px.put(cx, cy, rgba([230.0, 96.0, 24.0], (GLOW * k * k * breathe + 0.25 * flare * k).min(0.7)));
                    }
                    continue;
                }
                // (Inside: black, a slow wet sheen running over it, warmer
                // where it's moving; its edge an ember, hotter on top.)
                let sheen = 0.5 + 0.5 * (cx as f32 * 0.31 - cy as f32 * 0.52 + t * 2.2).sin();
                let (c, a) = if rim[i] == 1 {
                    let top = at(x as i32, y as i32 + 1) < BODY;
                    let hot = if top { 1.0 } else { 0.7 };
                    ([(170.0 + 70.0 * sheen) * hot + 60.0 * flare, (60.0 + 40.0 * sheen) * hot + 40.0 * flare, 14.0 + 10.0 * sheen], 1.0)
                } else if n > 0 {
                    ([14.0 + 14.0 * sheen, 6.0 + 5.0 * sheen, 4.0], 1.0)
                } else {
                    ([5.0, 2.0, 2.0], 1.0)
                };
                px.put(cx, cy, rgba(c, a));
            }
        }
        // Drips: what's falling off it, a short ember streak. Seeping back
        // to it: faint embers drifting through rock and air.
        for o in &m.motes {
            if o.seep {
                let b = o.pos - o.vel.normalize_or_zero();
                let k = 0.5 + 0.5 * (t * 5.0 + o.pos.x * 0.7 + o.pos.y * 0.4).sin();
                px.put(o.pos.x.floor() as i32, o.pos.y.floor() as i32, rgba([150.0 + 60.0 * k, 55.0 + 20.0 * k, 14.0], 0.55 + 0.25 * k));
                px.put(b.x.floor() as i32, b.y.floor() as i32, rgba([90.0, 32.0, 10.0], 0.35));
                continue;
            }
            if o.vel.y < -120.0 {
                let b = o.pos - o.vel * 0.02;
                px.put(b.x.floor() as i32, b.y.floor() as i32, rgba([120.0, 46.0, 14.0], 0.6));
            }
        }
        // Its globs: dark balls, an ember skin lit on top, a smear behind.
        for g in m.globs.iter().filter(|g| g.age >= 0.0) {
            let c = g.pos.floor().as_ivec2();
            let back = g.pos - g.vel.normalize_or_zero() * 3.0;
            px.put(back.x.floor() as i32, back.y.floor() as i32, rgba([110.0, 40.0, 12.0], 0.55));
            for dy in -3..=3 {
                for dx in -3..=3 {
                    let l = Vec2::new(dx as f32, dy as f32).length();
                    if l <= 3.3 {
                        let rim = l > 2.2;
                        let col = if rim && dy >= 0 { [220.0, 92.0, 22.0] } else if rim { [120.0, 42.0, 12.0] } else { [18.0, 8.0, 4.0] };
                        px.put(c.x + dx, c.y + dy, rgba(col, 1.0));
                    }
                }
            }
        }
        // Its heart, a slow ember beating in it (hurt, or coiling: flaring
        // white-hot).
        if m.dying.is_some() {
            continue;
        }
        let beat = (t * std::f32::consts::TAU * 0.8).sin().max(0.0).powi(3).max(m.hurt).max(flare);
        let c = m.heart.floor().as_ivec2();
        let r = CORE_R * (0.75 + 0.15 * beat);
        let ri = r.ceil() as i32;
        for dy in -ri..=ri {
            for dx in -ri..=ri {
                let l = Vec2::new(dx as f32, dy as f32).length();
                if l <= r {
                    let k = 1.0 - 0.55 * l / r;
                    px.put(c.x + dx, c.y + dy, rgba([(150.0 + 90.0 * beat) * k, (40.0 + 60.0 * beat) * k, 12.0 * k], 1.0));
                }
            }
        }
    }
}

/// A seed for one put down at `at` (the dev menu).
pub fn seed_at(at: Vec2) -> u64 {
    hash(&[at.x.to_bits() as u64, at.y.to_bits() as u64, 0xCA7E])
}
