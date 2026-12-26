//! Critters: small harmless life (rabbits, birds, frogs). A brain that
//! rests, wanders and flees (from players, blasts, being hurt), hopping or
//! flying as its kind does; and ambient spawning round the player from
//! `assets/data/life.ron`, so the world is lived in without placing
//! anything by hand.

use bevy::prelude::*;
use platypus_sim::rng::Rng;
use platypus_sim::{CellPos, Kind};
use serde::Deserialize;

use platypus_art::clay::wild::{Pace, Wild};

use crate::creatures::body::alive::{Alive, Doing};
use crate::creatures::brain::RegisterBrain;
use crate::creatures::def::spawn_creature;
use crate::creatures::{Controls, Creature, Health, Kinematics, Team};
use crate::data::{Watched, data_path, load_ron};
use crate::world::SimWorld;

pub struct CrittersPlugin;

impl Plugin for CrittersPlugin {
    fn build(&self, app: &mut App) {
        app.register_brain::<Critter>("critter")
            .insert_resource(Life::load())
            .add_systems(FixedUpdate, (scare, critters).chain().in_set(super::BrainSet))
            .add_systems(Update, (reload_life, ambient));
    }
}

/// How a critter behaves (its creature file's `brain.params`).
#[derive(Component, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Critter {
    /// Flees a player nearer than this (cells).
    pub flee_range: f32,
    /// Keeps fleeing this long after the last scare (seconds).
    pub calm_after: f32,
    /// Moves only by hopping (rabbits, frogs).
    pub hops: bool,
    /// Flies away when scared, glides back down when calm (birds).
    pub flies: bool,
    /// Seconds between decisions when calm (randomised ±50 %).
    pub wander_every: f32,
    /// Share of calm decisions that are to stay put.
    pub rest: f32,
    /// Share of run (or fly, or swim) speed when wandering.
    pub wander_speed: f32,
    /// Stays in the air, between these heights above the ground (cells):
    /// fireflies drifting, bats flitting (with a short `wander_every`).
    #[serde(deserialize_with = "crate::data::some")]
    pub hovers: Option<(f32, f32)>,
    /// What it does at rest, by its art's clips, each so likely against the
    /// others (`clay::wild`: a graze, a wash, a look round); none: sits.
    /// (`mouse`: a fox's: it creeps up on something in the grass, and
    /// pounces.)
    pub does: Vec<(String, f32)>,
    /// Nearer than this (cells) it stops and watches a player, and after a
    /// while moves off; nearer than `flee_range`, it's gone. One that
    /// creeps up on it is let nearer than one that runs.
    pub wary: f32,
    /// Keeps with those it came with (its `Pack`): the first of them goes
    /// where it likes, the rest within this of it (cells). When one takes
    /// fright, so do they all.
    pub herd: f32,
    /// Keeps by the nearest of this kind in its herd, not its first (a
    /// fawn, a doe).
    #[serde(deserialize_with = "crate::data::some")]
    pub mother: Option<String>,
    /// Flees these kinds, near (a hare, foxes); runs at this one, now and
    /// then, for a while (it never gets it).
    pub fears: Vec<String>,
    #[serde(deserialize_with = "crate::data::some")]
    pub chases: Option<String>,
    /// Now and then it races about for no reason (the young).
    pub plays: bool,
    /// Lives in water: swims about in it and turns back at its edges;
    /// stranded, it flops.
    pub swims: bool,
}

impl Default for Critter {
    fn default() -> Self {
        Critter { flee_range: 60.0, calm_after: 3.0, hops: false, flies: false, wander_every: 2.0, rest: 0.6, wander_speed: 0.5, hovers: None, does: Vec::new(), wary: 0.0, herd: 0.0, mother: None, fears: Vec::new(), chases: None, plays: false, swims: false }
    }
}

/// A critter's mind: fleeing till when, from where; which way it's going.
#[derive(Component, Default)]
pub struct CritterMind {
    until: f32,
    from: Vec2,
    dir: Vec2,
    next: f32,
    last_hp: Option<f32>,
    /// Ticks left of a leap at a wall (the jump held: its whole height,
    /// not a hop), and ticks till it may try one again.
    leap: u8,
    leapt: u8,
    /// Where it last got somewhere from, and how often it's turned round
    /// at a wall since without getting `ROAM` away: walled in (`trapped`).
    home: Vec2,
    turns: u8,
    /// How long it's watched someone (seconds); what it chases, till when,
    /// and when it next may; since when it's been creeping up on a mouse;
    /// racing about.
    watched: f32,
    chase: f32,
    rested: f32,
    mouse: Option<f32>,
    race: bool,
    /// What it did last, at rest.
    last: Option<String>,
    /// In over its head: which way it swims for land (0: not yet looked).
    shore: f32,
    /// Making for land till then (a while past its last wet step).
    ashore: f32,
    /// How often it's come up against a wall just here (across).
    stuck: (f32, u8),
}

impl CritterMind {
    /// It's in a place it can't get out of: turned back at walls
    /// `TRAPPED_TURNS` times (a leap at each first) and never `ROAM` cells
    /// from where it started. Out of sight, it's taken away (`ambient`):
    /// what falls in a pit doesn't stay there for good, the next one on
    /// top of it.
    pub fn trapped(&self) -> bool {
        self.turns >= TRAPPED_TURNS
    }
}

/// A critter that's gone this far (cells, across) has got somewhere.
const ROAM: f32 = 45.0;
/// Turned round at walls this often without getting anywhere: trapped.
const TRAPPED_TURNS: u8 = 8;
/// A spot to come to on the ground is no pit: within this many columns
/// either side, a way out no step of which is higher than `PIT_CLIMB`
/// (a rabbit jumps 11).
const PIT_SPAN: i32 = 36;
const PIT_CLIMB: i32 = 10;

/// Whether the ground at (x, y) (its top cell) is walled in on both sides:
/// walking either way from it, down any drop, a step higher than
/// `PIT_CLIMB` comes within `PIT_SPAN` columns.
pub(crate) fn pit(world: &platypus_sim::World, x: i32, y: i32) -> bool {
    let mats = world.materials();
    let solid = |x: i32, y: i32| {
        world.get(CellPos::new(x, y)).is_some_and(|c| {
            let ph = mats.phys(c.material);
            !c.is_air() && matches!(ph.kind, Kind::Static | Kind::Powder) && !ph.object
        })
    };
    [-1, 1].into_iter().all(|dir| {
        let mut h = y;
        (1..=PIT_SPAN).any(|n| {
            let col = x + dir * n;
            if solid(col, h + 1) {
                match (1..=PIT_CLIMB).find(|&k| !solid(col, h + k + 1)) {
                    Some(k) => h += k,
                    None => return true,
                }
            } else {
                let mut drop = 0;
                while !solid(col, h) && drop < 60 {
                    h -= 1;
                    drop += 1;
                }
            }
            false
        })
    })
}

