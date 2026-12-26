//! Gnashers: a floating mouth from the deep sea's dark, a watcher's cousin
//! that bites instead of burning: a bloated orb that's mostly jaw, tendrils
//! trailing under it. It hangs in the night air like a watcher (held up by
//! its code), keeping its distance (its brain: `Range`), a lure glowing
//! over its crown, its jaw working.
//!
//! - **Snap**: near you, its jaw drops (the tell, short) and it darts in
//!   and bites.
//! - **Drift**: it floats round you on a slow, wandering orbit (Terraria's
//!   demon eyes), never still.
//! - **Lunge**: from there, every couple of seconds, it draws back, its
//!   jaws gaping wide, teeth chattering, turning after you, then holding
//!   still (the tell: get out of the line, or behind something); then it
//!   shoots along that line like an arrow, past where you were, and snaps
//!   shut on what's in it. After, it drifts a moment, spent: open to you.
//!
//! - **Lure** (an abyssal gnasher's, `lure`): its lure flares and pulses,
//!   and what sees it is drawn in toward its jaws while it lasts (break the
//!   line, or run against it); near enough, it snaps.
//! - An abyssal gnasher lunges again before it tires (`lunges`); at three,
//!   the last comes from behind you: it whips round you first. The
//!   first two skim off the ground (a wall still holds its teeth). Three
//!   misses, and it's spent, down low.
//! - **Inhale** (`inhale`): it swells, then draws breath: a cone of it,
//!   turning slowly, that drags in you (run out of its side, get behind
//!   something; near it, only a dash is quicker), arrows, bombs, what lies
//!   about, sand and liquid. Reach its jaws and it has you. It spits what it
//!   swallowed back at you; but acid, lava or fire it chokes on.
//! - **False lures** (`lures`): its light goes out and it's gone in the dark;
//!   lures light round you, all but one of them false. The real one beats in
//!   time with its teeth. Strike that and it's found out, and reels; else it
//!   comes from there.
//!
//! - An angler lurker's (`aquatic`): all of it in the water (the flooded
//!   caverns'): it never leaves it, turning back at its surface and edges.
//! - A cave eel's (`den`): it waits in a nook of the wall, its head out,
//!   still; what swims past near it, it shoots out at (the lunge, its tell
//!   short). Then it hunts: out of its nook after you, snapping and
//!   lunging, till you've been gone a few seconds or led it far from home
//!   (`LEASH`); only then back in. Hurt, it hunts what hurt it.
//!
//! Its hurt is all teeth: pierce.

use bevy::prelude::*;
use platypus_sim::{Cell, CellPos, Kind, WorldEdit};
use serde::Deserialize;

use super::watcher::{clear, float_height, float_seed, ground};
use super::{CustomCreature, CustomSet, frame_anchor};
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprites};
use crate::cloth::Links;
use crate::creatures::body::animation::Animator;
use crate::creatures::{Controls, Harm, Kinematics, Team};
use crate::world::{ChunkLoader, SimWorld};

#[derive(Component, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Gnasher {
    /// Lunges before it's spent (each after the first a short tell).
    pub lunges: u32,
    /// Its lure's pull (cells/s; 0: none), at what's from this near to this
    /// far; its bites this many times as hard.
    pub lure: f32,
    pub lure_range: (f32, f32),
    pub bite: f32,
    /// Its breath: how wide (degrees to each side), how far, how hard it
    /// drags at its jaws (cells/s; fading out to its reach). (0: none.)
    pub inhale: (f32, f32, f32),
    /// Lures it shows in the dark, false ones and its own (0: none).
    pub lures: u32,
    /// Its lure's light as it flares.
    pub glow: (u8, u8, u8),
    /// It lives in the water and never leaves it (an angler lurker).
    pub aquatic: bool,
    /// It waits in a nook of the wall near where it came (a cave eel's),
    /// going for what comes near (within `DEN_REACH`), back in after.
    pub den: bool,
    /// Its lunge held back up to this much longer (s), no two alike: its
    /// teeth chatter till they stop, and then it comes (`LOCK` after).
    pub feint: f32,
    /// A lunge that lands holds on, chewing, till it's shaken off.
    pub latch: bool,
    /// A lunge into rock leaves its teeth stuck in it a while.
    pub sticks: bool,
    /// It bites a mouthful out of the ground and spits it at you.
    pub spits: bool,
    /// A bomb in its open mouth it swallows.
    pub swallows: bool,
    /// Its tendrils' lengths (links): a cave eel's barbels are short.
    pub trail: Vec<usize>,
    /// Where it waits (`den`), and the way it looks out from there; out of
    /// it hunting, how long nothing's been in reach, and its health last.
    #[serde(skip)]
    home: Option<(Vec2, Vec2)>,
    #[serde(skip)]
    hunting: bool,
    #[serde(skip)]
    lost: f32,
    #[serde(skip)]
    last_hp: f32,
    #[serde(skip)]
    doing: Doing,
    /// Lunges left before it's spent.
    #[serde(skip)]
    left: u32,
    /// Drawn this many times its picture's size: its tendrils with it.
    #[serde(skip)]
    scale: f32,
    /// Its waits: snap, lunge, lure, spit.
    #[serde(skip)]
    ready: [f32; 4],
    /// How long this lunge's tell is.
    #[serde(skip)]
    draw: f32,
    /// Latched: where it hangs, off their middle. Stuck: where it's stuck.
    /// Going down for a mouthful: the ground it's after.
    #[serde(skip)]
    hold: Vec2,
    /// What it's bitten off to spit.
    #[serde(skip)]
    mouth: Vec<Cell>,
    /// The bomb it's swallowed.
    #[serde(skip)]
    belly: Option<crate::tools::BombCfg>,
    /// The way it lunges.
    #[serde(skip)]
    aim: Vec2,
    /// Breathing in: how much of what it can't stomach it's had.
    #[serde(skip)]
    sick: u32,
    #[serde(skip)]
    pub(super) breath: Option<(Vec2, Vec2)>,
    /// Gone dark: its lures (off who it's after), its own the first; its
    /// lamp as it was. Which trick's next.
    #[serde(skip)]
    fakes: Vec<Vec2>,
    #[serde(skip)]
    lamp: Option<[f32; 3]>,
    #[serde(skip)]
    turn: bool,
    /// Who it's after, now (its lures are round them).
    #[serde(skip)]
    after: Vec2,
    /// Its tendrils, trailing under it.
    #[serde(skip)]
    tendrils: Vec<Links>,
    #[serde(skip)]
    clock: f32,
    #[serde(skip)]
    started: bool,
}