/// A leap at a wall: the jump held this long (ticks), and no other tried
/// for this long after (it turns round in between).
const LEAP_TICKS: u8 = 40;
const LEAP_AGAIN: u8 = 150;

/// Blasts and hurts scare critters (a blast: within 4 × its radius).
fn scare(mut blasts: MessageReader<crate::fx::Explosion>, time: Res<Time>, mut q: Query<(&Critter, &Kinematics, &Health, &mut CritterMind)>) {
    let now = time.elapsed_secs();
    let blasts: Vec<_> = blasts.read().copied().collect();
    for (c, k, h, mut m) in &mut q {
        for b in &blasts {
            if k.body.pos.distance(b.at) < b.radius * 4.0 {
                m.until = now + c.calm_after;
                m.from = b.at;
            }
        }
        if m.last_hp.is_some_and(|last| h.hp < last - 0.5) {
            m.until = now + c.calm_after;
            m.from = k.body.pos - Vec2::new(k.loco.facing, 0.0) * 15.0;
        }
        m.last_hp = Some(h.hp);
    }
}

/// How far above the ground (or water) a point is, up to `most` cells.
pub(crate) fn height(world: &platypus_sim::World, at: Vec2, most: i32) -> f32 {
    let (x, y) = (at.x.floor() as i32, at.y.floor() as i32);
    (0..most)
        .find(|d| world.get(CellPos::new(x, y - d)).is_none_or(|c| matches!(world.materials().phys(c.material).kind, Kind::Static | Kind::Powder | Kind::Liquid)))
        .unwrap_or(most) as f32
}

fn liquid(world: &platypus_sim::World, at: Vec2) -> bool {
    world.get(CellPos::from_world(at.x, at.y)).is_some_and(|c| world.materials().phys(c.material).kind == Kind::Liquid)
}

/// The nearest land from under water: which way (0: none near), by where
/// the water ends at its surface, but not at a cliff.
fn land(world: &platypus_sim::World, from: Vec2) -> f32 {
    let Some(top) = (0..300).map(|d| from.y + d as f32).find(|&y| !liquid(world, Vec2::new(from.x, y))) else { return 0.0 };
    let ends = |x: f32| !liquid(world, Vec2::new(x, top - 2.0)) && !world.is_solid(CellPos::from_world(x, top + 14.0));
    (1..150).flat_map(|n| [n as f32 * 4.0, n as f32 * -4.0]).find(|d| ends(from.x + d)).map_or(0.0, f32::signum)
}

/// Seen from this share of its `flee_range` (and `wary`) by one that
/// creeps; by one that runs.
const CREPT: f32 = 0.45;
const RUN_AT: f32 = 1.35;
/// Its herd's fright reaches this far (cells).
const FRIGHT: f32 = 320.0;
/// What it's afraid of, this near.
const FEARED: f32 = 75.0;
/// Watched this long (seconds), it moves off.
const WATCHES: f32 = 5.0;
/// A chase: from this near, this long, then not again for this long.
const CHASE: (f32, f32, f32) = (150.0, 3.2, 30.0);
/// Won't walk (calm) off a drop deeper than this, or into water deeper
/// than this (cells).
const DROP: i32 = 14;
const WADES: i32 = 7;
/// Out of the water, it goes on up from it this long (seconds).
const ASHORE: f32 = 0.9;
/// Come up against a wall this often without getting on, it's walled.
const STUCK: u8 = 3;
/// A bird flees up to this high over the ground (cells).
const FLEES_UP: f32 = 110.0;
/// Those of a herd stand this many times their half-widths apart.
const APART: f32 = 1.9;
/// Creeping up on a mouse: so long creeping, so long stock-still.
const CREEPS: f32 = 1.7;
const COILS: f32 = 0.7;

/// How a critter with a life of its own (`Critter::does`) goes when nothing
/// frightens it: which way (-1..1, a share of its run), whether it leaps,
/// whom it faces.
#[derive(Default)]
struct Calm {
    go: f32,
    leap: bool,
    face: Option<Vec2>,
}

/// One of the critters near, as the others see it.
struct Seen {
    e: Entity,
    kind: String,
    pack: Option<super::tactics::Pack>,
    at: Vec2,
    half: f32,
    until: f32,
    from: Vec2,
}

#[allow(clippy::too_many_arguments)]
fn calm(c: &Critter, m: &mut CritterMind, doing: &mut Doing, k: &Kinematics, me: Entity, pack: Option<super::tactics::Pack>, all: &[Seen], player: Option<Vec2>, world: &platypus_sim::World, wild: Wild, now: f32, dt: f32, unit: &mut impl FnMut() -> f32) -> Calm {
    let pos = k.body.pos;
    let grounded = k.loco.grounded();
    // Someone's there: it looks up, and after a while goes its way.
    if let Some(p) = player {
        m.watched += dt;
        m.mouse = None;
        m.race = false;
        if m.watched < WATCHES {
            doing.keep("alert", false);
            m.next = now + 0.4;
            m.dir = Vec2::ZERO;
            return Calm { face: Some(p), ..default() };
        }
        doing.stop();
        let off = (pos.x - p.x).signum();
        return Calm { go: off * c.wander_speed * safe(world, k, off, wild), ..default() };
    }
    m.watched = (m.watched - dt * 0.5).max(0.0);
    // After something, for the fun of it.
    if let Some(prey) = &c.chases {
        let it = all.iter().filter(|o| o.kind == *prey && o.at.distance(pos) < CHASE.0 && (o.at.y - pos.y).abs() < 40.0).min_by(|a, b| a.at.distance(pos).total_cmp(&b.at.distance(pos)));
        match it {
            Some(o) if now < m.chase && o.at.distance(pos) > 14.0 => {
                doing.stop();
                m.mouse = None;
                let to = (o.at.x - pos.x).signum();
                return Calm { go: to * safe(world, k, to, wild), ..default() };
            }
            Some(_) if now >= m.chase && now >= m.rested && m.mouse.is_none() => {
                (m.chase, m.rested) = (now + CHASE.1, now + CHASE.2);
            }
            _ => {}
        }
    }
    // Creeping up on a mouse: low, a step at a time; still; up and down on
    // it, nose first; then a good sniff at where it was.
    if let Some(since) = m.mouse {
        let t = now - since;
        let way = if m.dir.x == 0.0 { k.loco.facing } else { m.dir.x };
        if t < CREEPS {
            doing.keep("stalk", true);
            return Calm { go: way * 0.075 * safe(world, k, way, wild), ..default() };
        }
        if t < CREEPS + COILS {
            return Calm::default();
        }
        if doing.clip.as_deref() == Some("stalk") {
            doing.start("pounce", true);
            return Calm { go: way * 0.42 * safe(world, k, way, wild), leap: true, ..default() };
        }
        if t < CREEPS + COILS + 0.2 || !grounded {
            return Calm { go: way * 0.42, leap: k.body.vel.y > 0.0, ..default() };
        }
        m.mouse = None;
        m.dir = Vec2::ZERO;
        doing.start("sniff", false);
        m.next = now + span(wild, "sniff", 2.0);
        return Calm::default();
    }
    // With its own: near enough to the one it keeps by.
    let lead = (c.herd > 0.0).then(|| {
        let mine = |o: &&Seen| o.e != me && pack.zip(o.pack).is_some_and(|(a, b)| a.id == b.id);
        match &c.mother {
            Some(kind) => all.iter().filter(|o| o.e != me && o.kind == *kind && (mine(o) || o.at.distance(pos) < 250.0)).min_by(|a, b| a.at.distance(pos).total_cmp(&b.at.distance(pos))),
            None => all.iter().filter(mine).filter(|o| o.pack.map(|p| p.rank) < pack.map(|p| p.rank)).min_by_key(|o| o.pack.map(|p| p.rank)),
        }
    });
    let lead = lead.flatten().map(|o| o.at.x - pos.x);
    let strayed = lead.is_some_and(|d| d.abs() > c.herd);
    if now >= m.next || (strayed && m.dir.x == 0.0 && doing.clip.is_none()) {
        m.race = false;
        // (One of its own, who came before it, right where it stands: it
        // moves off a bit. The first of them stays where it is.)
        let crowd = all.iter().filter(|o| c.herd > 0.0 && pack.zip(o.pack).is_some_and(|(a, b)| a.id == b.id && b.rank < a.rank)).find(|o| (o.at.x - pos.x).abs() < (o.half + k.body.half.x) * if c.mother.is_some() { APART * 0.5 } else { APART } && (o.at.y - pos.y).abs() < 40.0);
        if let Some(d) = lead.filter(|_| strayed) {
            // (Each stops where it likes near it, not all on one spot.)
            m.dir = Vec2::new(d.signum(), 0.0);
            m.next = now + 0.5 + unit();
            doing.stop();
        } else if let Some(o) = crowd {
            doing.stop();
            // (On the way it was going, if it was; and just as far as it
            // needs to.)
            let off = pos.x - o.at.x;
            let way = if m.dir.x != 0.0 { m.dir.x } else if off.abs() < 1.0 { k.loco.facing } else { off.signum() };
            m.dir = Vec2::new(way, 0.0);
            m.next = now + 0.25;
        } else if unit() < c.rest {
            m.dir = Vec2::ZERO;
            // (Not the same again, unless it's what it does most.)
            let may = || c.does.iter().enumerate().filter(|(i, d)| *i == 0 || m.last.as_ref() != Some(&d.0)).map(|(_, d)| d);
            let mut left = unit() * may().map(|d| d.1).sum::<f32>();
            let what = may().find(|d| {
                left -= d.1;
                left < 0.0
            });
            m.last = what.map(|d| d.0.clone());
            match what.map(|d| d.0.as_str()) {
                Some("mouse") => {
                    m.mouse = Some(now);
                    m.dir.x = if unit() < 0.5 { -1.0 } else { 1.0 };
                    m.next = now;
                }
                Some(clip) => {
                    doing.start(clip, false);
                    m.next = now + span(wild, clip, c.wander_every * (0.5 + unit()));
                }
                None => {
                    doing.stop();
                    m.next = now + c.wander_every * (0.5 + unit());
                }
            }
        } else {
            doing.stop();
            m.dir = Vec2::new(if unit() < 0.5 { -1.0 } else { 1.0 }, 0.0);
            m.race = c.plays && unit() < 0.45;
            m.next = now + c.wander_every * if m.race { 0.35 + 0.4 * unit() } else { 0.5 + unit() };
        }
    }
    // (Far behind, it hurries.)
    let hurry = lead.filter(|d| c.herd > 0.0 && d.abs() > c.herd * 2.2 && d.signum() == m.dir.x).map_or(1.0, |d| (d.abs() / (c.herd * 2.2)).clamp(1.0, 2.6));
    let go = if m.race { 0.95 } else { (c.wander_speed * hurry).min(1.0) };
    let ok = safe(world, k, m.dir.x, wild);
    if ok == 0.0 && m.dir.x != 0.0 {
        m.dir.x = if strayed { 0.0 } else { -m.dir.x };
        m.next = m.next.max(now + 0.8);
    }
    Calm { go: m.dir.x * go * ok, ..default() }
}

/// How long it does something (`or`: for what has no end of its own).
fn span(w: Wild, clip: &str, or: f32) -> f32 {
    match w.pace(clip) {
        Pace::Once(s) => s,
        _ => or,
    }
}

/// 1: it may walk that way; 0: there's a drop there, or deep water.
fn safe(world: &platypus_sim::World, k: &Kinematics, way: f32, wild: Wild) -> f32 {
    if way == 0.0 || !k.loco.grounded() {
        return 1.0;
    }
    let deep = if wild == Wild::Heron { WADES } else { 2 };
    let foot = k.body.pos.y - k.body.half.y;
    let ok = [3.0, 9.0].into_iter().all(|on| {
        let x = k.body.pos.x + way.signum() * (k.body.half.x + on);
        // (From over its knees down: the first ground there.)
        let mut wet = 0;
        for d in -9..=DROP {
            let at = Vec2::new(x, foot - d as f32 - 0.5);
            if liquid(world, at) {
                wet += 1;
                if wet > deep {
                    return false;
                }
            } else if world.is_solid(CellPos::from_world(at.x, at.y)) {
                return true;
            }
        }
        false
    });
    ok as u8 as f32
}

type Critters<'a> = (Entity, &'a Critter, &'a Kinematics, &'a mut Controls, Option<&'a mut CritterMind>, &'a Creature, Option<&'a super::tactics::Pack>, Option<&'a Alive>, Option<&'a mut Doing>);