impl Default for Gnasher {
    fn default() -> Self {
        Gnasher {
            lunges: 1,
            lure: 0.0,
            lure_range: (50.0, 200.0),
            bite: 1.0,
            inhale: (0.0, 0.0, 0.0),
            lures: 0,
            glow: (130, 255, 228),
            aquatic: false,
            den: false,
            feint: 0.0,
            latch: false,
            sticks: false,
            spits: false,
            swallows: false,
            trail: vec![8, 10, 7],
            home: None,
            hunting: false,
            lost: 0.0,
            last_hp: f32::MAX,
            doing: Doing::Hover,
            left: 0,
            scale: 1.0,
            ready: [0.0; 4],
            draw: DRAW,
            hold: Vec2::ZERO,
            mouth: Vec::new(),
            belly: None,
            aim: Vec2::ZERO,
            sick: 0,
            breath: None,
            fakes: Vec::new(),
            lamp: None,
            turn: false,
            after: Vec2::ZERO,
            tendrils: Vec::new(),
            clock: 0.0,
            started: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Doing {
    /// Hovering, keeping its distance, its jaw working.
    #[default]
    Hover,
    /// Its jaw dropped to snap (the tell), then darting in.
    Gape(f32),
    Dart(f32, bool),
    /// Drawn back, gaping, turning after you, then still (the lunge's tell).
    Draw(f32),
    /// Shooting along its line; whether it's bitten yet.
    Lunge(f32, bool),
    /// Its lunge landed: whether it bit (not a shield, not nothing).
    Biting(f32),
    /// Hanging on to them, chewing.
    Latched(f32),
    /// Its teeth stuck in rock.
    Stuck(f32),
    /// Down to the ground for a mouthful; grinding it (the spit's tell).
    Scoop(f32),
    Grind(f32),
    /// A bomb down its throat.
    Swallowed(f32),
    /// Spent: drifting (from under 0: thrown off, reeling).
    Spent(f32),
    /// Its lure flaring, drawing in what sees it.
    Lure(f32),
    /// Swelling (the tell), then breathing in.
    Inhale(f32),
    /// Its light out, false lures about.
    Dark(f32),
    /// Whipping off them for another lunge (behind them, for the last).
    Round(f32),
}

impl CustomCreature for Gnasher {
    const NAME: &'static str = "gnasher";

    fn build(app: &mut App) {
        app.init_resource::<GnasherCanvas>()
            .add_systems(FixedUpdate, (think, draw_in).chain().in_set(CustomSet::Think))
            .add_systems(FixedUpdate, keep_wet.after(crate::creatures::move_creatures))
            .init_resource::<LureCanvas>()
            .add_systems(Update, (draw, draw_tricks));
    }
}

impl Gnasher {
    /// What it's doing, in a word (a scenario's log).
    pub fn doing(&self) -> &'static str {
        match self.doing {
            Doing::Hover => "hover",
            Doing::Gape(_) => "gape",
            Doing::Dart(..) => "dart",
            Doing::Draw(_) => "draw",
            Doing::Lunge(..) => "lunge",
            Doing::Biting(_) => "biting",
            Doing::Latched(_) => "latched",
            Doing::Stuck(_) => "stuck",
            Doing::Scoop(_) => "scoop",
            Doing::Grind(_) => "grind",
            Doing::Swallowed(_) => "swallowed",
            Doing::Spent(t) if t < 0.0 => "reeling",
            Doing::Spent(_) => "spent",
            Doing::Lure(_) => "lure",
            Doing::Inhale(t) if t < SWELL => "swell",
            Doing::Inhale(_) => "inhale",
            Doing::Dark(_) => "dark",
            Doing::Round(_) => "round",
        }
    }

    /// How much it's got in its mouth, and how much of it's bad for it.
    pub fn eaten(&self) -> (usize, u32) {
        (self.mouth.len(), self.sick)
    }
}

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
const SNAP_I: usize = 0;
const LUNGE_I: usize = 1;
/// Hunting what's this near (cells).
const AGGRO: f32 = 340.0;
/// Bobbing this much as it floats (cells; `watcher::float_height`).
const BOB: f32 = 4.0;
/// The snap: at what's this near; its tell; darting this fast this long;
/// its bite (damage, knock); then it waits.
const SNAP_RANGE: f32 = 48.0;
const GAPE: f32 = 0.3;
const DART: (f32, f32) = (300.0, 0.2);
const SNAP_BITE: (f32, f32) = (14.0, 260.0);
const SNAP_EVERY: f32 = 1.8;
/// The lunge: at what's from this near to this far; its tell this long,
/// drawing back this fast, turning after you at this (rad/s) till this
/// long before it goes (then still); shooting this fast, at most this long;
/// its bite (damage, knock, stun); spent this long after; then it waits.
const LUNGE_RANGE: (f32, f32) = (35.0, 230.0);
const DRAW: f32 = 0.65;
const DRAW_BACK: f32 = 35.0;
const FOLLOW: f32 = 2.2;
const LOCK: f32 = 0.25;
const LUNGE: (f32, f32) = (440.0, 0.75);
const LUNGE_BITE: (f32, f32, f32) = (24.0, 480.0, 0.35);
const SPENT: f32 = 0.6;
const LUNGE_EVERY: f32 = 2.2;
/// A lunge after the first: its tell this long (it's already gaping).
const REDRAW: f32 = 0.4;
const LURE_I: usize = 2;
/// The lure: drawing in this long; then it waits this long.
const LURE: f32 = 1.8;
const LURE_EVERY: f32 = 7.0;

/// Breathing in (`inhale`): swelling this long; then this long at it,
/// turning after you at this (rad/s); as many looks for loose cells a tick,
/// each that far off its line at most; most it holds; this much acid, lava
/// or fire down it and it chokes (hurt this much a cell).
const SWELL: f32 = 0.65;
const INHALE: (f32, f32) = (2.3, 0.6);
const SUCKS: u32 = 14;
/// It doesn't breathe in at one nearer than this.
const BREATHES_FROM: f32 = 75.0;
/// Breathing in, it comes to their height this fast at most (cells/s).
const BREATH_SINKS: f32 = 85.0;
const HOLDS: usize = 90;
const CHOKES: (u32, f32) = (14, 3.0);
/// Its tricks (`inhale`, `lures`: turn about), this long between.
const TRICK_EVERY: f32 = 6.0;
/// What it breathes in drags as hard as this share of its pull at its reach.
const FAINT: f32 = 0.35;
/// Gone dark (`lures`): fading this long, lures about till this; each this
/// far off you (from, to); its own beat (s); it goes to its place this fast.
const DARK: (f32, f32) = (0.45, 2.7);
const LURES_AT: (f32, f32) = (80.0, 125.0);
const BEAT: f32 = 0.5;
const SNEAKS: f32 = 230.0;
/// Round behind you before the last of three (`lunges`): there this far off
/// and up, this fast, in this long at most; its tell then this long.
const ROUND: (f32, f32, f32, f32) = (92.0, 34.0, 430.0, 0.6);
const BEHIND_TELL: f32 = 0.5;
/// Three lunges missed: it reels this long.
const WORN: f32 = 1.1;

/// A lunge that latches (`latch`): its bite (damage, knock, stun: they can
/// still move); whether it took is known within this long.
const LATCH_BITE: (f32, f32, f32) = (24.0, 90.0, 0.06);
const TAKES: f32 = 0.08;
/// Latched, it chews every so often (this hard), at most this long. (A
/// heart lost is a second's grace: thrown off in that, only the first
/// bite costs one.) Dragged this far off what it hangs on (a wall in the
/// way), it's scraped off.
const CHEW: (f32, f32) = (1.05, 10.0);
const LATCH: f32 = 2.4;
const SCRAPED: f32 = 14.0;
/// Thrown off, it reels this much longer than a spent lunge.
const REEL: f32 = 0.8;
/// Its teeth stuck (`sticks`) in rock this hard (dirt, wood and ice they
/// come out of), this long.
const ROCK: u8 = 50;
const STUCK: f32 = 1.8;
/// Its spit (`spits`): at what's from this near to this far; the ground
/// for it at most this far under it, gone down to this fast (given up
/// after this long); the mouthful's radius, and the least it's worth.
const SPIT_I: usize = 3;
const SPIT_RANGE: (f32, f32) = (60.0, 210.0);
const SCOOP: (i32, f32, f32) = (130, 270.0, 0.9);
const MOUTHFUL: (f32, usize) = (5.0, 24);
/// It bites off nothing harder than this (stone, not basalt or ore).
const TOOTH: u8 = 65;
/// Grinding it this long (the tell), its mouth open for the last of it, its
/// aim held the last of that; then it waits.
const GRIND: f32 = 0.85;
const OPENS: f32 = 0.25;
const SPIT_LOCK: f32 = 0.1;
const SPIT_EVERY: f32 = 6.0;
/// How fast a mouthful flies (cells a tick): rock, earth, and what's loose
/// (sand, snow: a shower that hurts nothing); how much it falls.
const SPIT_SPEED: (f32, f32, f32) = (7.6, 6.3, 5.7);
const SPIT_FALL: f32 = 0.3;
/// How much of where they're going it aims for.
const SPIT_LEAD: f32 = 0.6;
/// A bomb this near its open maw goes down it (`swallows`: as tall as it
/// gapes; in front of it, it snaps at one this near); it goes off in
/// there this long after: this share of a bomb's reach and power about it,
/// and this share of its power to itself besides. What lives through it
/// reels this long.
const GULP: (f32, f32) = (13.0, 24.0);
const BELLY: f32 = 0.9;
const MUFFLED: (f32, f32) = (0.4, 0.5);
const INSIDE: f32 = 0.55;
const GUTTED: f32 = 2.0;

/// Hovering, the orbit it drifts round them on: how fast it goes round
/// (rad/s), how far off (cells), and how much that swells and shrinks.
const ORBIT: (f32, f32, f32) = (0.7, 105.0, 25.0);

/// Waiting in its nook (`den`): what's this near it goes for (cells); its
/// lunge's tell this much shorter (it's been watching); finding the nook,
/// a wall this far either side at most, from this far under to over it.
const DEN_REACH: f32 = 130.0;
const DEN_TELL: f32 = 0.3;
/// Back in its nook after a lunge, it waits this long before the next.
const DEN_REST: f32 = 3.5;
const DEN_LOOK: i32 = 160;
const DEN_ROWS: (i32, i32) = (-30, 90);
/// Hunting out of its nook: begun by what comes this near it (or near its
/// nook, or hurts it); what's further than this from its nook it lets go;
/// back in once nothing's been in reach this long. Hunting, it lunges
/// again this soon.
const HUNT_NEAR: f32 = 200.0;
const LEASH: f32 = 520.0;
const HUNT_LOSE: f32 = 4.0;
const HUNT_EVERY: f32 = 1.8;

/// Where it goes for: their chest (so its body, hung under its maw, clears
/// the ground on the way).
const CHEST: f32 = 6.0;

/// Whether its maw's on them (their body, a little round).
/// One that lives in the water (`aquatic`): moved out of it, it's back
/// where it was, turned round (down, if that was dry too).
fn keep_wet(sim: Res<SimWorld>, mut q: Query<(&Gnasher, &mut Kinematics)>) {
    let wet = |p: Vec2| sim.world.get(platypus_sim::CellPos::from_world(p.x, p.y)).is_some_and(|c| !c.is_air() && sim.world.materials().phys(c.material).kind == platypus_sim::Kind::Liquid);
    for (o, mut k) in &mut q {
        if !o.aquatic || wet(k.body.pos) {
            continue;
        }
        let k = &mut *k;
        if wet(k.prev_pos) {
            k.body.pos = k.prev_pos;
            k.body.vel = -k.body.vel * 0.4;
        } else {
            k.body.vel.y = k.body.vel.y.min(-60.0);
        }
    }
}

/// A cave eel's nook (`den`): the nearest place, either side of it, in the
/// water hard by a wall (its body just clear of it, water over and under
/// its head); and the way it looks out from there.
fn den(sim: &SimWorld, pos: Vec2, half: Vec2) -> Option<(Vec2, Vec2)> {
    let at = |x: i32, y: i32| sim.world.get(platypus_sim::CellPos::new(x, y)).map(|c| (c.is_air(), sim.world.materials().phys(c.material)));
    let wet = |x: i32, y: i32| at(x, y).is_some_and(|(air, ph)| !air && ph.kind == platypus_sim::Kind::Liquid);
    let rock = |x: i32, y: i32| at(x, y).is_some_and(|(air, ph)| !air && ph.kind == platypus_sim::Kind::Static);
    let (x0, y0) = (pos.x as i32, pos.y as i32);
    let (hx, hy) = (half.x.ceil() as i32 + 2, half.y.ceil() as i32 + 1);
    let mut best: Option<(i32, Vec2, Vec2)> = None;
    for dy in (DEN_ROWS.0..=DEN_ROWS.1).step_by(4) {
        let y = y0 + dy;
        for dir in [-1, 1] {
            // Out along the row, through the water, to the wall.
            let Some(n) = (0..DEN_LOOK).take_while(|&n| !rock(x0 + dir * n, y)).last().map(|n| n + 1) else { continue };
            if n >= DEN_LOOK {
                continue;
            }
            let x = x0 + dir * (n - hx);
            if !(wet(x, y) && wet(x, y + hy) && wet(x, y - hy) && wet(x - dir * hx, y)) {
                continue;
            }
            let far = n.abs() + dy.abs();
            if best.is_none_or(|(f, ..)| far < f) {
                best = Some((far, Vec2::new(x as f32 + 0.5, y as f32 + 0.5), Vec2::new(-dir as f32, 0.0)));
            }
        }
    }
    best.map(|(_, at, out)| (at, out))
}

/// Rock its teeth stick in, just ahead of it.
fn rock_ahead(sim: &SimWorld, pos: Vec2, aim: Vec2, reach: f32) -> Option<(Vec2, Cell)> {
    let mats = sim.world.materials();
    (0..reach as i32).find_map(|d| {
        let p = pos + aim * d as f32;
        let c = sim.world.get(CellPos::from_world(p.x, p.y))?;
        let ph = mats.phys(c.material);
        (ph.kind == Kind::Static).then_some((p, c, ph.hardness))
    }).filter(|x| x.2 >= ROCK).map(|(p, c, _)| (p, c))
}

/// The cells of a mouthful of ground at `at`: earth, sand, rock (nothing
/// built to last, nothing that lives or is a thing).
fn mouthful(sim: &SimWorld, at: Vec2, r: f32) -> Vec<(CellPos, Cell)> {
    let mats = sim.world.materials();
    let (c, n) = (CellPos::from_world(at.x, at.y), r.ceil() as i32);
    let mut out = Vec::new();
    for dy in -n..=n {
        for dx in -n..=n {
            if ((dx * dx + dy * dy) as f32) > r * r {
                continue;
            }
            let p = c.offset(dx, dy);
            let Some(cell) = sim.world.get(p).filter(|c| !c.is_air()) else { continue };
            let ph = mats.phys(cell.material);
            if matches!(ph.kind, Kind::Static | Kind::Powder) && ph.hardness <= TOOTH && !ph.fortified && !ph.object && !ph.living && !ph.platform && !ph.hot {
                out.push((p, cell));
            }
        }
    }
    out
}

/// Which way to throw something at `speed` (cells a tick, slowing and
/// falling as a particle does) from `from` to come down on `to`, which goes
/// at `vel` (cells/s).
fn lob(from: Vec2, to: Vec2, vel: Vec2, speed: f32) -> Vec2 {
    let (keep, fall) = (0.985_f32, platypus_sim::particles::GRAVITY * SPIT_FALL);
    let mut at = to;
    for _ in 0..8 {
        // (How many ticks to get that far, slowing; how far it falls in it.)
        let left = (1.0 - from.distance(at) * (1.0 - keep) / speed).max(0.3);
        let t = left.ln() / keep.ln();
        let drop = fall / (1.0 - keep) * (t - (1.0 - left) / (1.0 - keep));
        at = to + vel * DT * t * SPIT_LEAD + Vec2::Y * drop;
    }
    (at - from).normalize_or(Vec2::X)
}

/// Its mouthful spat out along `dir`: a clod that holds together; what's
/// loose sprays, and hurts nothing.
fn spit(sim: &mut SimWorld, mouth: Vec<Cell>, from: Vec2, dir: Vec2) {
    let mats = sim.world.materials().clone();
    let side = dir.perp();
    let n = mouth.len() as f32;
    for (i, mut cell) in mouth.into_iter().enumerate() {
        let (speed, loose) = spat(mats.phys(cell.material));
        // (Round the clod, evenly: a sunflower's seeds.)
        let (a, r) = (i as f32 * 2.4, (i as f32 / n).sqrt() * 4.5);
        let off = Vec2::from_angle(a) * r;
        let spread = if loose { 0.16 } else { 0.02 };
        let v = (dir + side * (a * 1.7).sin() * spread) * speed * (1.0 - 0.05 * (a * 2.3).cos().abs());
        cell.flags = 0;
        cell.life = 0;
        let landing = if loose { platypus_sim::Landing::Spill } else { platypus_sim::Landing::Settle };
        let mut p = platypus_sim::Particle::new((from + off).into(), v.into(), cell, 240, landing);
        p.gravity = SPIT_FALL;
        sim.world.emit(p);
    }
}

/// How fast it spits this, and whether it's loose (sand, snow, soil).
fn spat(ph: &platypus_sim::material::MatPhys) -> (f32, bool) {
    if ph.kind == Kind::Powder && ph.density < 1800 || ph.hardness <= 5 {
        (SPIT_SPEED.2, true)
    } else if ph.hardness >= ROCK {
        (SPIT_SPEED.0, false)
    } else {
        (SPIT_SPEED.1, false)
    }
}

/// How fast most of a mouthful goes.
fn spit_speed(sim: &SimWorld, mouth: &[Cell]) -> f32 {
    let mats = sim.world.materials();
    mouth.iter().map(|c| spat(mats.phys(c.material)).0).sum::<f32>() / mouth.len().max(1) as f32
}

/// What it's grinding, to the ear.
fn grinding(sim: &SimWorld, mouth: &[Cell]) -> &'static str {
    let speed = spit_speed(sim, mouth);
    if speed > SPIT_SPEED.1 + 0.5 { "mine_stone" } else if speed > SPIT_SPEED.2 + 0.5 { "mine_dirt" } else { "mine_sand" }
}

fn on(maw: Vec2, k: &Kinematics) -> bool {
    ((maw - k.body.pos).abs() - k.body.half).max(Vec2::ZERO).length() <= 5.0
}

#[allow(clippy::type_complexity)]
fn think(
    mut commands: Commands,
    mut sim: ResMut<SimWorld>,
    mut q: Query<(Entity, &mut Gnasher, &mut Kinematics, &mut Controls, &mut Animator, &crate::creatures::Health, Option<&mut crate::creatures::swim::Swimmer>, (&mut Visibility, Option<&mut crate::light::LightSource>))>,
    hunted: Query<(Entity, &Kinematics, &Team, Option<&crate::combat::Invulnerable>), Without<Gnasher>>,
    (mut hits, mut sounds, mut trauma): (MessageWriter<crate::combat::Hit>, MessageWriter<crate::sound::PlaySound>, ResMut<crate::fx::Trauma>),
    (mut flares, mut sparks): (MessageWriter<crate::fx::Flare>, ResMut<crate::vfx::Sparks>),
    (bombs, mut felt, mut named): (Query<(Entity, &crate::props::Bomb, &Kinematics), Without<Gnasher>>, MessageReader<crate::combat::Felt>, ResMut<crate::death::NamedBlasts>),
) {
    let felt: Vec<crate::combat::Felt> = felt.read().copied().collect();
    let mut gulped: Vec<Entity> = Vec::new();
    for (e, mut o, mut k, mut c, mut anim, health, mut swimmer, (mut vis, mut lamp)) in &mut q {
        let (pos, half) = (k.body.pos, k.body.half);
        if !o.started {
            o.started = true;
            o.scale = anim.def.scale;
            o.ready = [1.0, 2.5, 4.0, 3.5];
            o.aim = Vec2::X;
            let link = 2.6 * o.scale;
            o.tendrils = o.trail.iter().map(|&n| Links::new(n, link)).collect();
            if o.den {
                o.home = den(&sim, pos, half);
            }
        }
        o.clock += DT;
        for r in o.ready.iter_mut() {
            *r -= DT;
        }
        let maw = frame_anchor(&anim, &k, "maw", "").unwrap_or(pos);
        let target = hunted.iter().filter(|(_, _, t, _)| t.hunted()).filter(|(_, tk, ..)| tk.body.pos.distance(pos) < AGGRO).min_by(|a, b| a.2.off(a.1.body.pos.distance(pos)).total_cmp(&b.2.off(b.1.body.pos.distance(pos))));
        // (Waiting in its nook: only what comes near it, or near the nook,
        // or hurts it; then it hunts, out after it, till it's gone a while
        // or led it far from home.)
        let hurt = health.hp < o.last_hp - 0.01;
        if let Some((at, _)) = o.home {
            let near = target.is_some_and(|(_, tk, ..)| tk.body.pos.distance(at) < DEN_REACH || tk.body.pos.distance(pos) < HUNT_NEAR);
            if near || (hurt && target.is_some()) {
                o.hunting = true;
                o.lost = 0.0;
            } else if o.hunting {
                let held = target.is_some_and(|(_, tk, ..)| tk.body.pos.distance(at) < LEASH);
                o.lost = if held { 0.0 } else { o.lost + DT };
                o.hunting = o.lost < HUNT_LOSE;
            }
        }
        o.last_hp = health.hp;
        let target = target.filter(|(_, tk, ..)| match o.home {
            None => true,
            Some((at, _)) if o.hunting => tk.body.pos.distance(at) < LEASH,
            Some((at, _)) => tk.body.pos.distance(at) < DEN_REACH || !matches!(o.doing, Doing::Hover),
        });
        let tp = target.map(|(_, tk, ..)| tk.body.pos + Vec2::Y * CHEST);
        let dodging = target.is_some_and(|(.., safe)| safe.is_some_and(|i| i.dodge));
        // A bomb in its open mouth: down it goes.
        let open = match o.doing {
            Doing::Gape(_) | Doing::Dart(_, false) | Doing::Draw(_) | Doing::Lunge(_, false) | Doing::Scoop(_) => true,
            Doing::Grind(t) => t > GRIND - OPENS,
            Doing::Inhale(t) => t > SWELL,
            _ => false,
        };
        if o.swallows
            && open
            && let Some((be, bomb, _)) = bombs.iter().find(|(be, _, bk)| {
                // (Come this near on the tick's way, both of them going.)
                let (from, by) = (bk.body.pos - maw, (bk.body.vel - k.body.vel) * DT);
                let off = from + by * (-from.dot(by) / by.length_squared().max(0.01)).clamp(0.0, 1.0);
                let reach = if off.normalize_or_zero().dot(o.aim) > 0.4 { GULP.1 } else { GULP.0 };
                off.length() < reach * o.scale.max(1.0) && !gulped.contains(be)
            })
        {
            gulped.push(be);
            commands.entity(be).despawn();
            o.belly = Some(bomb.cfg().clone());
            o.mouth.clear();
            o.doing = Doing::Swallowed(0.0);
            sounds.write(crate::sound::PlaySound::at("chomp", maw).pitch(0.6));
        }
        if let Some(tp) = tp {
            o.after = tp;
        }
        // Bites what its maw's on (once a dart, once a lunge).
        let hard = o.bite;
        let mut bite = |o_aim: Vec2, (damage, knock, stun): (f32, f32, f32)| -> bool {
            let damage = damage * hard;
            let Some((who, tk, ..)) = target.filter(|(_, tk, ..)| on(maw, tk)) else { return false };
            hits.write(crate::combat::Hit { by: Some(e), target: who, damage, harm: Harm::Pierce, knock: (o_aim + Vec2::Y * 0.3).normalize_or_zero() * knock, stun, at: maw.lerp(tk.body.pos, 0.5), dir: o_aim, weight: 0.8, crit: false });
            sounds.write(crate::sound::PlaySound::at("chomp", maw).volume(1.0));
            true
        };
        let doing = o.doing;
        let mut next = doing;
        match doing {
            Doing::Hover => {
                if let Some(tp) = tp {
                    let dist = tp.distance(maw);
                    let seen = clear(&sim, maw, tp);
                    if o.ready[SNAP_I] <= 0.0 && seen && dist < SNAP_RANGE {
                        sounds.write(crate::sound::PlaySound::at("chatter", maw).pitch(1.0).volume(0.7));
                        next = Doing::Gape(0.0);
                    } else if (o.inhale.1 > 0.0 || o.lures > 0) && o.ready[LURE_I] <= 0.0 && seen && dist > SNAP_RANGE && dist < 240.0 {
                        // Its tricks, turn about.
                        let breathes = o.lures == 0 || (o.inhale.1 > 0.0 && !o.turn && dist < o.inhale.1 * 0.95);
                        // (Not at its jaws already: there'd be no getting out of it.)
                        let near = breathes && dist < BREATHES_FROM;
                        if !near {
                            o.turn = !o.turn;
                            o.ready[LURE_I] = TRICK_EVERY;
                        }
                        if near {
                            // (Off them, first.)
                            o.ready[LURE_I] = 0.4;
                        } else if breathes {
                            o.aim = (tp - maw).normalize_or(o.aim);
                            o.sick = 0;
                            o.mouth.clear();
                            sounds.write(crate::sound::PlaySound::at("groan", maw).pitch(0.6).volume(1.0));
                            next = Doing::Inhale(0.0);
                        } else {
                            o.fakes = lures(&sim, tp, pos, half, o.lures as usize, float_seed(e) + o.clock);
                            if o.fakes.len() > 1 {
                                sounds.write(crate::sound::PlaySound::at("phase_out", maw).pitch(0.6).volume(0.9));
                                next = Doing::Dark(0.0);
                            }
                        }
                    } else if o.lure > 0.0 && o.ready[LURE_I] <= 0.0 && seen && (o.lure_range.0..o.lure_range.1).contains(&dist) {
                        sounds.write(crate::sound::PlaySound::at("cast", maw).pitch(0.3).volume(0.8));
                        next = Doing::Lure(0.0);
                    } else if o.spits
                        && o.ready[SPIT_I] <= 0.0
                        && seen
                        && (SPIT_RANGE.0..SPIT_RANGE.1).contains(&dist)
                        && let Some(g) = ground(&sim, pos, SCOOP.0)
                        && mouthful(&sim, Vec2::new(pos.x, g - 2.0), MOUTHFUL.0).len() >= MOUTHFUL.1
                    {
                        o.hold = Vec2::new(pos.x, g);
                        sounds.write(crate::sound::PlaySound::at("groan", maw).pitch(1.2).volume(0.8));
                        next = Doing::Scoop(0.0);
                    } else if o.ready[LUNGE_I] <= 0.0 && seen && (LUNGE_RANGE.0..LUNGE_RANGE.1).contains(&dist) {
                        o.aim = (tp - maw).normalize_or(Vec2::X);
                        o.left = o.lunges.max(1);
                        let any = ((o.clock * 12.99 + float_seed(e) * 78.23).sin() * 43758.55).rem_euclid(1.0);
                        o.draw = DRAW + o.feint * any;
                        sounds.write(crate::sound::PlaySound::at("groan", maw).pitch(1.6).volume(0.8));
                        next = Doing::Draw(if o.home.is_some() { DEN_TELL } else { 0.0 });
                    }
                }
            }
            Doing::Gape(t) => {
                if let Some(tp) = tp {
                    o.aim = (tp - maw).normalize_or(o.aim);
                }
                next = if t + DT >= GAPE {
                    sounds.write(crate::sound::PlaySound::at("snap", maw).pitch(0.8));
                    Doing::Dart(0.0, false)
                } else {
                    Doing::Gape(t + DT)
                };
            }
            Doing::Dart(t, bit) => {
                let bit = bit || bite(o.aim, (SNAP_BITE.0, SNAP_BITE.1, 0.2));
                next = if bit || t + DT >= DART.1 {
                    o.ready[SNAP_I] = SNAP_EVERY;
                    o.ready[LUNGE_I] = o.ready[LUNGE_I].max(1.2);
                    if !bit {
                        sounds.write(crate::sound::PlaySound::at("chomp", maw).volume(0.5).pitch(1.2));
                    }
                    Doing::Hover
                } else {
                    Doing::Dart(t + DT, bit)
                };
            }
            Doing::Draw(t) => {
                // Turning after them, slowly, then still.
                if let Some(tp) = tp
                    && t < o.draw - LOCK
                {
                    let want = (tp - maw).normalize_or(o.aim);
                    let turn = (want.to_angle() - o.aim.to_angle() + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                    o.aim = Vec2::from_angle(o.aim.to_angle() + turn.clamp(-FOLLOW * DT, FOLLOW * DT));
                }
                // Its teeth chattering, faster as it goes. (One that holds
                // back: till it's about to come, then not a sound.)
                let every = 0.16 - 0.1 * (t / DRAW).min(1.0);
                if (o.feint <= 0.0 || t < o.draw - LOCK) && (t / every) as u32 != ((t + DT) / every) as u32 {
                    sounds.write(crate::sound::PlaySound::at("chatter", maw).pitch(0.9 + t * 0.5).volume(0.55));
                }
                next = if t + DT >= o.draw {
                    sounds.write(crate::sound::PlaySound::at("snap", maw).pitch(0.55).volume(1.0));
                    trauma.0 = (trauma.0 + 0.12).min(1.0);
                    Doing::Lunge(0.0, false)
                } else {
                    Doing::Draw(t + DT)
                };
            }
            Doing::Lunge(t, bit) => {
                // (A dash slips the jaws that would hold on.)
                let bit = bit || !(o.latch && dodging) && bite(o.aim, if o.latch { LATCH_BITE } else { LUNGE_BITE });
                // (Stopped short: struck rock or the ground, turned off its
                // line by it: no skimming along the floor after.)
                let stopped = t > 0.03 && (k.body.vel - o.aim * LUNGE.0).length() > LUNGE.0 * 0.2;
                let rock = if o.sticks && stopped && !bit { rock_ahead(&sim, pos, o.aim, half.max_element() + 12.0 * o.scale) } else { None };
                // (One with more of them to come skims off the ground, and
                // only a wall holds it: get one behind you.)
                let skims = o.lunges >= 3 && o.left > 1 && rock_ahead(&sim, pos, Vec2::X * o.aim.x.signum(), half.x + 14.0 * o.scale).is_none();
                let rock = rock.filter(|_| !skims);
                next = if bit && o.latch {
                    Doing::Biting(0.0)
                } else if let Some((at, cell)) = rock {
                    // Its teeth in it: there it hangs.
                    o.hold = pos;
                    sim.world.puff(at.into(), cell, 14, 2.4);
                    sounds.write(crate::sound::PlaySound::at("mine_stone", at).pitch(0.7).volume(1.0));
                    sounds.write(crate::sound::PlaySound::at("chomp", maw).pitch(0.7));
                    trauma.0 = (trauma.0 + 0.15).min(1.0);
                    Doing::Stuck(0.0)
                } else if bit || stopped || t + DT >= LUNGE.1 {
                    if !bit {
                        sounds.write(crate::sound::PlaySound::at("chomp", maw).volume(0.6).pitch(0.8));
                    }
                    // Another (an abyssal gnasher's): after them again, a
                    // short tell, before it's spent.
                    if o.left > 1
                        && o.lunges >= 3
                        && let Some((_, tk, ..)) = target
                    {
                        // (Off them, the side it's come out; for the last of
                        // three, round behind them.)
                        o.left -= 1;
                        let came = if pos.x < tk.body.pos.x { -1.0 } else { 1.0 };
                        let side = if o.left > 1 {
                            came
                        } else if (pos.x - tk.body.pos.x).abs() > 40.0 {
                            -came
                        } else {
                            -tk.loco.facing
                        };
                        o.hold = Vec2::new(side * ROUND.0, ROUND.1);
                        sounds.write(crate::sound::PlaySound::at("swing", maw).pitch(0.6).volume(0.9));
                        Doing::Round(0.0)
                    } else if o.left > 1 && tp.is_some() {
                        o.left -= 1;
                        if let Some(tp) = tp {
                            o.aim = (tp - maw).normalize_or(o.aim);
                        }
                        sounds.write(crate::sound::PlaySound::at("chatter", maw).pitch(1.3).volume(0.7));
                        o.draw = DRAW;
                        Doing::Draw(DRAW - REDRAW)
                    } else {
                        Doing::Spent(if o.lunges >= 3 && !bit { -WORN } else { 0.0 })
                    }
                } else {
                    Doing::Lunge(t + DT, bit)
                };
            }
            Doing::Biting(t) => {
                let who = target.map(|x| x.0);
                let took = felt.iter().any(|f| Some(f.target) == who && f.harm == Harm::Pierce && f.dealt > 0.0 && f.at.distance(maw) < 40.0);
                next = if took && let Some((_, tk, ..)) = target {
                    let side = if pos.x < tk.body.pos.x { -1.0 } else { 1.0 };
                    let long = (maw - pos).length();
                    o.hold = Vec2::new(side * (tk.body.half.x + long - 4.0), (pos.y - tk.body.pos.y).clamp(-4.0, 9.0));
                    Doing::Latched(0.0)
                } else if t + DT >= TAKES {
                    Doing::Spent(0.0)
                } else {
                    Doing::Biting(t + DT)
                };
            }
            Doing::Latched(t) => {
                // Off: struck, dashed out of, scraped off on a wall, or
                // left with nothing in its jaws.
                let gap = target.map_or(f32::MAX, |(_, tk, ..)| (tk.body.pos + o.hold).distance(pos));
                if hurt || dodging || (t > 0.2 && gap > SCRAPED) {
                    let away = (pos - tp.unwrap_or(pos - o.aim)).normalize_or(-o.aim);
                    k.body.vel = away * 190.0 + Vec2::Y * 60.0;
                    sounds.write(crate::sound::PlaySound::at("groan", maw).pitch(2.0).volume(0.9));
                    next = Doing::Spent(-REEL);
                } else if t + DT >= LATCH {
                    next = Doing::Spent(0.0);
                } else {
                    if (t / CHEW.0) as u32 != ((t + DT) / CHEW.0) as u32
                        && let Some((who, ..)) = target
                    {
                        hits.write(crate::combat::Hit { by: Some(e), target: who, damage: CHEW.1 * hard, harm: Harm::Pierce, knock: Vec2::ZERO, stun: 0.0, at: maw, dir: o.aim, weight: 0.5, crit: false });
                        sounds.write(crate::sound::PlaySound::at("chomp", maw).volume(0.9).pitch(1.1));
                    } else if (t / 0.13) as u32 != ((t + DT) / 0.13) as u32 {
                        sounds.write(crate::sound::PlaySound::at("chatter", maw).pitch(0.7).volume(0.5));
                    }
                    next = Doing::Latched(t + DT);
                }
            }
            Doing::Stuck(t) => {
                // Heaving at it.
                if (t / 0.3) as u32 != ((t + DT) / 0.3) as u32 {
                    sounds.write(crate::sound::PlaySound::at("chatter", maw).pitch(0.6).volume(0.7));
                    if let Some((at, cell)) = rock_ahead(&sim, pos, o.aim, half.max_element() + 12.0 * o.scale) {
                        sim.world.puff(at.into(), cell, 3, 1.4);
                    }
                }
                next = if t + DT >= STUCK {
                    sounds.write(crate::sound::PlaySound::at("snap", maw).pitch(0.7));
                    k.body.vel = -o.aim * 170.0;
                    Doing::Spent(SPENT * 0.5)
                } else {
                    Doing::Stuck(t + DT)
                };
            }
            Doing::Scoop(t) => {
                let down = pos.y - half.y - o.hold.y;
                next = if down < 4.0 {
                    let r = MOUTHFUL.0 * o.scale.max(1.0);
                    let at = Vec2::new(maw.x.clamp(pos.x - half.x, pos.x + half.x), o.hold.y - 2.0);
                    let took = mouthful(&sim, at, r);
                    if took.len() >= MOUTHFUL.1 {
                        for (p, _) in &took {
                            sim.world.set(*p, Cell::AIR);
                        }
                        sim.world.loosen_fragments(CellPos::from_world(at.x, at.y), r as i32 + 2);
                        o.mouth = took.into_iter().map(|(_, c)| c).collect();
                        sim.world.puff(at.into(), o.mouth[0], 16, 2.6);
                        sounds.write(crate::sound::PlaySound::at("chomp", maw).pitch(0.8));
                        sounds.write(crate::sound::PlaySound::at(grinding(&sim, &o.mouth), at));
                        Doing::Grind(0.0)
                    } else {
                        o.ready[SPIT_I] = 2.0;
                        Doing::Hover
                    }
                } else if t + DT >= SCOOP.2 {
                    o.ready[SPIT_I] = 2.0;
                    Doing::Hover
                } else {
                    Doing::Scoop(t + DT)
                };
            }
            Doing::Grind(t) => {
                let speed = spit_speed(&sim, &o.mouth);
                if t < GRIND - SPIT_LOCK
                    && let Some((_, tk, ..)) = target
                {
                    o.aim = lob(maw, tk.body.pos, tk.body.vel, speed);
                }
                // (Grinding it, crumbs falling.)
                if t < GRIND - OPENS && (t / 0.15) as u32 != ((t + DT) / 0.15) as u32 {
                    sounds.write(crate::sound::PlaySound::at(grinding(&sim, &o.mouth), maw).pitch(0.8 + t * 0.3).volume(0.8));
                    if let Some(&c) = o.mouth.first() {
                        sim.world.puff(maw.into(), c, 4, 1.0);
                    }
                }
                next = if t + DT >= GRIND {
                    let mouth = std::mem::take(&mut o.mouth);
                    spit(&mut sim, mouth, maw + o.aim * 5.0, o.aim);
                    sounds.write(crate::sound::PlaySound::at("spit", maw).pitch(0.6).volume(1.0));
                    sounds.write(crate::sound::PlaySound::at("snap", maw).pitch(0.5));
                    k.body.vel -= o.aim * 130.0;
                    o.ready[SPIT_I] = SPIT_EVERY;
                    o.ready[LUNGE_I] = o.ready[LUNGE_I].max(1.0);
                    o.ready[SNAP_I] = o.ready[SNAP_I].max(0.5);
                    Doing::Hover
                } else {
                    Doing::Grind(t + DT)
                };
            }
            Doing::Swallowed(t) => {
                // The fuse, seen through it, quicker and quicker.
                let every = 0.16 - 0.12 * (t / BELLY);
                if (t / every) as u32 != ((t + DT) / every) as u32 {
                    flares.write(crate::fx::Flare { at: pos, color: [1.6, 0.6, 0.15], life: 0.09 });
                    sounds.write(crate::sound::PlaySound::at("chatter", maw).pitch(1.5).volume(0.5));
                }
                next = if t + DT >= BELLY {
                    if let Some(cfg) = o.belly.take() {
                        named.name(pos, crate::death::Cause::new("A swallowed bomb", "blown up"));
                        sim.world.apply_edit(&WorldEdit::Explode { center: CellPos::from_world(pos.x, pos.y), radius: (cfg.radius as f32 * MUFFLED.0) as i32, power: (cfg.power as f32 * MUFFLED.1) as u8 });
                        hits.write(crate::combat::Hit { by: None, target: e, damage: cfg.power as f32 * INSIDE, harm: Harm::Blunt, knock: Vec2::Y * 220.0, stun: 0.6, at: pos, dir: Vec2::Y, weight: 2.0, crit: false });
                    }
                    Doing::Spent(-GUTTED)
                } else {
                    Doing::Swallowed(t + DT)
                };
            }
            Doing::Lure(t) => {
                // Its lure flaring, pulsing; what sees it drawn in toward
                // its jaws (the line broken, let go); near, it snaps.
                let pulse = ((t * 9.0).sin() * 0.5 + 0.5) * 0.6 + 0.4;
                if ((t + DT) / 0.1) as u32 != (t / 0.1) as u32 {
                    if let Some(bulb) = frame_anchor(&anim, &k, "lure", "") {
                        let (r, g, b) = o.glow;
                        flares.write(crate::fx::Flare { at: bulb, color: [r as f32 / 270.0 * pulse, g as f32 / 270.0 * pulse, b as f32 / 270.0 * pulse], life: 0.14 });
                        sparks.emit(&lure_motes(o.glow), 3, bulb, Vec2::Y, Vec2::ZERO);
                    }
                }
                if let Some((who, tk, ..)) = target
                    && clear(&sim, maw, tk.body.pos)
                {
                    commands.entity(who).try_insert(crate::creatures::Tugged { to: maw, speed: o.lure, left: 0.1 });
                    // (Drawn in near: it snaps.)
                    if tk.body.pos.distance(maw) < SNAP_RANGE * 0.7 {
                        o.ready[LURE_I] = LURE_EVERY;
                        o.ready[SNAP_I] = 0.0;
                        next = Doing::Gape(0.0);
                    }
                }
                if next == doing {
                    next = if t + DT >= LURE {
                        o.ready[LURE_I] = LURE_EVERY;
                        Doing::Hover
                    } else {
                        Doing::Lure(t + DT)
                    };
                }
            }
            Doing::Round(t) => {
                let to = o.after + o.hold;
                next = if t + DT >= ROUND.3 || pos.distance(to) < 16.0 {
                    o.aim = (o.after - maw).normalize_or(o.aim);
                    o.draw = DRAW;
                    sounds.write(crate::sound::PlaySound::at("chatter", maw).pitch(1.4).volume(0.8));
                    Doing::Draw(DRAW - BEHIND_TELL)
                } else {
                    Doing::Round(t + DT)
                };
            }
            Doing::Inhale(t) => {
                let on_it = t >= SWELL;
                if let Some(tp) = tp {
                    // (Swelling, it turns after you; at it, only slowly.)
                    let most = if on_it { INHALE.1 } else { FOLLOW } * DT;
                    let by = o.aim.angle_to((tp - maw).normalize_or(o.aim)).clamp(-most, most);
                    o.aim = Vec2::from_angle(by).rotate(o.aim).normalize_or(o.aim);
                }
                let mut stop = false;
                if on_it {
                    if (t / 0.24) as u32 != ((t + DT) / 0.24) as u32 {
                        sounds.write(crate::sound::PlaySound::at("updraft", maw).pitch(0.7).volume(0.9));
                    }
                    let (wide, reach, pull) = o.inhale;
                    for (who, tk, ..) in &hunted {
                        let d = tk.body.pos - maw;
                        if d.length() < reach && o.aim.angle_to(d).abs() < wide.to_radians() && clear(&sim, maw, tk.body.pos) {
                            let speed = pull * (1.0 - (1.0 - FAINT) * d.length() / reach);
                            commands.entity(who).try_insert(crate::creatures::Tugged { to: maw, speed, left: 0.05 });
                        }
                    }
                    let fresh = suck(&mut sim, maw, o.aim, o.inhale, (e.to_bits(), o.clock), HOLDS - o.mouth.len().min(HOLDS));
                    for (cell, bad) in fresh {
                        if bad {
                            o.sick += 1;
                        } else {
                            o.mouth.push(cell);
                        }
                    }
                    if o.sick >= CHOKES.0 {
                        // It chokes on it.
                        hits.write(crate::combat::Hit { by: None, target: e, damage: o.sick as f32 * CHOKES.1, harm: Harm::Blunt, knock: -o.aim * 160.0, stun: 0.2, at: maw, dir: -o.aim, weight: 1.0, crit: false });
                        sounds.write(crate::sound::PlaySound::at("groan", maw).pitch(2.2).volume(1.0));
                        o.sick = 0;
                        o.mouth.clear();
                        next = Doing::Spent(-GUTTED);
                        stop = true;
                    } else if !dodging && let Some((who, tk, ..)) = target.filter(|(_, tk, ..)| on(maw, tk)) {
                        // Dragged into its jaws.
                        let (damage, knock, stun) = if o.latch { LATCH_BITE } else { LUNGE_BITE };
                        hits.write(crate::combat::Hit { by: Some(e), target: who, damage: damage * hard, harm: Harm::Pierce, knock: o.aim * knock, stun, at: maw.lerp(tk.body.pos, 0.5), dir: o.aim, weight: 0.8, crit: false });
                        sounds.write(crate::sound::PlaySound::at("chomp", maw).volume(1.0));
                        o.mouth.clear();
                        next = if o.latch { Doing::Biting(0.0) } else { Doing::Spent(0.0) };
                        stop = true;
                    }
                }
                if !stop {
                    next = if t + DT < SWELL + INHALE.0 {
                        Doing::Inhale(t + DT)
                    } else if o.mouth.len() >= MOUTHFUL.1 {
                        // What it swallowed, back at them.
                        Doing::Grind(GRIND * 0.35)
                    } else {
                        o.mouth.clear();
                        Doing::Spent(0.0)
                    };
                }
                o.breath = (on_it && matches!(next, Doing::Inhale(_))).then_some((maw, o.aim));
            }
            Doing::Dark(t) => {
                // Its own beats with its teeth; the rest glow, out of time.
                let gone = t >= DARK.0;
                if gone && (t / BEAT) as u32 != ((t + DT) / BEAT) as u32 {
                    let bulb = frame_anchor(&anim, &k, "lure", "").unwrap_or(pos);
                    sounds.write(crate::sound::PlaySound::at("chatter", bulb).pitch(0.8).volume(0.8));
                }
                next = if hurt && gone {
                    // Found out.
                    sounds.write(crate::sound::PlaySound::at("groan", maw).pitch(2.0).volume(1.0));
                    o.fakes.clear();
                    Doing::Spent(-GUTTED * 0.8)
                } else if t + DT >= DARK.1 {
                    o.fakes.clear();
                    o.aim = (o.after - maw).normalize_or(o.aim);
                    o.left = o.lunges.max(1);
                    o.draw = DRAW;
                    sounds.write(crate::sound::PlaySound::at("groan", maw).pitch(1.6).volume(0.9));
                    Doing::Draw(0.0)
                } else {
                    // (Walked into, or struck at, a false one's gone.)
                    let after = o.after;
                    let near = |f: &Vec2| hunted.iter().any(|(_, tk, tt, _)| tt.hunted() && ((after + *f) - tk.body.pos).abs().cmplt(tk.body.half + Vec2::splat(6.0)).all());
                    for i in (1..o.fakes.len()).rev() {
                        if gone && near(&o.fakes[i]) {
                            sparks.emit(&lure_motes(o.glow), 12, after + o.fakes[i], Vec2::Y, Vec2::ZERO);
                            o.fakes.remove(i);
                        }
                    }
                    Doing::Dark(t + DT)
                };
            }
            Doing::Spent(t) => {
                next = if t + DT >= SPENT {
                    let resting = o.home.is_some() && !o.hunting;
                    o.ready[LUNGE_I] = if resting { DEN_REST } else if o.hunting { HUNT_EVERY } else { LUNGE_EVERY };
                    o.ready[SNAP_I] = o.ready[SNAP_I].max(if resting { DEN_REST * 0.5 } else { 0.6 });
                    Doing::Hover
                } else {
                    Doing::Spent(t + DT)
                };
            }
        }
        o.doing = next;
        if !matches!(next, Doing::Inhale(_)) {
            o.breath = None;
        }
        // Its light out, and it with it.
        if o.lures > 0 {
            let dark = matches!(next, Doing::Dark(_));
            let want = if matches!(next, Doing::Dark(t) if t >= DARK.0) { Visibility::Hidden } else { Visibility::Inherited };
            if *vis != want {
                *vis = want;
            }
            if let Some(l) = lamp.as_deref_mut() {
                match (dark, o.lamp) {
                    (true, None) => {
                        o.lamp = Some(l.color);
                        l.color = [0.0; 3];
                    }
                    (false, Some(was)) => {
                        l.color = was;
                        o.lamp = None;
                    }
                    _ => {}
                }
            }
        }
        // Its face: shut darting and lunging (snapped), gaping in its tells,
        // working its jaw hovering.
        let clip = match next {
            Doing::Gape(_) | Doing::Draw(_) => "gape",
            Doing::Dart(_, false) | Doing::Lunge(_, false) => "gape",
            Doing::Dart(_, true) | Doing::Lunge(_, true) => "snap",
            Doing::Scoop(_) => "gape",
            Doing::Grind(t) if t > GRIND - OPENS => "gape",
            // (Its jaw going.)
            Doing::Grind(t) | Doing::Latched(t) => if (t / 0.13) as u32 % 2 == 0 { "snap" } else { "ajar" },
            Doing::Biting(_) | Doing::Swallowed(_) => "snap",
            Doing::Stuck(_) => "ajar",
            Doing::Spent(_) => "ajar",
            Doing::Lure(_) => "ajar",
            Doing::Inhale(t) if t < SWELL * 0.6 => "snap",
            Doing::Inhale(_) => "gape",
            Doing::Dark(_) => "snap",
            Doing::Round(_) => "ajar",
            Doing::Hover => "idle",
        };
        if anim.force.as_deref() != Some(clip) {
            anim.play(clip);
        }
        // Floating: held high over the ground, bobbing; facing what it's
        // after; its tells and its lunge steered here.
        let feet = pos.y - half.y;
        let over = ground(&sim, Vec2::new(pos.x, feet + 2.0), 120).map(|g| feet - g);
        // (Mostly up out of reach, now and then down beside you: Terraria's
        // eyes. It lunges down from up there.)
        let (float, _) = float_height(o.clock, float_seed(e));
        let height = float + (o.clock * 1.1).sin() * BOB;
        c.0.move_y = over.map_or(-0.5, |h| ((height - h) * 0.08).clamp(-1.0, 1.0));
        c.0.jump = false;
        match next {
            // (Facing its prey, backing off or not: its mouth to them; down,
            // beside them.)
            // (In its nook, or back to it: still there, looking out.)
            Doing::Hover if !o.hunting && let Some((at, out)) = o.home => {
                let to = at - pos;
                c.0.move_x = (to.x * 0.06).clamp(-1.0, 1.0);
                c.0.move_y = (to.y * 0.06).clamp(-1.0, 1.0);
                if to.length() < 3.0 {
                    k.body.vel *= 0.8;
                }
                c.0.aim = tp.unwrap_or(maw + out * 60.0);
            }
            Doing::Hover => {
                if let Some(tp) = tp {
                    c.0.aim = tp;
                    // Drifting round them (Terraria's eyes): a slow,
                    // wandering orbit over and about them, never still,
                    // lunging from wherever it's got to.
                    let seed = float_seed(e);
                    let turn = o.clock * ORBIT.0 + seed * std::f32::consts::TAU + (o.clock * 0.31 + seed * 5.0).sin() * 1.2;
                    let r = ORBIT.1 + ORBIT.2 * (o.clock * 0.53 + seed * 3.0).sin();
                    let goal = tp + Vec2::new(turn.cos() * r, (0.25 + 0.6 * turn.sin().abs()) * r);
                    let to = goal - pos;
                    c.0.move_x = (to.x * 0.045).clamp(-1.0, 1.0);
                    c.0.move_y = (to.y * 0.045 + (o.clock * 1.1).sin() * 0.15).clamp(-1.0, 1.0);
                }
            }
            Doing::Lure(_) => {
                // Still, its maw to them, its lure up.
                k.body.vel *= 0.85;
                c.0.move_x = 0.0;
                c.0.move_y = 0.0;
                if let Some(tp) = tp {
                    c.0.aim = tp;
                }
            }
            Doing::Inhale(t) => {
                // Still; swelling, it draws back; its maw to them.
                // (Down to their height: what it draws in comes along the ground.)
                let down = Vec2::Y * ((o.after.y + 6.0 - maw.y) * 3.0).clamp(-BREATH_SINKS, BREATH_SINKS);
                k.body.vel = k.body.vel.lerp(if t < SWELL { -o.aim * 26.0 + down } else { down }, 0.15);
                k.body.pos.x += (o.clock * 60.0).sin() * if t < SWELL { 0.35 * t / SWELL } else { 0.25 };
                (c.0.move_x, c.0.move_y) = (0.0, 0.0);
                c.0.aim = maw + o.aim * 60.0;
            }
            Doing::Dark(t) => {
                // To its place in the dark, and with them from there.
                let to = o.after + o.fakes.first().copied().unwrap_or(Vec2::Y * 90.0) - pos;
                let want = if t < DARK.0 * 0.6 { Vec2::ZERO } else { (to * 6.0).clamp_length_max(SNEAKS) };
                k.body.vel = k.body.vel.lerp(want, 0.2);
                (c.0.move_x, c.0.move_y) = (0.0, 0.0);
                c.0.aim = o.after;
            }
            Doing::Round(_) => {
                // Up over them and round.
                let to = o.after + o.hold - pos;
                let over = Vec2::Y * (to.x.abs() * 0.5).min(60.0);
                k.body.vel = k.body.vel.lerp((to + over).normalize_or_zero() * ROUND.2, 0.3);
                (c.0.move_x, c.0.move_y) = (0.0, 0.0);
                c.0.aim = o.after;
            }
            Doing::Gape(_) | Doing::Draw(_) => {
                // Still, or drawing back from its line (the tell).
                let back = if matches!(next, Doing::Draw(_)) { -o.aim * DRAW_BACK } else { Vec2::ZERO };
                k.body.vel = k.body.vel.lerp(back, 0.2);
                c.0.move_x = 0.0;
                c.0.move_y = 0.0;
                c.0.aim = maw + o.aim * 60.0;
                // (A tremble, its jaws gaping.)
                if let Doing::Draw(t) = next {
                    k.body.pos.x += ((o.clock * 70.0).sin() * 0.35) * (t / DRAW);
                }
            }
            // (A swimmer strikes: a kick and a burst of strokes, its own
            // after.)
            Doing::Dart(t, false) if let Some(sw) = swimmer.as_mut() => {
                if t == 0.0 {
                    sw.strike(&mut k, o.aim, DART.0, DART.1);
                }
                c.0.move_x = o.aim.x;
                c.0.move_y = o.aim.y;
                c.0.aim = maw + o.aim * 60.0;
            }
            Doing::Lunge(t, false) if let Some(sw) = swimmer.as_mut() => {
                if t == 0.0 {
                    sw.strike(&mut k, o.aim, LUNGE.0, LUNGE.1);
                }
                c.0.move_x = o.aim.x;
                c.0.move_y = o.aim.y;
                c.0.aim = maw + o.aim * 60.0;
            }
            Doing::Dart(t, false) => {
                k.body.vel = o.aim * DART.0 * (1.0 - t / DART.1 * 0.5);
                c.0.move_x = o.aim.x;
                c.0.move_y = o.aim.y;
                c.0.aim = maw + o.aim * 60.0;
            }
            Doing::Lunge(_, false) => {
                k.body.vel = o.aim * LUNGE.0;
                c.0.move_x = o.aim.x;
                c.0.move_y = o.aim.y;
                c.0.aim = maw + o.aim * 60.0;
            }
            Doing::Latched(t) => {
                // On them, worrying at it.
                if let Some((_, tk, ..)) = target {
                    let want = tk.body.pos + o.hold + Vec2::new((t * 47.0).sin() * 1.6, (t * 31.0).sin());
                    k.body.vel = ((want - pos) / DT * 0.6 + tk.body.vel).clamp_length_max(700.0);
                    c.0.aim = tk.body.pos + Vec2::Y * o.hold.y;
                }
                c.0.move_x = 0.0;
                c.0.move_y = 0.0;
            }
            Doing::Stuck(_) => {
                k.body.vel = ((o.hold - pos) / DT * 0.4).clamp_length_max(200.0);
                k.body.pos.x += (o.clock * 60.0).sin() * 0.4;
                c.0.move_x = 0.0;
                c.0.move_y = 0.0;
                c.0.aim = maw + o.aim * 60.0;
            }
            Doing::Scoop(_) => {
                let to = o.hold + Vec2::Y * (half.y + 1.0) - pos;
                k.body.vel = k.body.vel.lerp(to.normalize_or_zero() * SCOOP.1, 0.25);
                c.0.move_x = 0.0;
                c.0.move_y = -1.0;
                c.0.aim = tp.unwrap_or(maw + o.aim * 60.0);
            }
            Doing::Grind(_) => {
                // Back up off the ground with it, its maw to them.
                k.body.vel = k.body.vel.lerp(Vec2::Y * 55.0, 0.12);
                c.0.move_x = 0.0;
                c.0.move_y = 0.3;
                c.0.aim = maw + o.aim * 60.0;
            }
            Doing::Swallowed(t) => {
                k.body.vel = k.body.vel.lerp(Vec2::new((t * 26.0).sin() * 90.0, 40.0), 0.2);
                c.0.move_x = 0.0;
                c.0.move_y = 0.2;
            }
            Doing::Spent(t) if t < 0.0 => {
                // Reeling: down low, in reach.
                k.body.vel *= 0.92;
                c.0.move_x = 0.0;
                c.0.move_y = -0.7;
            }
            Doing::Biting(_) | Doing::Dart(_, true) | Doing::Lunge(_, true) | Doing::Spent(_) => {
                // Spent: slowing, sinking a little, drifting.
                k.body.vel *= 0.86;
                c.0.move_x = 0.0;
                c.0.move_y = c.0.move_y.min(-0.2);
            }
        }
        // Its tendrils trailing under it (lifting and streaming behind as
        // it shoots along).
        for (i, l) in o.tendrils.iter_mut().enumerate() {
            if let Some(top) = frame_anchor(&anim, &k, ["t0", "t1", "t2"][i], "") {
                l.swing(top, 260.0);
            }
        }
    }
}

/// Places for its lures round who's at `tp`: its own first (the furthest
/// from where it is), each in clear sight of them, with room for it, apart.
fn lures(sim: &SimWorld, tp: Vec2, pos: Vec2, half: Vec2, many: usize, any: f32) -> Vec<Vec2> {
    let roll = |n: usize| ((any * 12.99 + n as f32 * 78.23).sin() * 43758.55).rem_euclid(1.0);
    let mut out: Vec<Vec2> = Vec::new();
    for n in 0..24 {
        if out.len() >= many {
            break;
        }
        // (Round them, from their sides up over their head.)
        let a = std::f32::consts::PI * (0.02 + 0.96 * roll(n));
        let off = Vec2::from_angle(a) * (LURES_AT.0 + (LURES_AT.1 - LURES_AT.0) * roll(n + 50));
        let p = tp + off;
        let room = [Vec2::ZERO, Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y].iter().all(|d| !super::watcher::solid(sim, p + *d * (half + 2.0)));
        if room && clear(sim, tp, p) && out.iter().all(|q| q.distance(off) > 45.0) {
            out.push(off);
        }
    }
    if let Some(far) = (0..out.len()).max_by(|&a, &b| (tp + out[a]).distance(pos).total_cmp(&(tp + out[b]).distance(pos))) {
        out.swap(0, far);
    }
    out
}

/// What its breath takes out of the ground and off its top: the first cell
/// along each of a few lines in the cone, if it's loose (sand, liquid, fire)
/// and nothing kept; flown to its maw, to be seen. Each, and whether it's
/// bad for it.
fn suck(sim: &mut SimWorld, maw: Vec2, aim: Vec2, (wide, reach, _): (f32, f32, f32), (id, clock): (u64, f32), room: usize) -> Vec<(Cell, bool)> {
    let mats = sim.world.materials().clone();
    let mut got = Vec::new();
    for i in 0..SUCKS {
        let r = platypus_sim::rng::hash(&[id, clock.to_bits() as u64, i as u64]) % 10_000;
        let dir = Vec2::from_angle((r as f32 / 5_000.0 - 1.0) * wide.to_radians()).rotate(aim);
        for d in 4..reach as i32 {
            let p = maw + dir * d as f32;
            let at = CellPos::from_world(p.x, p.y);
            let Some(cell) = sim.world.get(at) else { break };
            if cell.is_air() {
                continue;
            }
            let ph = mats.phys(cell.material);
            let bad = ph.hot || matches!(mats.def(cell.material).name.as_str(), "acid" | "fire" | "blight");
            if matches!(ph.kind, Kind::Powder | Kind::Liquid) && !ph.object && !ph.fortified && !mats.def(cell.material).counted && (bad || got.len() < room) {
                sim.world.set(at, Cell::AIR);
                let v = -dir * (6.0 + d as f32 / 60.0);
                let mut fly = platypus_sim::Particle::new(p.into(), v.into(), cell, (d as f32 / 6.0).ceil().max(1.0) as u16, platypus_sim::Landing::Vanish);
                fly.gravity = 0.0;
                sim.world.emit(fly);
                got.push((cell, bad));
            }
            // (Smoke, plants, webs: past them.)
            if matches!(ph.kind, Kind::Static | Kind::Powder | Kind::Liquid) {
                break;
            }
        }
    }
    got
}

/// Its breath on things: bombs, what lies about, arrows in the air turned
/// in toward its maw.
#[allow(clippy::type_complexity)]
fn draw_in(
    q: Query<&Gnasher>,
    mut things: Query<&mut Kinematics, (Or<(With<crate::props::Bomb>, With<crate::hands::Dropped>)>, Without<Gnasher>, Without<Team>)>,
    mut arrows: Query<(&mut crate::archery::Arrow, &Transform)>,
) {
    for o in &q {
        let Some((maw, aim)) = o.breath else { continue };
        let (wide, reach, pull) = o.inhale;
        // (How hard it's drawn from there, if it is.)
        let drawn = |p: Vec2| {
            let d = maw - p;
            (d.length() < reach && aim.angle_to(-d).abs() < wide.to_radians()).then(|| d.normalize_or_zero() * pull * (1.4 - d.length() / reach))
        };
        for mut k in &mut things {
            if let Some(v) = drawn(k.body.pos) {
                k.body.vel = k.body.vel.lerp(v, 0.15);
            }
        }
        for (mut a, t) in &mut arrows {
            if a.coming().is_some()
                && let Some(v) = drawn(t.translation.truncate())
            {
                let speed = a.vel.length();
                a.vel = (a.vel + v * DT * 12.0).normalize_or_zero() * speed;
            }
        }
    }
}

/// Motes off its lure as it flares (its glow, drifting up).
fn lure_motes((r, g, b): (u8, u8, u8)) -> crate::magic::runes::Emitter {
    let pale = |c: u8| c.saturating_add(90);
    crate::magic::runes::Emitter {
        count: 1.0,
        life: (0.4, 0.9),
        colors: vec![(pale(r), pale(g), pale(b)), (r, g, b), (r / 2, g / 2, b / 2)],
        speed: 18.0,
        spread: 1.2,
        gravity: -15.0,
        drag: 2.0,
        size: 1.0,
        jitter: 4.0,
        glow: true,
    }
}

/// Its breath and its lures: over the dark.
#[derive(Resource)]
pub struct LureCanvas(Canvas);

impl Default for LureCanvas {
    fn default() -> Self {
        LureCanvas(Canvas::new("Gnashers' lures", 15.7))
    }
}

fn draw_tricks(mut commands: Commands, mut canvas: ResMut<LureCanvas>, mut images: ResMut<Assets<Image>>, camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>, q: Query<(&Gnasher, &Kinematics, &Animator)>, (time, sim): (Res<Time>, Res<SimWorld>), mut sprites: CanvasSprites) {
    let Ok((cam, loader)) = camera.single() else { return };
    let any = q.iter().any(|(o, ..)| matches!(o.doing, Doing::Inhale(_) | Doing::Dark(_)));
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, any) else { return };
    let now = time.elapsed_secs();
    let roll = |n: u32, s: u32| ((n as f32 * 12.99 + s as f32 * 78.23).sin() * 43758.55).rem_euclid(1.0);
    for (o, k, anim) in &q {
        match o.doing {
            // Its breath: streaks of air running in to its maw, faint as it
            // swells (where it'll be), then hard.
            Doing::Inhale(t) => {
                let maw = frame_anchor(anim, k, "maw", "").unwrap_or(k.body.pos);
                let (wide, reach, _) = o.inhale;
                let on = t >= SWELL;
                // (As far as the first rock, each way.)
                let open: Vec<f32> = (0..=12).map(|s| super::watcher::trace(&sim, maw, Vec2::from_angle((s as f32 / 6.0 - 1.0) * wide.to_radians()).rotate(o.aim), reach).distance(maw)).collect();
                let n = 64;
                for i in 0..n {
                    let a = (roll(i, 1) * 2.0 - 1.0) * wide.to_radians();
                    let far = open[(roll(i, 1) * 12.0).round() as usize];
                    let dir = Vec2::from_angle(a).rotate(o.aim);
                    let speed = if on { 1.5 + roll(i, 2) } else { 0.35 };
                    // (From its reach in, quicker and quicker.)
                    let u = 1.0 - (now * speed + roll(i, 3)).fract();
                    let d = 6.0 + reach * u.powf(0.7);
                    let long = if on { 5.0 + 9.0 * (1.0 - u) } else { 2.0 };
                    for s in (0..long as i32).take_while(|s| d + (*s as f32) < far) {
                        let p = (maw + dir * (d + s as f32)).floor().as_ivec2();
                        let f = (1.0 - s as f32 / long) * (1.0 - u * 0.6);
                        px.put(p.x, p.y, [206, 210, 220, (if on { 170.0 } else { 70.0 } * f) as u8]);
                    }
                }
                // (Its edges.)
                for (side, far) in [(-1.0f32, open[0]), (1.0, open[12])] {
                    let dir = Vec2::from_angle(side * wide.to_radians()).rotate(o.aim);
                    for d in (10..far as i32).filter(|d| (*d as f32 + now * if on { 160.0 } else { 30.0 }).rem_euclid(12.0) < 4.0) {
                        let p = (maw + dir * d as f32).floor().as_ivec2();
                        px.put(p.x, p.y, [200, 120, 130, if on { 130 } else { 80 }]);
                    }
                }
            }
            Doing::Dark(t) => {
                let (r, g, b) = o.glow;
                let up = (t / DARK.0 - 0.4).clamp(0.0, 1.0);
                for (i, off) in o.fakes.iter().enumerate() {
                    let real = i == 0;
                    let at = if real { frame_anchor(anim, k, "lure", "").unwrap_or(k.body.pos) } else { o.after + *off + Vec2::new((now * 1.3 + i as f32).sin(), (now * 1.7 + i as f32 * 2.0).cos()) * 4.0 };
                    // (Its own beats, sharp, with its teeth; the rest swell
                    // and fade, slowly, each its own.)
                    let much = if real { 0.35 + 0.65 * (1.0 - (t.rem_euclid(BEAT) / BEAT)).powi(3) } else { 0.62 + 0.3 * (now * (2.1 + i as f32 * 0.7) + i as f32 * 2.3).sin() } * up;
                    let n = 6;
                    for y in -n..=n {
                        for x in -n..=n {
                            let d = Vec2::new(x as f32, y as f32).length();
                            let a = if d < 1.9 { 1.0 } else { (1.0 - d / n as f32).max(0.0) * 0.45 } * much;
                            if a > 0.02 {
                                let p = at.floor().as_ivec2() + IVec2::new(x, y);
                                let c = if d < 1.2 { [255, 226, 226] } else { [r, g, b] };
                                px.put(p.x, p.y, [c[0], c[1], c[2], (a * 255.0) as u8]);
                            }
                        }
                    }
                    // Its teeth, a glint of them as it beats.
                    if real && much > 0.72 * up {
                        let maw = frame_anchor(anim, k, "maw", "").unwrap_or(k.body.pos);
                        let side = o.aim.perp();
                        for s in -4..=4 {
                            let p = (maw + side * s as f32 * 2.0).floor().as_ivec2();
                            px.put(p.x, p.y, [226, 220, 204, ((much - 0.6) * 380.0).clamp(0.0, 200.0) as u8]);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Its tendrils.
#[derive(Resource)]
pub struct GnasherCanvas(Canvas);

impl Default for GnasherCanvas {
    fn default() -> Self {
        GnasherCanvas(Canvas::new("Gnashers", 10.3))
    }
}

fn draw(mut commands: Commands, mut canvas: ResMut<GnasherCanvas>, mut images: ResMut<Assets<Image>>, camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>, q: Query<&Gnasher>, mut sprites: CanvasSprites) {
    let Ok((cam, loader)) = camera.single() else { return };
    let any = q.iter().any(|o| o.started);
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, any) else { return };
    for o in q.iter().filter(|o| o.started && !matches!(o.doing, Doing::Dark(t) if t >= DARK.0)) {
        // Dark and fleshy, two cells thick near the orb, a pale sea-green
        // speck at each tip.
        for l in &o.tendrils {
            let pts = l.points();
            for i in 1..pts.len() {
                let (a, b) = (pts[i - 1], pts[i]);
                let n = (a.distance(b) * 2.0).ceil() as i32;
                for s in 0..=n {
                    let p = a.lerp(b, s as f32 / n.max(1) as f32).floor().as_ivec2();
                    px.put(p.x, p.y, [62, 54, 80, 255]);
                    if i < 4 {
                        px.put(p.x + 1, p.y, [38, 33, 50, 255]);
                    }
                }
            }
            if let Some(tip) = pts.last() {
                let p = tip.floor().as_ivec2();
                px.put(p.x, p.y, [120, 230, 210, 255]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mouthful spat, flying as particles do, comes down on what it's at:
    /// rock as far as it spits, earth and sand from over them, or near.
    #[test]
    fn a_mouthful_comes_down_on_them() {
        let (near, far) = ([Vec2::new(70.0, -60.0), Vec2::new(-120.0, 0.0), Vec2::new(180.0, -50.0)], [Vec2::new(200.0, 0.0), Vec2::new(180.0, 40.0)]);
        for (speed, far) in [(SPIT_SPEED.0, &far[..]), (SPIT_SPEED.1, &[]), (SPIT_SPEED.2, &[])] {
            for &to in near.iter().chain(far) {
                let mut v = lob(Vec2::ZERO, to, Vec2::ZERO, speed) * speed;
                let (mut p, mut near) = (Vec2::ZERO, f32::MAX);
                for _ in 0..90 {
                    v.y -= platypus_sim::particles::GRAVITY * SPIT_FALL;
                    v *= 0.985;
                    p += v;
                    near = near.min(p.distance(to));
                }
                assert!(near < 9.0, "to {to} at {speed}: {near} off");
            }
        }
    }
}