fn critters(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<SimWorld>,
    players: Query<(&Kinematics, &Team), Without<Critter>>,
    // (Not the far ones, at rest (`Dormant`): they can't move where the
    // ground isn't loaded, and every critter in the world thinking every
    // tick grew with the world explored.)
    mut q: Query<Critters, Without<crate::creatures::Dormant>>,
    ids: Query<&crate::creatures::Stable>,
) {
    let now = time.elapsed_secs();
    let world = &sim.world;
    // (The players, found once: not every creature gone through for each.)
    // (And how plainly each is seen, by those that keep a look out.)
    let players: Vec<(Vec2, f32)> = players
        .iter()
        .filter(|(_, t)| **t == Team::Player)
        .map(|(pk, _)| (pk.body.pos, if pk.loco.crouching { CREPT } else if pk.body.vel.x.abs() > 150.0 { RUN_AT } else { 1.0 }))
        .collect();
    let all: Vec<Seen> = q
        .iter()
        .filter(|q| q.7.is_some())
        .map(|(e, _, k, _, m, kind, pack, _, _)| Seen { e, kind: kind.kind.clone(), pack: pack.copied(), at: k.body.pos, half: k.body.half.x, until: m.map_or(0.0, |m| m.until), from: m.map_or(Vec2::ZERO, |m| m.from) })
        .collect();
    let dt = time.delta_secs();
    for (e, c, k, mut controls, mind, _, pack, alive, mut doing) in &mut q {
        let Some(mut m) = mind else {
            commands.entity(e).insert(CritterMind::default());
            continue;
        };
        let pos = k.body.pos;
        let plain = |by: f32| if c.wary > 0.0 { by } else { 1.0 };
        if let Some((p, _)) = players.iter().copied().find(|(p, by)| p.distance(pos) < c.flee_range * plain(*by)) {
            m.until = now + c.calm_after;
            m.from = p;
        }
        if let Some(o) = all.iter().find(|o| c.fears.contains(&o.kind) && o.at.distance(pos) < FEARED) {
            m.until = m.until.max(now + 1.5);
            m.from = o.at;
        }
        // (One takes fright: they all do, as long as it does.)
        if let (true, Some(mine)) = (c.herd > 0.0, pack)
            && let Some(o) = all.iter().find(|o| o.e != e && o.pack.is_some_and(|p| p.id == mine.id) && o.until > m.until.max(now) && o.at.distance(pos) < FRIGHT)
        {
            (m.until, m.from) = (o.until, o.from);
        }
        let fleeing = now < m.until;
        let grounded = k.loco.grounded();
        let mut rng = Rng::seeded(&[world.seed(), world.tick(), crate::creatures::stable(&ids, e)]);
        let unit = |rng: &mut Rng| rng.next_u32() as f32 / u32::MAX as f32;
        let away = (pos - m.from).normalize_or(Vec2::X);
        // Every so often, a new way to go (or none: a rest).
        let decide = |m: &mut CritterMind, rng: &mut Rng, two_d: bool| {
            if now >= m.next {
                let a = unit(rng) * std::f32::consts::TAU;
                m.dir = if unit(rng) < c.rest {
                    Vec2::ZERO
                } else if two_d {
                    Vec2::from_angle(a)
                } else {
                    Vec2::new(if unit(rng) < 0.5 { -1.0 } else { 1.0 }, 0.0)
                };
                m.next = now + c.wander_every * (0.5 + unit(rng));
            }
        };
        let cts = &k.loco.contacts;
        let (mut move_x, mut move_y, mut jump) = (0.0, 0.0, false);
        if c.swims {
            if cts.submerged > 0.3 {
                let mut dir = if fleeing { away } else {
                    decide(&mut m, &mut rng, true);
                    m.dir
                };
                // Not out of the water: turn back at its edges, and stay
                // under its surface.
                let ahead = pos + dir.normalize_or_zero() * (k.body.half.x + 4.5);
                if dir != Vec2::ZERO && !liquid(world, ahead) {
                    dir = -dir;
                    m.dir = dir;
                }
                if !liquid(world, pos + Vec2::new(0.0, k.body.half.y + 3.0)) {
                    dir.y = dir.y.min(-0.3);
                }
                let speed = if fleeing { 1.0 } else { c.wander_speed };
                (move_x, move_y) = (dir.x * speed, dir.y * speed);
            } else if grounded && unit(&mut rng) < 0.05 {
                // Stranded: it flops.
                jump = true;
                move_x = if unit(&mut rng) < 0.5 { -1.0 } else { 1.0 };
            }
        } else if let Some((low, high)) = c.hovers {
            let mut dir = if fleeing { (away + Vec2::Y).normalize() } else {
                decide(&mut m, &mut rng, true);
                m.dir
            };
            let h = height(world, pos, (high as i32) * 2);
            if h < low {
                dir.y = dir.y.abs().max(0.6);
            } else if h > high {
                dir.y = -dir.y.abs().max(0.6);
            }
            if cts.ceiling {
                dir.y = -dir.y.abs();
            }
            if (dir.x > 0.0 && cts.wall_right) || (dir.x < 0.0 && cts.wall_left) {
                dir.x = -dir.x;
                m.dir.x = -m.dir.x;
            }
            let speed = if fleeing { 1.0 } else { c.wander_speed };
            (move_x, move_y) = (dir.x * speed, dir.y * speed);
            if move_y == 0.0 {
                // (Hold its height: a flier not steering sinks.)
                move_y = 0.15;
            }
        } else {
            controls.0.aim = Vec2::ZERO;
            // In over its head: up, and for land.
            // (Till it's well out of it, unless something's after it once
            // it's on its feet.)
            if m.shore != 0.0 && cts.submerged > 0.0 {
                m.ashore = now + ASHORE;
            }
            if alive.is_some() && (cts.submerged > 0.75 || (m.shore != 0.0 && now < m.ashore && !(fleeing && grounded && cts.submerged < 0.4))) {
                if m.shore == 0.0 {
                    m.shore = land(world, pos);
                    if m.shore == 0.0 {
                        m.shore = k.loco.facing;
                    }
                }
                if (m.shore > 0.0 && cts.wall_right || m.shore < 0.0 && cts.wall_left) && cts.submerged > 0.9 && unit(&mut rng) < 0.02 {
                    m.shore = -m.shore;
                }
                if let Some(d) = &mut doing {
                    d.stop();
                }
                (m.mouse, m.next, m.dir) = (None, now, Vec2::ZERO);
                controls.0.move_x = m.shore * if c.hops || c.flies { 0.6 } else { 0.45 };
                // (Its head out, no more than that: near the top it strokes
                // along, not up out of the water.)
                let near = !liquid(world, pos + Vec2::Y * (k.body.half.y + 9.0));
                controls.0.move_y = if near { 0.16 } else { 1.0 };
                controls.0.jump = (cts.submerged > 0.8 && k.body.vel.y < 40.0) || (c.hops && grounded && !controls.0.jump);
                continue;
            }
            m.shore = 0.0;
            if fleeing {
                if let Some(d) = &mut doing {
                    d.stop();
                }
                m.mouse = None;
                m.next = now;
                move_x = if pos.x >= m.from.x { 1.0 } else { -1.0 };
                if c.flies {
                    // (Up over the trees, then on, not into the sky.)
                    let up = height(world, pos, FLEES_UP as i32 + 20);
                    move_y = ((FLEES_UP - up) * 0.05).clamp(-0.15, 0.8);
                }
            } else if let (Some(a), Some(d), true) = (alive, &mut doing, !c.does.is_empty() && (grounded || !c.flies)) {
                let someone = players.iter().copied().find(|(p, by)| p.distance(pos) < c.wary * by).map(|p| p.0);
                let calm = calm(c, &mut m, d, k, e, pack.copied(), &all, someone, world, a.wild, now, dt, &mut || unit(&mut rng));
                move_x = calm.go;
                if let Some(at) = calm.face {
                    controls.0.aim = at;
                }
                if calm.leap {
                    controls.0.move_x = move_x;
                    controls.0.move_y = 0.0;
                    controls.0.jump = true;
                    continue;
                }
            } else {
                decide(&mut m, &mut rng, false);
                move_x = m.dir.x * c.wander_speed;
                // A flyer that's calm glides down to land.
                if c.flies && !grounded {
                    move_y = -0.6;
                    move_x = m.dir.x.signum() * 0.5;
                }
            }
            // Walled, on its feet, and able to jump: first it leaps at the
            // wall, as high as it can (out of a hole, up a step too high
            // to hop: hopping from side to side in a pit, it never got
            // out, and they gathered there). Still walled after that, it
            // turns round.
            m.leapt = m.leapt.saturating_sub(1);
            if (pos.x - m.home.x).abs() > ROAM {
                (m.home, m.turns) = (pos, 0);
            }
            let walled = (move_x > 0.0 && cts.wall_right) || (move_x < 0.0 && cts.wall_left);
            // (Against it time and again, not a slope brushed in passing.)
            if (pos.x - m.stuck.0).abs() > 9.0 {
                m.stuck = (pos.x, 0);
            }
            if walled && (grounded || c.flies) {
                m.stuck.1 = m.stuck.1.saturating_add(1);
            }
            let walled = walled && m.stuck.1 >= if c.flies { 1 } else { STUCK };
            if walled && grounded && m.leap == 0 && m.leapt == 0 && !c.flies && !c.swims && c.hovers.is_none() {
                m.leap = LEAP_TICKS;
                m.leapt = LEAP_AGAIN;
            }
            if m.leap > 0 {
                m.leap -= 1;
                // (Let go once it's over the top and coming down.)
                if !grounded && k.body.vel.y < 0.0 {
                    m.leap = 0;
                }
                controls.0.move_x = move_x.signum();
                controls.0.move_y = move_y;
                controls.0.jump = true;
                continue;
            }
            // Walled: turn round. (Not a hopper brushing a slope in the air:
            // it'd turn back at what it's running from.)
            if walled && (grounded || c.flies) {
                m.turns = m.turns.saturating_add(1);
                m.dir.x = -m.dir.x;
                if fleeing {
                    m.from = pos + Vec2::new(move_x * 15.0, 0.0);
                }
                move_x = -move_x;
            }
            // Hoppers move in hops: a hop whenever they're down and going.
            if c.hops && move_x != 0.0 {
                jump = grounded;
                // (Ambling, it pauses between hops; fleeing, it doesn't.)
                if grounded && !controls.0.jump && !fleeing {
                    move_x *= 0.3;
                }
            }
        }
        controls.0.move_x = move_x;
        controls.0.move_y = move_y;
        controls.0.jump = jump && !controls.0.jump;
    }
}

/// Where a kind lives, from `assets/data/life.ron`.
#[derive(Clone, Debug, Deserialize)]
pub struct Haunt {
    pub kind: String,
    /// On the open surface (`Surface`), near water (`Shore`), in it
    /// (`Water`), or in the air of caves (`Cave`).
    #[serde(default = "surface")]
    pub place: Place,
    /// At what time of day (`Any`, `Day`, `Night`); out of its hours it
    /// leaves (once it's out of sight).
    #[serde(default)]
    pub when: When,
    /// Put this high above the ground (cells, low..high): fireflies.
    #[serde(default)]
    pub above: Option<(f32, f32)>,
    /// Only this deep under the surface (cells, from..to).
    #[serde(default)]
    pub depth: Option<(f32, f32)>,
    /// Only in this underground biome (`fungal`, `crystal`, `toxic`, or
    /// `none` for plain rock).
    #[serde(default)]
    pub zone: Option<String>,
    /// Only in these depth bands (`surface`, `underground`, `caverns`,
    /// `deep`, `underworld`: as deep as each is in this world's size); none:
    /// any.
    #[serde(default)]
    pub bands: Vec<String>,
    /// At most this many of it round the player (with `packs`, no more
    /// than the biggest pack at the player's depth either), its lairs'
    /// keepers counted.
    pub most: usize,
    /// A chance a second to spawn one when there are fewer.
    #[serde(default = "half")]
    pub rate: f32,
    /// Only over these surface biomes (`plains`, `forest`, `desert`,
    /// `tundra`, `jungle`, `swamp`, `deep forest`, `mountains`, `ocean`);
    /// none: anywhere.
    #[serde(default)]
    pub biomes: Vec<String>,
    /// Come as a group (a pack): between this many and that many at once,
    /// side by side (still no more than `most` near).
    #[serde(default)]
    pub group: Option<(usize, usize)>,
    /// Others with them, of the same pack: each kind, how likely, between
    /// this many and that many (a stag with his does, their fawns).
    #[serde(default)]
    pub with: Vec<(String, f32, usize, usize)>,
    /// Packs by depth, in place of `group`: from this deep (cells), one up
    /// to this many (`pack_size`: from four up, the smaller more often).
    #[serde(default)]
    pub packs: Vec<(f32, usize)>,
    /// Never within this many cells of where the world starts (the big
    /// ones stay out of a new player's first days).
    #[serde(default)]
    pub away: f32,
    /// Only within this many cells of the world's start (0: anywhere): with
    /// `away`, a ring round it (the start valley's: home, then its edges).
    #[serde(default)]
    pub within: f32,
    /// It comes up out of the ground (the dead: `emerge.rs`), on the
    /// ground nearer than the rest (`EMERGE_NEAR`: so it's seen coming
    /// up), a group one after another.
    #[serde(default)]
    pub emerges: bool,
    /// `Flooded`: only where the water is this open (cells of it either
    /// side and above the spot): the great halls' lakes, not a flooded
    /// tunnel (the leviathan).
    #[serde(default)]
    pub open: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Place {
    Surface,
    Shore,
    Water,
    Cave,
    /// In open water under the ground (the flooded caverns, the great
    /// halls' lakes), on its bed.
    Flooded,
    /// Out in space (the void over the sky), in the open, when you're up
    /// there.
    Space,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum When {
    #[default]
    Any,
    Day,
    Night,
}

impl When {
    /// `time`: of day, 0..1 from midnight.
    fn now(self, time: f32) -> bool {
        let night = !(0.22..0.8).contains(&time);
        match self {
            When::Any => true,
            When::Day => !night,
            When::Night => night,
        }
    }
}

fn surface() -> Place {
    Place::Surface
}

fn half() -> f32 {
    0.5
}

#[derive(Resource)]
struct Life {
    haunts: Vec<Haunt>,
    watch: Watched,
}

impl Life {
    fn load() -> Self {
        let path = data_path("life.ron");
        let haunts = load_ron(&path).unwrap_or_else(|e| {
            warn!("{e}");
            Vec::new()
        });
        Life { haunts, watch: Watched::new(path) }
    }
}

fn reload_life(mut life: ResMut<Life>) {
    if !life.bypass_change_detection().watch.changed() {
        return;
    }
    match load_ron(life.watch.path()) {
        Ok(h) => {
            life.haunts = h;
            info!("life reloaded");
        }
        Err(e) => warn!("life not reloaded: {e}"),
    }
}

/// Critters come and go round the player: spawned out of sight (just past
/// the screen's edge, on the surface; anywhere near for water and caves),
/// gone when far away, or out of their hours and out of sight.
const NEAR: f32 = 675.0;
const GONE: f32 = 1200.0;
const OUT_OF_SIGHT: f32 = 390.0;
/// Tries to find a spot of water or cave a spawn.
const TRIES: usize = 16;
/// Spawn rates scaled (`PLATYPUS_LIFE_RATE`: scenarios that look at what
/// lives where, without waiting minutes).
/// What lives in the caves turns up at this share of its `rate` (the
/// underground was too busy: halved).
const CAVE_RATE: f32 = 0.5;

fn rate_scale() -> f32 {
    static K: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *K.get_or_init(|| std::env::var("PLATYPUS_LIFE_RATE").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0))
}

/// Water life: one of a kind for this many columns of a lake's breadth,
/// looked for this far either side.
const WATER_PER: i32 = 60;
const WATER_SPAN: i32 = 1200;

/// The biggest pack at a depth (`Haunt::packs`).
pub fn pack_most(packs: &[(f32, usize)], depth: f32) -> usize {
    packs.iter().filter(|(d, _)| depth >= *d).map(|&(_, m)| m).last().unwrap_or(1).max(1)
}

/// A pack's size at a depth (`Haunt::packs`): one up to the most for
/// that deep, by `roll` (0..1); from four up the smaller more often (each
/// size's weight `2 × most + 1 − size`: of five, 25 % one, 15 % five), so a
/// deep pack is often a few, now and then the most.
pub fn pack_size(packs: &[(f32, usize)], depth: f32, roll: f32) -> usize {
    let most = pack_most(packs, depth);
    let weight = |n: usize| if most >= 4 { (2 * most + 1 - n) as f32 } else { 1.0 };
    let total: f32 = (1..=most).map(weight).sum();
    let mut left = roll.clamp(0.0, 0.999_999) * total;
    for n in 1..=most {
        left -= weight(n);
        if left < 0.0 {
            return n;
        }
    }
    most
}

/// A group's members this far apart (cells).
const PACK_GAP: f32 = 24.0;
/// What comes up out of the ground does it this near the player (cells,
/// from..to), one after another this far apart (seconds).
const EMERGE_NEAR: (f32, f32) = (150.0, 420.0);
const EMERGE_APART: f32 = 0.9;

/// Passing life: not the player, not a lair's keeper (they stay).
type Passing = (Without<crate::creatures::player::LocalPlayer>, Without<crate::clock::Keeps>, Without<super::Staged>);

#[allow(clippy::too_many_arguments)]
fn ambient(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<SimWorld>,
    life: Res<Life>,
    day: Res<crate::light::Daylight>,
    player: Query<&Kinematics, With<crate::creatures::player::LocalPlayer>>,
    critters: Query<(Entity, &Creature, &Kinematics, Option<&CritterMind>), Passing>,
    keepers: Query<(&Creature, &Kinematics), With<crate::clock::Keeps>>,
    mut clock: Local<f32>,
    mut seed: Local<u64>,
    show: Res<crate::show::ShowMode>,
) {
    let Ok(pk) = player.single() else { return };
    // (Show mode, `show.rs`: life often, the big ones anywhere, what lives
    // deep a quarter as deep.)
    let show = show.0;
    if !sim.generator.wild() {
        return;
    }
    let p = pk.body.pos;
    // (Only what life.ron brings comes and goes this way.)
    for (e, c, k, mind) in &critters {
        let d = k.body.pos.distance(p);
        let of = |h: &Haunt| h.kind == c.kind || h.with.iter().any(|w| w.0 == c.kind);
        let haunts = life.haunts.iter().any(of);
        // (Off its hours only when none of its kind's haunts are in theirs:
        // a zombie of the night, by day, is still the dark wood's.)
        let off_hours = life.haunts.iter().filter(|h| of(h)).all(|h| !h.when.now(day.time));
        // (One walled in where it can't get out, too: no pile in a pit.)
        let trapped = mind.is_some_and(|m| m.trapped());
        if haunts && (d > GONE || ((off_hours || trapped) && d > OUT_OF_SIGHT)) {
            commands.entity(e).despawn();
        }
    }
    *clock += time.delta_secs();
    if *clock < 0.5 {
        return;
    }
    *clock = 0.0;
    *seed += 1;
    let mut rng = Rng::seeded(&[sim.world.seed(), *seed, 0x1F3]);
    let unit = |rng: &mut Rng| rng.next_u32() as f32 / u32::MAX as f32;
    let world = &sim.world;
    let mats = world.materials();
    let kind_at = |x: i32, y: i32| world.get(CellPos::new(x, y)).map(|c| (c.is_air(), mats.phys(c.material)));
    let start = sim.generator.spawn_point();
    for h in &life.haunts {
        if !h.when.now(day.time) {
            continue;
        }
        // (Its lairs' keepers count: none brought to a roost already full.)
        let near = critters.iter().map(|(_, c, k, _)| (c, k)).chain(keepers.iter()).filter(|(c, k)| c.kind == h.kind && k.body.pos.distance(p) < NEAR).count();
        // (No more round the player than its biggest pack where it is: two
        // bats near the top, five deep down.)
        let here = sim.generator.surface_hint(p.x as i32).map_or(0.0, |s| s as f32 - p.y);
        let most = if h.packs.is_empty() { h.most } else { h.most.min(pack_most(&h.packs, here)) };
        let below = if matches!(h.place, Place::Cave | Place::Flooded) { CAVE_RATE } else { 1.0 };
        if near >= most || unit(&mut rng) > h.rate * 0.5 * below * rate_scale() * if show { crate::show::SHOW_RATE } else { 1.0 } {
            continue;
        }
        // (Not near the start, for the big ones.)
        let from_start = (p.x - start.x as f32).abs();
        if !show && ((h.away > 0.0 && from_start < h.away) || (h.within > 0.0 && from_start > h.within)) {
            continue;
        }
        let spot = match h.place {
            Place::Surface | Place::Shore => {
                let side = if unit(&mut rng) < 0.5 { -1.0 } else { 1.0 };
                let (near, far) = if h.emerges { EMERGE_NEAR } else { (495.0, 660.0) };
                let x = (p.x + side * (near + unit(&mut rng) * (far - near))) as i32;
                // The ground there: the first solid cell under open air, near
                // the player's height (not in a cave far below).
                let top = sim.generator.surface_hint(x).unwrap_or(p.y as i32) + 60;
                let Some(y) = (top - 240..=top).rev().find(|&y| {
                    let here = world.get(CellPos::new(x, y));
                    let above = world.get(CellPos::new(x, y + 1));
                    // (The ground, not a tree's wood: through the woods to
                    // the floor.)
                    here.is_some_and(|c| matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder) && !mats.phys(c.material).object) && above.is_some_and(|c| c.is_air() || mats.phys(c.material).kind == Kind::Plant)
                }) else {
                    continue;
                };
                if (y as f32 - p.y).abs() > 300.0 {
                    continue;
                }
                // (Not into a hole it couldn't walk out of.)
                if h.above.is_none() && pit(world, x, y) {
                    continue;
                }
                // (A shore: by one of the seed's lakes or oceans, at its
                // level, with water still in it. Not a puddle, a pond the
                // rain filled, a pool of blood or acid.)
                let lake = (-45..=45).step_by(3).any(|dx| sim.generator.water_hint(x + dx).is_some_and(|level| (level - y).abs() <= 30));
                let shore = lake && (-45..=45).any(|dx| world.get(CellPos::new(x + dx, y)).is_some_and(|c| mats.phys(c.material).kind == Kind::Liquid && !mats.phys(c.material).hot));
                if (h.place == Place::Shore) != shore {
                    continue;
                }
                Some(Vec2::new(x as f32 + 0.5, y as f32 + 1.0))
            }
            // Somewhere near in one of the seed's lakes or oceans (not a
            // pond the rain filled, nor water underground), in cool liquid
            // with room round it; no more of its kind there than the water's
            // breadth holds (a small lake, one or two).
            Place::Water => (0..TRIES).find_map(|_| {
                let (x, y) = ((p.x + (unit(&mut rng) - 0.5) * 1140.0) as i32, (p.y + (unit(&mut rng) - 0.5) * 600.0) as i32);
                let level = sim.generator.water_hint(x).filter(|&level| y < level - 2)?;
                let wet = |dx: i32, dy: i32| kind_at(x + dx, y + dy).is_some_and(|(_, ph)| ph.kind == Kind::Liquid && !ph.hot);
                if !(wet(0, 0) && wet(-6, 0) && wet(6, 0) && wet(0, 5) && wet(0, -5)) {
                    return None;
                }
                let reach = |dir: i32| (1..=WATER_SPAN / 4).take_while(|&n| sim.generator.water_hint(x + dir * n * 4).is_some()).count() as i32 * 4;
                let (lo, hi) = (x - reach(-1), x + reach(1));
                let room = ((hi - lo) / WATER_PER).max(1) as usize;
                let there = critters.iter().filter(|(_, c, k, _)| c.kind == h.kind && (lo as f32..=hi as f32).contains(&k.body.pos.x) && k.body.pos.y < level as f32 + 5.0).count();
                (there < room).then(|| Vec2::new(x as f32 + 0.5, y as f32 - 1.0))
            }),
            // In open water under the ground, on its bed: water all round
            // it, the bed under it.
            Place::Flooded => (0..TRIES).find_map(|_| {
                let (x, y) = ((p.x + (unit(&mut rng) - 0.5) * 1200.0) as i32, (p.y + (unit(&mut rng) - 0.5) * 780.0) as i32);
                if sim.generator.surface_hint(x).is_some_and(|s| y > s - 200) {
                    return None;
                }
                let wet = |dx: i32, dy: i32| kind_at(x + dx, y + dy).is_some_and(|(_, ph)| ph.kind == Kind::Liquid && !ph.hot && ph.corrosive == 0);
                if !(wet(0, 0) && wet(-6, 0) && wet(6, 0) && wet(0, 8) && wet(0, -6)) {
                    return None;
                }
                let o = h.open;
                if o > 0 && !(wet(-o, 0) && wet(o, 0) && wet(0, o / 2) && wet(-o / 2, o / 3) && wet(o / 2, o / 3)) {
                    return None;
                }
                let bed = (y - 120..y).rev().find(|&fy| kind_at(x, fy).is_some_and(|(air, ph)| !air && matches!(ph.kind, Kind::Static | Kind::Powder)))?;
                Some(Vec2::new(x as f32 + 0.5, bed as f32 + 1.0))
            }),
            // Out in space, open round it, when the player's up there too.
            Place::Space => (crate::sky::space_at(&sim, p.y) >= 0.5).then(|| (0..TRIES).find_map(|_| {
                let a = unit(&mut rng) * std::f32::consts::TAU;
                let at = p + Vec2::from_angle(a) * (OUT_OF_SIGHT + unit(&mut rng) * 200.0);
                let (x, y) = (at.x as i32, at.y as i32);
                // (Out past what's loaded is open too: the void's mostly
                // nothing, and what comes there waits till it's in.)
                let open = |dx: i32, dy: i32| kind_at(x + dx, y + dy).is_none_or(|(air, _)| air);
                (crate::sky::space_at(&sim, at.y) >= 0.5 && open(0, 0) && open(-8, 0) && open(8, 0) && open(0, 8) && open(0, -8)).then_some(at)
            })).flatten(),
            // In the air of a cave: open round it, a roof above, well under
            // the surface.
            Place::Cave => (0..TRIES).find_map(|_| {
                let (x, y) = ((p.x + (unit(&mut rng) - 0.5) * 1200.0) as i32, (p.y + (unit(&mut rng) - 0.5) * 780.0) as i32);
                if sim.generator.surface_hint(x).is_some_and(|s| y > s - 45) {
                    return None;
                }
                let open = |dx: i32, dy: i32| kind_at(x + dx, y + dy).is_some_and(|(air, _)| air);
                let roofed = (6..60).any(|dy| kind_at(x, y + dy).is_some_and(|(_, ph)| matches!(ph.kind, Kind::Static)));
                if !(open(0, 0) && open(-6, 0) && open(6, 0) && open(0, 6) && open(0, -6) && roofed) {
                    return None;
                }
                // (Coming up out of the ground: on the floor under there.)
                if h.emerges {
                    let floor = (y - 80..y).rev().find(|&fy| kind_at(x, fy).is_some_and(|(air, ph)| !air && matches!(ph.kind, Kind::Static | Kind::Powder)))?;
                    return Some(Vec2::new(x as f32 + 0.5, floor as f32 + 1.0));
                }
                Some(Vec2::new(x as f32 + 0.5, y as f32))
            }),
        };
        let Some(mut at) = spot else { continue };
        // Never spawn wild ambient life (rabbits, fireflies, birds, generic
        // cave critters, etc.) inside constructed sites (Haunted Manor,
        // courtyard, crypt, deep mine, ruins, etc.) — they have curated spawns.
        if sim.generator.in_site(at.x as i32, at.y as i32) {
            continue;
        }
        // Surface & shore wildlife (rabbits, fireflies, birds, frogs, surface
        // slimes) also never spawn indoors (built background walls or solid
        // overhead roofs like basements, houses, or tunnels).
        if matches!(h.place, Place::Surface | Place::Shore) {
            let (ax, ay) = (at.x as i32, at.y as i32);
            let walled_bg = world
                .get_bg(CellPos::new(ax, ay + 4))
                .is_some_and(|bg| !bg.is_air() && mats.def(bg.material).wall);
            let roofed = (8..=120).step_by(4).any(|dy| {
                world.get(CellPos::new(ax, ay + dy)).is_some_and(|c| {
                    let ph = mats.phys(c.material);
                    !c.is_air() && ph.kind == Kind::Static && !ph.object
                })
            });
            if walled_bg || roofed {
                continue;
            }
        }
        // (What comes up out of the ground: only through soft ground round
        // it, where its pit goes, not rock; the ground there as it lies,
        // up or down a little, on a slope or among roots.)
        let soft_at = |x: i32| {
            (at.y as i32 - 10..=at.y as i32 + 10).rev().find(|&y| kind_at(x, y).is_some_and(|(air, ph)| !air && matches!(ph.kind, Kind::Static | Kind::Powder))).is_some_and(|y| kind_at(x, y).is_some_and(|(_, ph)| crate::creatures::body::emerge::soft(ph)))
        };
        if h.emerges && (-12..=12).step_by(3).filter(|&dx| soft_at(at.x as i32 + dx)).count() < 7 {
            continue;
        }
        // Deep enough, in its biome, and out of sight (not popping in).
        let depth = sim.generator.surface_hint(at.x as i32).map_or(0.0, |s| s as f32 - at.y);
        if h.depth.is_some_and(|(lo, hi)| !((if show { lo / 4.0 } else { lo })..hi).contains(&depth)) {
            continue;
        }
        if let Some(z) = &h.zone
            && sim.generator.zone_at(at.x as i32, at.y as i32).unwrap_or("none") != z
        {
            continue;
        }
        if !h.bands.is_empty() && !sim.generator.band_hint(at.y as i32).is_some_and(|b| h.bands.iter().any(|w| w == b)) {
            continue;
        }
        if matches!(h.place, Place::Cave | Place::Flooded) && at.distance(p) < if h.emerges { EMERGE_NEAR.0 } else { OUT_OF_SIGHT * 0.7 } {
            continue;
        }
        if !show && !h.biomes.is_empty() && !sim.generator.biome_hint(at.x as i32).is_some_and(|b| h.biomes.iter().any(|w| w == b)) {
            continue;
        }
        if let Some((lo, hi)) = h.above {
            at.y += lo + unit(&mut rng) * (hi - lo);
        }
        // (A pack: several side by side, each on the ground there, no more
        // than its room for more.)
        let roll = unit(&mut rng);
        let count = if h.packs.is_empty() { h.group.map_or(1, |(lo, hi)| lo + (roll * (hi.saturating_sub(lo) + 1) as f32) as usize) } else { pack_size(&h.packs, depth, roll) }.clamp(1, most.saturating_sub(near).max(1));
        // (Together, a pack: the first its leader.)
        let mut kinds: Vec<&str> = vec![&h.kind; count];
        for (kind, likely, lo, hi) in &h.with {
            if unit(&mut rng) < *likely {
                let n = lo + (unit(&mut rng) * (hi.saturating_sub(*lo) + 1) as f32) as usize;
                kinds.extend(std::iter::repeat_n(kind.as_str(), n.min(*hi)));
            }
        }
        debug!("life: {} at {:.0},{:.0}", kinds.join("+"), at.x, at.y);
        let pack = (kinds.len() > 1).then(|| ((rng.next_u32() as u64) << 32) | sim.world.tick() & 0xFFFF_FFFF);
        // (Big ones further apart.)
        let gap = if h.with.is_empty() { PACK_GAP } else { PACK_GAP * 1.6 };
        for (n, kind) in kinds.into_iter().enumerate() {
            let mut here = at + Vec2::X * (n as f32 * gap);
            if n > 0 && matches!(h.place, Place::Surface | Place::Shore) {
                let x = here.x as i32;
                let top = here.y as i32 + 40;
                let Some(y) = (top - 80..=top).rev().find(|&y| kind_at(x, y).is_some_and(|(air, ph)| !air && matches!(ph.kind, Kind::Static | Kind::Powder)) && kind_at(x, y + 1).is_some_and(|(air, ph)| air || ph.kind == Kind::Plant)) else {
                    continue;
                };
                here.y = y as f32 + 1.0;
            }
            let emerges = h.emerges;
            spawn_creature(&mut commands, kind, here, move |e| {
                if let Some(id) = pack {
                    e.insert(super::tactics::Pack { id, rank: n as u32 });
                }
                // (Up out of the ground, hidden and still till it's out.)
                if emerges {
                    e.insert((crate::creatures::body::emerge::Emerging::after(n as f32 * EMERGE_APART), crate::creatures::Dormant, Visibility::Hidden));
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Packs grow with depth: two at most near the top, five deep down, a
    /// deep one still often only a few, never more than five.
    #[test]
    fn packs_grow_with_depth_and_still_vary() {
        let packs = [(0.0, 2), (300.0, 3), (800.0, 4), (1600.0, 5)];
        let sizes = |depth: f32| (0..1000).map(|i| pack_size(&packs, depth, i as f32 / 1000.0)).collect::<Vec<_>>();
        let shallow = sizes(100.0);
        assert!(shallow.iter().all(|&n| (1..=2).contains(&n)) && shallow.contains(&1) && shallow.contains(&2), "1-2 near the top");
        let deep = sizes(3000.0);
        let share = |n: usize| deep.iter().filter(|&&m| m == n).count() as f32 / deep.len() as f32;
        assert!(deep.iter().all(|&n| (1..=5).contains(&n)), "never past five");
        assert!(share(1) > share(5) && share(5) > 0.1 && share(1) < 0.3, "deep: one {:.2}, five {:.2}", share(1), share(5));
        assert_eq!(pack_size(&[], 500.0, 0.5), 1, "no packs: one");
    }
}
