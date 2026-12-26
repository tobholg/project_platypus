//! Finding the way, for creatures (`platypus_nav`, DESIGN §14.4): each kind
//! of creature's profile (read from its file: size, movement, how far it
//! may fall), its way planned when the straight line won't do, and followed
//! a step at a time as a brain would press keys: walk, step off, jump (held
//! as the arc was), climb, fly, swim. Brains ask (`Ways::steer`); the
//! hunter does when what it's after can't be walked straight to.
//!
//! A way is planned again when what it's going for has moved off it, when
//! it's been a while and it didn't reach, when the creature's off it, or
//! when it's made no headway for a while. The grid's tiles are made again
//! when their chunk's cells change, no more often than every `REMAKE`
//! ticks (falling sand changes a chunk every tick). With the arena's
//! overlays on (Y), every way is drawn.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use platypus_nav::{Kind, Move, NODE, Nav, NodePos, Profile, Search, node_feet, node_of};

use crate::creatures::def::{CreatureDef, Creatures};
use crate::creatures::{ByDoors, Creature, Kinematics, WorldGrid};
use crate::world::{SimWorld, TickSet};

/// Ticks a chunk's tiles are kept, at least, once made again.
const REMAKE: u64 = 15;
/// Ticks before a way that didn't reach is planned again; with no headway
/// (the same node, on the ground) this long, it's planned again too.
const REPLAN: u64 = 60;
const STUCK: u64 = 45;
/// A step that failed (stuck on it, or thrown off it) costs this much more
/// (s) when planning again, twice that the next time, and so on up to
/// `FAILED_MOST`; forgotten after `FAILED_FOR` ticks.
const FAILED: f32 = 1.5;
const FAILED_MOST: f32 = 24.0;
const FAILED_FOR: u64 = 900;
/// Failed steps remembered, at most (the oldest go).
const FAILED_KEPT: usize = 8;
/// Out of `BUDGET` with no way found, twice as much the next time, up to
/// this many times.
const WIDEST: usize = 8;
/// A running jump begun without the speed for it: back this far first
/// (cells).
const RUN_UP: f32 = 12.0;
/// So near where it's to stop and jump from, it slows (cells).
const BRAKE: f32 = 6.0;
/// A leap up at a hold out of reach: the key held so long (ticks).
const LEAP_HELD: u64 = 8;
/// A digger with no way round digs its way for so long (ticks), then looks
/// for one again.
const SEALED_FOR: u64 = 900;
/// Nodes a search may look at.
const BUDGET: usize = 2500;
/// What it's going for, moved this many nodes off the way's end: planned
/// again.
const MOVED: i32 = 3;
/// Planning a tick may spend (µs): past it, the rest plan next tick (a
/// first search over new ground works out every node's moves: slower).
const TICK_BUDGET: u64 = 2000;

pub struct WayPlugin;

impl Plugin for WayPlugin {
    fn build(&self, app: &mut App) {
        assert_eq!(platypus_nav::NODE * platypus_nav::TILE, platypus_sim::CHUNK, "a nav tile is a chunk");
        app.init_resource::<Ways>()
            .add_systems(FixedUpdate, forget_changed.after(TickSet::Cells))
            .add_systems(FixedUpdate, dig.in_set(TickSet::Bodies).before(crate::creatures::move_creatures))
            .add_systems(Update, (draw, reread));
    }
}

/// Everyone's ways: the grid, each kind's profile, and what it cost.
/// (`PLATYPUS_NONAV=1`: none: everything goes straight at what it's
/// after, as before, to compare.)
#[derive(Resource)]
pub struct Ways {
    off: bool,
    pub nav: Nav,
    /// The same, for those who open doors: a shut one's no wall to them.
    pub by_doors: Nav,
    /// (By kind, gravity in eighths (`zerog::eighths`), and whether it may
    /// dig.)
    profiles: HashMap<String, HashMap<(u8, bool), Arc<Profile>>>,
    /// The tempo they were made at (`tempo.rs`: creatures move at its pace;
    /// a jump's arc and hold with it).
    pace: f32,
    remade: HashMap<IVec2, u64>,
    /// Searches made, nodes they looked at, and the time (µs), since the
    /// readouts last took them.
    pub searches: u32,
    pub looked: usize,
    pub micros: u64,
    /// This tick's planning so far (the tick, µs).
    spent: (u64, u64),
    /// Planning a tick may spend (µs): `TICK_BUDGET`, less under load
    /// (`load::Load::plan_micros`, set each tick by `hunt`).
    pub tick_budget: u64,
    /// The load's level (`load`): far off, what it's going for may move
    /// further before the way's planned again.
    pub load: u8,
}

impl Default for Ways {
    fn default() -> Self {
        Ways { off: std::env::var("PLATYPUS_NONAV").is_ok_and(|v| !v.is_empty()), nav: Nav::default(), by_doors: Nav::default(), profiles: HashMap::new(), pace: 1.0, remade: HashMap::new(), searches: 0, looked: 0, micros: 0, spent: (0, 0), tick_budget: TICK_BUDGET, load: 0 }
    }
}

/// The kinds' files changed, or the tempo: their profiles made again.
fn reread(creatures: Res<Creatures>, tempo: Res<crate::tempo::Tempo>, mut ways: ResMut<Ways>) {
    let pace = tempo.pace();
    if (creatures.is_changed() && !creatures.is_added()) || (pace - ways.pace).abs() > 1e-4 {
        ways.pace = pace;
        ways.forget_profiles();
    }
}

/// One creature's way.
#[derive(Component, Default, Debug)]
pub struct Way {
    /// Where it's going (the node), and the way: where it began, each step
    /// the node reached and how; whether it gets there; the next step; when
    /// it was made.
    goal: Option<NodePos>,
    start: NodePos,
    pub path: Vec<(NodePos, Move)>,
    pub whole: bool,
    i: usize,
    made: u64,
    /// The gravity it was made for (in eighths: `zerog::eighths`; 0: none
    /// yet).
    eighths: u8,
    /// Whether it was made for one that may dig.
    digs: bool,
    /// The jump key held until (tick), and which way the jump goes.
    hold_until: u64,
    flight: f32,
    /// The node it was last at; the nearest it's come to its next step
    /// (cells), and since when it's come no nearer (headway: jittering
    /// between two nodes isn't any).
    at: NodePos,
    near: f32,
    since: u64,
    /// Steps that failed it lately: each where from, where to, by what, how
    /// often, and when last. They cost more when it plans again, so it
    /// doesn't try the same thing for ever.
    failed: Vec<(NodePos, NodePos, std::mem::Discriminant<Kind>, u32, u64)>,
    /// When its last jump came down: the key's let go a moment before the
    /// next (held on, that's no new press: it never left the ground).
    landed: u64,
    /// Going back for a run at a jump.
    back_off: bool,
    /// So many times `BUDGET` looked at next (0: once): it ran out short of
    /// a way.
    wide: usize,
    /// There's no way without digging: it may dig till then.
    sealed: u64,
    /// Where it's digging (a node: its body's room there), if it is;
    /// whether the way digs down there; and the feet its hole is dug round
    /// (along: the node's column at its own feet' height, so it tunnels on
    /// level and doesn't climb the face for a way a few cells up).
    pub dig: Option<NodePos>,
    pub dig_down: bool,
    pub dig_feet: Vec2,
    /// A search under way (the tick's planning ran out before it was
    /// done: it goes on next tick, the way it has followed meanwhile).
    search: Option<Box<Search>>,
}

impl Way {
    /// What it's at now, if it has a way.
    pub fn step(&self) -> Option<Kind> {
        self.path.get(self.i).map(|(_, m)| m.kind)
    }

    /// In the air on a jump of its way's: to be seen through to its landing
    /// (steered as the arc was, whatever's straight ahead by now).
    pub fn in_flight(&self) -> bool {
        self.flight != 0.0
    }

    /// It isn't going on just now (frozen between darts, in a swing,
    /// waiting its turn): not stuck.
    pub fn pause(&mut self, tick: u64) {
        self.since = tick;
    }

    /// It's gone off its way of its own will (a pounce): the way's done
    /// with, and none of its steps failed it.
    pub fn leave(&mut self) {
        *self = Way { failed: std::mem::take(&mut self.failed), at: self.at, since: self.since, eighths: self.eighths, digs: self.digs, sealed: self.sealed, ..Way::default() };
    }

    /// The step it's on failed: dearer next time.
    fn fail(&mut self, tick: u64) {
        let Some(&(to, m)) = self.path.get(self.i) else { return };
        let from = if self.i == 0 { self.start } else { self.path[self.i - 1].0 };
        let by = std::mem::discriminant(&m.kind);
        if let Some(f) = self.failed.iter_mut().find(|f| f.2 == by && close(f.0, from) && close(f.1, to)) {
            f.3 += 1;
            f.4 = tick;
            return;
        }
        if self.failed.len() >= FAILED_KEPT {
            self.failed.remove(0);
        }
        self.failed.push((from, to, by, 1, tick));
    }

    /// What's failed, as the search is told it.
    fn dear(&self) -> Vec<platypus_nav::Dear> {
        self.failed.iter().map(|&(from, to, by, times, _)| platypus_nav::Dear { from, to, by, secs: (FAILED * 2f32.powi(times as i32 - 1)).min(FAILED_MOST) }).collect()
    }
}

/// The same place, near enough (a node either way).
fn close(a: NodePos, b: NodePos) -> bool {
    (a - b).abs().max_element() <= 1
}

/// What following the way asks of the body this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Steer {
    pub move_x: f32,
    pub move_y: f32,
    /// A new press of jump, or the key held (a jump's rise).
    pub jump: bool,
    pub hold: bool,
    /// Down through the platform it stands on.
    pub down: bool,
}

impl Ways {
    /// A kind's profile (made the first time it's asked for), as it moves
    /// at the game's tempo, under so many eighths of the ground's gravity
    /// (high in the sky: it jumps higher and further); digging, if it may.
    pub fn profile(&mut self, kind: &str, def: &CreatureDef, tempo: &crate::tempo::Tempo, eighths: u8, digs: bool) -> Arc<Profile> {
        let digs = digs && def.dig.is_some();
        // (Looked up by the name as it is: no String made each time.)
        if let Some(p) = self.profiles.get(kind).and_then(|m| m.get(&(eighths, digs))) {
            return p.clone();
        }
        self.profiles
            .entry(kind.to_string())
            .or_default()
            .entry((eighths, digs))
            .or_insert_with(|| {
                // (No fall damage: it'll drop a long way.)
                let drop = def.fall_damage.map_or(150.0, |f| f.safe_height);
                let stats = tempo.apply(&def.movement, false);
                let stats = if eighths < 8 { crate::zerog::lighter(&stats, eighths as f32 / 8.0) } else { stats };
                let p = Profile::new(def.size, &stats, drop).dreading(def.dread()).webbing(def.web_walker);
                Arc::new(match &def.dig {
                    Some(d) if digs => p.digging(d.digging()),
                    _ => p,
                })
            })
            .clone()
    }

    /// Places round `about` (cells off, from `span.0` to `span.1`) where its
    /// body has room and real rock to hold: where its feet would be. A few
    /// dozen looked at, other ones by `salt`.
    pub fn perches(&mut self, world: &platypus_sim::World, creatures: &Creatures, tempo: &crate::tempo::Tempo, kind: &str, about: Vec2, span: (f32, f32), salt: u64) -> Vec<Vec2> {
        let Some(def) = creatures.get(kind) else { return Vec::new() };
        let p = self.profile(kind, def, tempo, 8, false);
        let grid = ByDoors::new(world, false);
        let mut v = self.nav.view(&grid, p.size);
        let unit = |n: u64| (platypus_sim::rng::hash(&[salt, n, 0x9E4C]) % 4096) as f32 / 4096.0;
        (0..60)
            .map(|i| node_of(about + Vec2::from_angle(unit(i * 2) * std::f32::consts::TAU) * (span.0 + (span.1 - span.0) * unit(i * 2 + 1))))
            .filter(|n| v.fits(*n) && v.rock(*n) && !v.wet(*n))
            .map(node_feet)
            .collect()
    }

    /// The kinds' profiles again (their files changed).
    pub fn forget_profiles(&mut self) {
        self.profiles.clear();
    }

    /// The way to `goal` (a point its feet should reach), followed a tick:
    /// what to press. None: no way's known (go straight at it). `digs`: it
    /// may dig where that's quicker (burrowing); else only round.
    #[allow(clippy::too_many_arguments)]
    pub fn steer(&mut self, world: &platypus_sim::World, creatures: &Creatures, tempo: &crate::tempo::Tempo, c: &Creature, k: &Kinematics, way: &mut Way, goal: Vec2, digs: bool, tick: u64) -> Option<Steer> {
        if self.off {
            return None;
        }
        let def = creatures.get(&c.kind)?;
        let feet = k.body.pos - Vec2::Y * k.body.half.y;
        let at = node_of(feet + Vec2::Y * 0.5);
        let to = node_of(goal + Vec2::Y * 0.5);
        let grounded = k.loco.grounded() || k.loco.clinging().is_some();
        // (High up gravity's less, and its jumps go higher: on its feet
        // somewhere lighter or heavier than its way was made for, it's
        // made again; in the air it follows the way it has.)
        let digs = def.dig.is_some() && (digs || tick < way.sealed);
        let here = crate::zerog::eighths(world.gravity(feet.y));
        if (here != way.eighths || digs != way.digs) && (grounded || way.eighths == 0) {
            *way = Way { eighths: here, digs, at: way.at, since: way.since, sealed: way.sealed, ..Way::default() };
        }
        let p = self.profile(&c.kind, def, tempo, way.eighths, way.digs);
        let on_feet = k.loco.grounded();
        // (Its feet at a floor, near enough: on a slope the planner has it
        // up to a step higher than it stands.)
        let rough = p.step.max(NODE - 1) as f32 + 0.5;
        let opens = def.opens_doors();
        let grid = ByDoors::new(world, opens);
        let nav = if opens { &mut self.by_doors } else { &mut self.nav };
        // (Its feet at a node: on the floor there, to the cell, not the
        // node's bottom. A step climbed to that stopped up to three cells
        // short of a ledge's top, for good.)
        let mut feet_at = |n: NodePos| {
            let floor = nav.view(&grid, p.size).stand(n);
            Vec2::new(node_feet(n).x, floor.unwrap_or(n.y * NODE) as f32)
        };
        // Landed (or caught hold of something): that jump's over.
        let landed = way.flight != 0.0 && grounded && tick > way.hold_until + 2;
        if landed {
            way.flight = 0.0;
            way.hold_until = 0;
            way.landed = tick;
        }
        way.at = at;
        way.failed.retain(|f| tick.saturating_sub(f.4) < FAILED_FOR);
        // (Digging, it stays a while where it is: that's headway too.)
        let digging = way.dig.is_some();
        // Where on the way it is: the nearest step from here on, reached
        // (within a node: a flyer cuts across them).
        let near = way.path.iter().enumerate().skip(way.i).min_by_key(|(_, (n, _))| (*n - at).abs().max_element());
        // (A dig step: in its column, a few nodes up or down is there: it
        // digs along at its own height, not up its face for a way a little
        // higher. A climb step, for a climbing digger: a node off is there
        // (on its feet on a pile of its own crumbs, it can't get to the
        // node exactly; any other climber can, and skipping it a node off
        // had a centipede miss its way round an overhang).)
        let was = way.i;
        if let Some((j, (n, m))) = near
            && ((*n - at).abs().max_element() <= 1 && (*n == at || !grounded || p.fly > 0.0 || p.climb && p.dig.is_some() && m.kind == Kind::Climb) || m.kind == Kind::Dig && n.x == at.x && (n.y - at.y).abs() <= ALONG_SLACK)
        {
            way.i = j + 1;
        }
        // (On its feet in a step's column, no more than a step over or
        // under its floor: there. The ground under the one cell the
        // planner stood it on may have it a little lower.)
        // (Holding a wall, pressed up to it, it's up to a node off the
        // middle of its step's, across.)
        if way.i == was
            && let Some(&(n, m)) = way.path.get(way.i)
        {
            let f = feet_at(n);
            let walked = on_feet && matches!(m.kind, Kind::Walk | Kind::Drop | Kind::Climb) && n.x == at.x && (f.y - feet.y).abs() <= rough;
            let held = k.loco.clinging().is_some_and(|c| c.x != 0.0) && m.kind == Kind::Climb && (f.x - feet.x).abs() <= NODE as f32 + 1.0 && (f.y - feet.y).abs() <= 1.5;
            if walked || held {
                way.i += 1;
            }
        }
        if way.i != was {
            way.near = f32::MAX;
            way.back_off = false;
        }
        let left = way.path.get(way.i).map_or(0.0, |(n, _)| feet_at(*n).distance(feet));
        if left < way.near - 1.0 || airborne(tick, way, grounded) || digging {
            way.near = way.near.min(left);
            way.since = tick;
        }
        let stuck = grounded && !digging && tick.saturating_sub(way.since) > STUCK;
        let off = grounded && !way.path.is_empty() && way.i <= way.path.len() && {
            // (Knocked down off where it set out from, too.)
            let prev = if way.i == 0 { way.start } else { way.path[way.i - 1].0 };
            let next = way.path.get(way.i).map_or(prev, |s| s.0);
            (at - prev).abs().max_element() > 1 && (at - next).abs().max_element() > 1
        };
        // (Down from a jump, and not where it was to come down: caught on
        // something on the way.)
        let off = off || landed && way.i == was && way.path.get(way.i).is_some_and(|(_, m)| matches!(m.kind, Kind::Jump(_)));
        // (Or in the column it's to jump from, but not on that floor: an
        // arc from anywhere else goes somewhere else.)
        let off = off
            || on_feet
                && way.path.get(way.i).is_some_and(|(_, m)| matches!(m.kind, Kind::Jump(_)))
                && {
                    let from = if way.i == 0 { way.start } else { way.path[way.i - 1].0 };
                    from.x == at.x && (feet_at(from).y - feet.y).abs() > rough
                };
        // (Far off and under load, what it's going for may move further
        // before it plans again: a way a little stale out there doesn't
        // show.)
        let slack = MOVED + match self.load {
            0 => 0,
            l => (to - at).abs().max_element() / [0, 24, 16, 10][l.min(3) as usize],
        };
        let moved = way.goal.is_none_or(|g| (g - to).abs().max_element() > slack);
        let stale = !way.whole && tick.saturating_sub(way.made) > REPLAN;
        let airborne = airborne(tick, way, grounded);
        if self.spent.0 != tick {
            self.spent = (tick, 0);
        }
        let room = self.spent.1 < self.tick_budget;
        // (One under way that's after somewhere it no longer is: dropped.)
        if way.search.as_ref().is_some_and(|s| (s.asked - to).abs().max_element() > slack) {
            way.search = None;
        }
        let want = moved || stale || off || stuck;
        if !airborne && room && (way.search.is_some() || want) {
            let started = std::time::Instant::now();
            // (What it was at when it stuck, or was thrown off its way:
            // dearer this time.)
            if (stuck || off) && way.search.is_none() {
                way.fail(tick);
            }
            let dear = way.dear();
            let mut v = nav.view(&grid, p.size);
            // (No more than what's left of the tick's planning.)
            let deadline = started + std::time::Duration::from_micros(self.tick_budget.saturating_sub(self.spent.1).max(200));
            let mut search = way.search.take().unwrap_or_else(|| Box::new(Search::new(&mut v, &p, at, to, 1, BUDGET * way.wide.max(1)).avoiding(dear)));
            let before = search.looked();
            let done = search.run(&mut v, &p, Some(deadline));
            let took = started.elapsed().as_micros() as u64;
            if took > 3000 {
                warn!("way: a {} search took {:.1} ms ({} nodes)", c.kind, took as f32 / 1000.0, search.looked() - before);
            }
            self.looked += search.looked() - before;
            self.micros += took;
            self.spent.1 += took;
            match done {
                None => way.search = Some(search),
                Some(path) => {
                    self.searches += 1;
                    if waylog() {
                        let steps: Vec<String> = path.steps.iter().map(|(n, m)| format!("{:?}>{n}", m.kind)).collect();
                        info!("way: {} {} -> {to}: whole {}, looked {}, {}", c.kind, search.start, path.whole, path.looked, steps.join(" "));
                    }
                    // (It looked at all it may and not all there is: further
                    // next time. All there is, and no way: there's none.)
                    let ran_out = !path.whole && path.looked >= BUDGET * way.wide.max(1);
                    let wide = if ran_out { (way.wide.max(1) * 2).min(WIDEST) } else { 1 };
                    // (A digger that can't get there on its feet: through.)
                    let given_up = !path.whole && (!ran_out || way.wide.max(1) >= WIDEST);
                    let sealed = if given_up && !way.digs && def.dig.is_some() { tick + SEALED_FOR } else { way.sealed };
                    way.sealed = sealed;
                    // A way that doesn't get there goes no further than it
                    // could come back from: not down into a pit it can't
                    // jump out of (it waits at the edge, and looks again).
                    let mut steps = path.steps;
                    if !path.whole
                        && let Some(cut) = steps.iter().position(|(_, m)| m.d.y < 0 && -m.d.y > p.back_up())
                    {
                        steps.truncate(cut);
                    }
                    // (Cut short with nowhere to go, it keeps the way it has.)
                    if steps.is_empty() && !path.whole && way.path.len() > way.i {
                        way.made = tick;
                        way.goal = Some(to);
                        way.wide = wide;
                    } else {
*way = Way { goal: Some(to), start: search.start, whole: path.whole, wide, sealed, path: steps, made: tick, eighths: way.eighths, digs: way.digs, at, near: f32::MAX, since: tick, failed: std::mem::take(&mut way.failed), ..Way::default() };
                    }
                }
            }
        }
        way.dig = None;
        let mut s = Steer::default();
        // In a jump: keep going its way, the key held as long as the arc was.
        if tick < way.hold_until || (!grounded && way.flight != 0.0) {
            s.move_x = way.flight;
            s.hold = tick < way.hold_until;
            // (A leap to a hold: there, it reaches for it.)
            if let Some(&(n, m)) = way.path.get(way.i)
                && let Kind::Jump(j) = m.kind
                && p.jumps[j as usize].catch
                && (n - at).abs().max_element() <= 1
            {
                s.move_y = if n.y < at.y { -1.0 } else { 1.0 };
            }
            return Some(s);
        }
        let (n, m) = *way.path.get(way.i)?;
        let mut feet_at = |n: NodePos| {
            let floor = nav.view(&grid, p.size).stand(n);
            Vec2::new(node_feet(n).x, floor.unwrap_or(n.y * NODE) as f32)
        };
        let aim = feet_at(n);
        let toward = |d: f32| if d.abs() < 1.0 { 0.0 } else { d.signum() };
        // Holding on to something, off its feet (a wall, a ceiling, the wall
        // behind): any step from there but a jump is climbed.
        let held = k.loco.clinging().filter(|_| p.climb && !on_feet);
        // (Digging, it digs there (the dig system); a climber goes at it as
        // it climbs, the rest as they walk.)
        if m.kind == Kind::Dig {
            way.dig = Some(n);
            way.dig_down = m.d.y < 0;
            way.dig_feet = if m.d.y == 0 && (n.y - at.y).abs() <= ALONG_SLACK { Vec2::new(node_feet(n).x, feet.y) } else { node_feet(n) };
        }
        let kind = match m.kind {
            Kind::Walk | Kind::Drop if held.is_some() => Kind::Climb,
            // (A climber digging up, or holding on to something (a wall, a
            // ceiling), digs as it climbs; on its feet on the ground digging
            // along, it stands to the face.)
            Kind::Dig if p.climb && (m.d.y > 0 || !k.loco.grounded()) => Kind::Climb,
            k => k,
        };
        match kind {
            // (Coming to where it's to stop and jump from: no faster than it
            // can stop, or it runs on off a narrow step.)
            Kind::Walk | Kind::Drop
                if on_feet
                    && (aim.x - feet.x).abs() < BRAKE
                    && k.body.vel.x * (aim.x - feet.x) > 0.0
                    && k.body.vel.x.abs() > 0.4 * p.run
                    && way.path.get(way.i + 1).is_some_and(|(_, m)| matches!(m.kind, Kind::Jump(j) if !p.jumps[j as usize].run_up)) => {}
            // (Still on the lip it's to drop off: on over it.)
            Kind::Drop if on_feet && feet.y > aim.y + rough && (aim.x - feet.x).abs() < NODE as f32 => s.move_x = m.d.x.signum() as f32,
            Kind::Walk | Kind::Drop => s.move_x = toward(aim.x - feet.x),
            Kind::Jump(j) => {
                // At the take-off: jump, held as the recorded arc was.
                let from = feet_at(if way.i == 0 { way.start } else { way.path[way.i - 1].0 });
                let jump = &p.jumps[j as usize];
                // (From the middle of the take-off node, as its arc was
                // recorded: not its near edge.)
                let dir = m.d.x.signum() as f32;
                let past = (feet.x - from.x) * dir;
                let there = past.abs() <= NODE as f32 / 2.0 && (feet.y - from.y).abs() <= rough;
                let centred = past >= -0.75;
                // (And going its way, as it was: a standing jump not still
                // moving the other way, a running one at a run.)
                let going = k.body.vel.x * dir;
                // (On the wall behind it's at a run as soon as it steers;
                // off a wall it's thrown at one.)
                let ready = if jump.run_up && held.is_none_or(|h| h == Vec2::ZERO) { going > 0.8 * p.run } else { going > -8.0 };
                let ready = ready && way.flight == 0.0 && tick > way.landed + 2;
                if there && centred && ready && grounded {
                    if waylog() {
                        info!("way: jump from {from} to {n} (arc to {:?}, hold {:.2}, run-up {}), feet {:?} vel {:?}", jump.to, jump.hold, jump.run_up, feet.round(), k.body.vel.round());
                    }
                    s.jump = true;
                    s.hold = true;
                    way.flight = dir;
                    way.back_off = false;
                    way.hold_until = tick + (jump.hold * crate::world::TICK_HZ as f32).ceil() as u64 + 1;
                    s.move_x = way.flight;
                } else if there && centred && !jump.run_up {
                    // Stop first.
                } else if there && centred && held == Some(Vec2::ZERO) {
                    s.move_x = dir;
                } else if let Some(h) = held {
                    // (To where it leaps from, along what it holds.)
                    let d = from - feet;
                    s.move_x = if d.x.abs() < 0.75 { h.x } else { d.x.signum() };
                    s.move_y = if d.y.abs() < 0.75 { 0.0 } else { d.y.signum() };
                } else {
                    // Up to it; without the speed for a running one, back
                    // for a run at it (as far as there's room).
                    let walled = if dir > 0.0 { k.loco.contacts.wall_left } else { k.loco.contacts.wall_right };
                    if jump.run_up && past > -1.0 && !ready {
                        way.back_off = true;
                    } else if past < -RUN_UP || walled {
                        way.back_off = false;
                    }
                    s.move_x = if way.back_off { -dir } else if past < -0.75 { dir } else { -dir };
                }
            }
            Kind::Climb => {
                // (Toward the furthest of the next few steps the same way:
                // one step's a node, too near to steer by. Not past a turn:
                // that cut its corners.)
                let ahead = way.path[way.i..].iter().take(4).take_while(|(_, o)| matches!(o.kind, Kind::Climb | Kind::Dig) && o.d == m.d).last().map_or(aim, |(n, _)| feet_at(*n));
                s = climb(&grid.grid, k, held, on_feet, p.walls, p.bare > 0.0, ahead - feet);
                // (A leap of its own: a new press, and seen through.)
                if s.jump && way.flight == 0.0 && tick > way.landed + 2 {
                    way.flight = if s.move_x == 0.0 { f32::EPSILON } else { s.move_x };
                    way.hold_until = tick + LEAP_HELD;
                } else if s.jump {
                    s.jump = false;
                    s.hold = false;
                }
            }
            // Digging: at it (the dig system scrapes and spits), pressing
            // into it.
            Kind::Dig => {
                let d = node_feet(n) - feet;
                s.move_x = toward(d.x);
                // (Digging along: level, at its own height. Down: down to
                // the hole. Up is a climber's (`Kind::Climb`).)
                s.move_y = if m.d.y < 0 && d.y < -1.0 { -1.0 } else { 0.0 };
            }
            Kind::Fly | Kind::Swim => {
                let d = (node_feet(n) + Vec2::Y * k.body.half.y - k.body.pos).normalize_or_zero();
                s.move_x = d.x;
                s.move_y = d.y;
            }
        }
        Some(s)
    }
}

/// Off the ground, or a jump's key still held.
fn airborne(tick: u64, way: &Way, grounded: bool) -> bool {
    tick < way.hold_until || !grounded
}

/// A climber on its way `d` (cells, from its feet to where they go): what
/// it presses, by what it holds (`held`: none on its feet) and what's by
/// it to take hold of; `leaps`: it holds on to walls only; `hugs`: it keeps
/// to rock where it can (`MovementStats::hugs_rock`).
fn climb(grid: &WorldGrid, k: &Kinematics, held: Option<Vec2>, on_feet: bool, leaps: bool, hugs: bool, d: Vec2) -> Steer {
    use platypus_physics::Grid;
    let node = NODE as f32;
    let (x, y) = (if d.x.abs() < 0.75 { 0.0 } else { d.x.signum() }, if d.y.abs() < 0.75 { 0.0 } else { d.y.signum() });
    // A wall beside it, within a node (as the planner has it held there).
    let wall = |dir: f32| {
        (1..=NODE + 1).any(|i| {
            let x = (k.body.pos.x + dir * (k.body.half.x + i as f32 - 0.5)).floor() as i32;
            let (lo, hi) = ((k.body.pos.y - k.body.half.y + 0.5).floor() as i32, (k.body.pos.y + k.body.half.y - 0.5).floor() as i32);
            (lo..=hi).any(|y| grid.solid(x, y))
        })
    };
    let side = || if wall(1.0) { 1.0 } else if wall(-1.0) { -1.0 } else { 0.0 };
    let s = |move_x: f32, move_y: f32| Steer { move_x, move_y, ..Steer::default() };
    // Up, its head against something its way goes clear past: pressed to
    // the wall it's a cell or two off its line. Onto it, to the hair (one
    // that can't hold a ceiling: out from the wall round it, a leap).
    if held.is_some() && y > 0.0 && (leaps || d.x.abs() <= node + 1.0) && k.loco.contacts.ceiling {
        return if leaps { Steer { jump: true, hold: true, ..s(d.x.signum(), 1.0) } } else { s((d.x / 2.0).clamp(-1.0, 1.0), 1.0) };
    }
    match held {
        // On the wall behind: straight there, every way it likes.
        Some(h) if h == Vec2::ZERO => {
            let v = d.clamp_length_max(2.0) / 2.0;
            s(v.x, v.y)
        }
        // Under a ceiling: along it; down off it by a wall, or the wall
        // behind; with neither, it lets go.
        Some(h) if h.y > 0.0 => {
            if d.y > -node - 1.0 && x != 0.0 {
                // (The way may have it a little under the ceiling: along
                // all the same. Something hanging down in its way: down
                // round it.)
                let c = k.loco.contacts;
                let nub = x > 0.0 && c.wall_right || x < 0.0 && c.wall_left;
                s(x, if nub { -1.0 } else { y.max(0.0) })
            } else if d.y >= -0.75 {
                s(x, 1.0)
            } else if k.loco.backed {
                s(x, -1.0)
            } else {
                match side() {
                    0.0 => Steer { jump: true, ..s(x, 0.0) },
                    w => s(w, -1.0),
                }
            }
        }
        // On a wall: up and down it, pressed to it; over its lip, going
        // into it; off it, where the wall behind will hold.
        Some(h) => {
            // (One that holds walls only lets go of it steering away: up a
            // wall leaning out over it, pressed to it all the way.)
            // (One that hugs the rock stays on it for a step no wider than
            // a hand: up an uneven wall it was off and on at every bump.)
            if x == h.x || x == 0.0 || hugs && d.x.abs() <= node + 1.0 && y != 0.0 || leaps && y > 0.0 || d.x.abs() <= node && y != 0.0 && !k.loco.backed {
                s(h.x, if y != 0.0 { y } else if x != 0.0 { 1.0 } else { 0.0 })
            } else if k.loco.backed {
                s(x, y)
            } else {
                // (Away from it with nothing behind: up into the corner of
                // the ceiling it goes along.)
                s(x, if y < 0.0 { -1.0 } else { 1.0 })
            }
        }
        // On its feet, or in the air by it: up what's beside it (or
        // behind); nothing to take hold of but a ceiling: a leap at it.
        None if y > 0.0 => match side() {
            0.0 if on_feet && !k.loco.backed => Steer { jump: true, hold: true, ..s(x, 1.0) },
            0.0 => Steer { hold: !on_feet, ..s(x, 1.0) },
            w => Steer { hold: !on_feet, ..s(if d.x.abs() > node { x } else { w }, 1.0) },
        },
        // (Over a lip and down the face under it: back in to it, or it falls
        // past with nothing in its grip.)
        None if !on_feet && !k.loco.backed && d.x.abs() <= node && side() != 0.0 => s(side(), y),
        // (Down through a platform.)
        None => Steer { down: on_feet && y < 0.0, ..s(x, y) },
    }
}

/// Whether a body could walk straight there: no more than a step up or
/// down over the whole way, nothing in the way at its middle, ground under
/// it all along (no gap wider than a node). `opens`: it opens doors, and
/// one that's shut isn't in its way.
pub fn straight(world: &platypus_sim::World, from: Vec2, to: Vec2, half: Vec2, step: f32, dread: &platypus_nav::Dread, opens: bool) -> bool {
    if (to.y - from.y).abs() > step * 2.0 + 2.0 {
        return false;
    }
    let grid = ByDoors::new(world, opens);
    use platypus_physics::Grid;
    let n = ((to.x - from.x).abs() / 2.0).ceil() as i32;
    let (mut gap, mut last) = (0, None);
    let minds = *dread != [0.0; 3];
    (0..=n).all(|i| {
        let x = from.x + (to.x - from.x) * i as f32 / n.max(1) as f32;
        let y = from.y + (to.y - from.y) * i as f32 / n.max(1) as f32;
        let clear = !grid.solid(x as i32, (y + half.y) as i32);
        // (The floor there: no lip on the way higher than its step. The
        // whole way's rise says nothing of one: an orc pressed for good
        // against the last stair of a tower, six cells up.)
        let up = step as i32 + 2;
        let floor = (-(step as i32 + 3)..=up).rev().find(|d| grid.occupancy(x as i32, y as i32 + d) != platypus_physics::Occupancy::Empty).map(|d| y as i32 + d + 1);
        let lip = floor.zip(last).is_some_and(|(f, l)| (f - l) as f32 > step);
        last = floor.or(last);
        gap = if floor.is_some() { 0 } else { gap + 2 };
        // (Nor through what it minds: a pool, a fire, a bed of spikes.)
        clear && !lip && gap <= platypus_nav::NODE && !(minds && (-(step as i32 + 3)..=half.y as i32).any(|d| super::ahead::minded(world, dread, x as i32, y as i32 + d)))
    })
}

/// Plans and jumps logged (`PLATYPUS_WAYLOG`), for finding out why a
/// creature went the way it did.
fn waylog() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("PLATYPUS_WAYLOG").is_ok())
}

/// Cells a tick's digging (everyone's) may take, at most.
const DIG_CAP: u32 = 400;

/// A digger's face as its legs see it (a legged body, `legs.rs`): cells to
/// strike at (spread over what's in its way, nearest first), till when
/// it's digging; and where its claws struck since the last tick (the dig
/// takes what's round each strike: the cells go where the claw goes).
#[derive(Component, Default)]
pub struct DigFace {
    pub face: Vec<Vec2>,
    pub until: f32,
    pub strikes: Vec<Vec2>,
    /// Each digging leg's last stroke struck (its count).
    pub struck: [i64; 4],
}

/// Digging along, a way this many nodes up or down from its feet is dug at
/// its own height (and its step counts as reached in its column).
const ALONG_SLACK: i32 = 3;

/// A dug hole's room past the digger's body, all round (cells).
const ROOM_PAD: f32 = 5.0;

/// What digs: its kind, body and way; what it has going; its face (for its
/// legs, if it has them).
type Digging<'a> = (Entity, &'a Creature, &'a Kinematics, &'a Way, Option<&'a mut Digger>, Option<&'a mut DigFace>, Has<crate::creatures::body::legs::Legs>);

/// A claw's strike takes what's within this of its tip (cells).
const STRIKE: f32 = 4.5;
/// Digging owed past this (seconds) and the claws haven't struck it: the
/// nearest goes anyway (a dig never stalls on its animation).
const OWED_MOST: f32 = 0.6;

/// What a digger has going (the digging owed it, seconds; its next spit,
/// its next scratch).
#[derive(Component, Default)]
pub struct Digger {
    owed: f32,
    spit_at: f32,
    sound_at: f32,
}

/// Diggers at it (DESIGN §14.4): the cells in their way where they're
/// going (`Way::dig`), nearest first, each taking as long as the planner
/// counted it (`Digging::secs`: claws where they can, harder slower; acid
/// where they can't, and nothing inert). Claws throw a pinch of what they
/// scrape out, as what it crumbles into, scratching; acid is spat at the
/// face every so often, hissing (a few drops: the eating is the digger's,
/// so a face eats as fast sideways as down).
/// No more than `DIG_CAP` cells' worth of digging a tick.
#[allow(clippy::too_many_arguments)]
fn dig(
    mut commands: Commands,
    time: Res<Time>,
    mut sim: ResMut<SimWorld>,
    creatures: Res<Creatures>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut q: Query<Digging>,
) {
    const DT: f32 = 1.0 / crate::world::TICK_HZ as f32;
    let now = time.elapsed_secs();
    let mut cap = DIG_CAP as f32;
    for (e, c, k, way, digger, face, legged) in &mut q {
        let Some(_) = way.dig else {
            if let Some(mut f) = face
                && !f.face.is_empty()
            {
                f.face.clear();
                f.strikes.clear();
            }
            continue;
        };
        let Some(def) = creatures.get(&c.kind).and_then(|d| d.dig.clone()) else { continue };
        let Some(mut dg) = digger else {
            commands.entity(e).insert(Digger::default());
            continue;
        };
        // (A legged body digs with its legs: its face, for them.)
        let Some(mut face) = face.filter(|_| legged).or(None) else {
            if legged {
                commands.entity(e).insert(DigFace::default());
                continue;
            }
            dig_by_reach(&mut sim, k, way.dig_feet, way.dig_down, &def, &mut dg, &mut cap, now, &mut sounds);
            continue;
        };
        // (Only at the face: its body by the hole it's digging.)
        if !at_face(k, way.dig_feet) {
            continue;
        }
        let digging = def.digging();
        let solid = dig_room(&sim, k, way.dig_feet, &digging, way.dig_down);
        if solid.is_empty() || cap <= 0.0 {
            dg.owed = 0.0;
            face.face.clear();
            face.strikes.clear();
            continue;
        }
        dg.owed = (dg.owed + DT).min(solid[0].1.max(1.0));
        // Its face for its legs: what its claws can take, spread nearest to
        // furthest (each stroke at the next).
        let clawable: Vec<&Cut> = solid.iter().filter(|s| s.3).collect();
        face.face = (0..FACE_POINTS.min(clawable.len())).map(|j| mid(&clawable[j * clawable.len() / FACE_POINTS.min(clawable.len()).max(1)].0)).collect();
        face.until = now + 0.25;
        let mats = sim.world.materials().clone();
        let (mut scraped, mut eaten) = (None, None);
        let take = |sim: &mut SimWorld, at: platypus_sim::CellPos, secs: f32, owed: &mut f32, cap: &mut f32| -> bool {
            if *owed < secs || *cap < 1.0 || !sim.world.is_solid(at) {
                return false;
            }
            *owed -= secs;
            *cap -= 1.0;
            sim.world.set(at, platypus_sim::Cell::AIR);
            sim.world.note_broken(at);
            true
        };
        // Each strike takes what's round the claw's tip.
        for strike in std::mem::take(&mut face.strikes) {
            let mut near: Vec<&&Cut> = clawable.iter().filter(|s| mid(&s.0).distance(strike) <= STRIKE).collect();
            near.sort_by(|a, b| mid(&a.0).distance_squared(strike).total_cmp(&mid(&b.0).distance_squared(strike)));
            for &&&(at, secs, m, _) in &near {
                if take(&mut sim, at, secs, &mut dg.owed, &mut cap) {
                    scraped = scraped.or(Some((at, m)));
                } else if dg.owed < secs {
                    break;
                }
            }
        }
        // What claws can't take, acid eats (nearest first); and owed piling
        // up (strikes not keeping up), the nearest goes anyway.
        for &(at, secs, m, clawed) in &solid {
            if clawed && dg.owed < OWED_MOST {
                continue;
            }
            if take(&mut sim, at, secs, &mut dg.owed, &mut cap) {
                if clawed {
                    scraped = scraped.or(Some((at, m)));
                } else {
                    eaten = eaten.or(Some(at));
                }
            } else if dg.owed < secs || cap < 1.0 {
                break;
            }
        }
        dug(&mut sim, &mats, &def, &mut dg, now, scraped, eaten, &mut sounds);
    }
}

/// Its body by the hole it's digging (within its size and two nodes): a
/// digger doesn't dig what's out of its reach.
fn at_face(k: &Kinematics, feet: Vec2) -> bool {
    let middle = feet + Vec2::Y * k.body.half.y;
    (middle - k.body.pos).abs().cmple(k.body.half + Vec2::splat(NODE as f32 * 2.0)).all()
}

/// A cell in a digger's way: where, seconds to dig it, what it is, and
/// whether claws take it (else acid).
type Cut = (platypus_sim::CellPos, f32, platypus_sim::MaterialId, bool);

/// How many points of its face a legged digger strikes at in turn.
const FACE_POINTS: usize = 6;

fn mid(p: &platypus_sim::CellPos) -> Vec2 {
    Vec2::new(p.x as f32 + 0.5, p.y as f32 + 0.5)
}

/// Its room at the node: the cells in its way it can dig, nearest first. A
/// round hole a little bigger than it all round (`ROOM_PAD`), so it isn't
/// wedged against the face, the roof and the floor at once; nothing below
/// its feet unless the way goes down (not the floor it walks on).
fn dig_room(sim: &SimWorld, k: &Kinematics, feet: Vec2, digging: &platypus_nav::Digging, down: bool) -> Vec<Cut> {
    let (xc, yb) = (feet.x as i32, feet.y.round() as i32);
    let (rx, ry) = (k.body.half.x + ROOM_PAD, k.body.half.y + ROOM_PAD);
    let mid_y = yb as f32 + k.body.half.y;
    let bottom = if down { (mid_y - ry).floor() as i32 } else { yb };
    let mats = sim.world.materials();
    let mut solid: Vec<Cut> = Vec::new();
    for x in (xc as f32 - rx).floor() as i32..=(xc as f32 + rx).ceil() as i32 {
        for y in bottom..=(mid_y + ry).ceil() as i32 {
            let (dx, dy) = ((x as f32 + 0.5 - xc as f32) / rx, (y as f32 + 0.5 - mid_y) / ry);
            if dx * dx + dy * dy > 1.0 {
                continue;
            }
            let p = platypus_sim::CellPos::new(x, y);
            if let Some(cell) = sim.world.get(p)
                && sim.world.is_solid(p)
            {
                let ph = mats.phys(cell.material);
                if let Some(secs) = digging.secs(ph.dig_hardness(), ph.inert) {
                    let clawed = digging.claws > 0 && ph.dig_hardness() <= digging.claws;
                    solid.push((p, secs, cell.material, clawed));
                }
            }
        }
    }
    let me = k.body.pos;
    solid.sort_by(|a, b| mid(&a.0).distance_squared(me).total_cmp(&mid(&b.0).distance_squared(me)));
    solid
}

/// A body without legs digs as it reaches: the nearest cells, each as its
/// time comes.
#[allow(clippy::too_many_arguments)]
fn dig_by_reach(sim: &mut SimWorld, k: &Kinematics, feet: Vec2, down: bool, def: &crate::creatures::def::DigDef, dg: &mut Digger, cap: &mut f32, now: f32, sounds: &mut MessageWriter<crate::sound::PlaySound>) {
    const DT: f32 = 1.0 / crate::world::TICK_HZ as f32;
    if !at_face(k, feet) {
        return;
    }
    let solid = dig_room(sim, k, feet, &def.digging(), down);
    if solid.is_empty() || *cap <= 0.0 {
        dg.owed = 0.0;
        return;
    }
    dg.owed = (dg.owed + DT).min(solid[0].1.max(1.0));
    let (mut scraped, mut eaten) = (None, None);
    for &(at, secs, m, clawed) in &solid {
        if dg.owed < secs || *cap < 1.0 {
            break;
        }
        dg.owed -= secs;
        *cap -= 1.0;
        sim.world.set(at, platypus_sim::Cell::AIR);
        sim.world.note_broken(at);
        if clawed {
            scraped = scraped.or(Some((at, m)));
        } else {
            eaten = eaten.or(Some(at));
        }
    }
    let mats = sim.world.materials().clone();
    dug(sim, &mats, def, dg, now, scraped, eaten, sounds);
}

/// What digging shows: claws throw a pinch of what they scrape out (as what
/// it crumbles into), scratching; acid's spat at the face now and then,
/// hissing.
#[allow(clippy::too_many_arguments)]
fn dug(sim: &mut SimWorld, mats: &platypus_sim::MaterialTable, def: &crate::creatures::def::DigDef, dg: &mut Digger, now: f32, scraped: Option<(platypus_sim::CellPos, platypus_sim::MaterialId)>, eaten: Option<platypus_sim::CellPos>, sounds: &mut MessageWriter<crate::sound::PlaySound>) {
    if let Some((at, m)) = scraped
        && now >= dg.sound_at
    {
        dg.sound_at = now + 0.3;
        let from = mid(&at);
        // (What it scrapes falls as what it crumbles into, a pinch, tossed
        // gently: not hard enough to pelt the digger itself.)
        let ph = mats.phys(m);
        if ph.crumbles_into != platypus_sim::MaterialId::AIR {
            sim.world.splash([from.x, from.y], ph.crumbles_into, 2, 0.8);
        }
        let name = if ph.hardness >= 40 { "mine_stone" } else { "mine_dirt" };
        sounds.write(crate::sound::PlaySound::at(name, from).volume(0.6));
    }
    if let (Some(at), Some(acid)) = (eaten, &def.acid)
        && now >= dg.spit_at
        && let Some(m) = mats.id(&acid.material)
    {
        dg.spit_at = now + acid.every;
        let from = mid(&at);
        sim.world.splash([from.x, from.y], m, 3, 1.0);
        sounds.write(crate::sound::PlaySound::at("pour", from).volume(0.7));
    }
}

/// Chunks whose cells changed: their tiles made again when next needed
/// (no more often than every `REMAKE` ticks).
fn forget_changed(sim: Res<SimWorld>, mut ways: ResMut<Ways>) {
    let tick = sim.world.tick();
    let ways = &mut *ways;
    let mut gone = Vec::new();
    for c in sim.world.chunks() {
        if !c.nav_dirty() {
            continue;
        }
        let t = IVec2::new(c.pos.x, c.pos.y);
        if ways.remade.get(&t).is_some_and(|&at| tick < at + REMAKE) {
            continue;
        }
        gone.push(t);
        // (Round a wrapping world the tiles are kept where they were asked
        // for: the copies either side of the players' too.)
        if let Some(w) = sim.world.wraps() {
            let near = sim.world.near_chunk(c.pos).x;
            gone.extend([near - w / platypus_sim::CHUNK, near, near + w / platypus_sim::CHUNK].map(|x| IVec2::new(x, c.pos.y)).into_iter().filter(|&n| n != t));
        }
        ways.remade.insert(t, tick);
        c.clear_nav_dirty();
    }
    // (All at once: one pass over what's kept.)
    ways.nav.forget_all_of(&gone);
    ways.by_doors.forget_all_of(&gone);
}

/// Every way, drawn with the arena's overlays (walking white, jumps gold,
/// drops blue, climbing green, flying and swimming cyan).
fn draw(view: Res<crate::arena::ArenaView>, mut gizmos: Gizmos, q: Query<&Way>) {
    if !view.overlays {
        return;
    }
    for w in &q {
        let mut from: Option<Vec2> = None;
        for (i, (n, m)) in w.path.iter().enumerate() {
            let p = node_feet(*n) + Vec2::Y;
            if let Some(f) = from {
                let color = match m.kind {
                    Kind::Walk => Color::srgba(1.0, 1.0, 1.0, 0.6),
                    Kind::Jump(_) => Color::srgb(1.0, 0.8, 0.2),
                    Kind::Drop => Color::srgb(0.4, 0.6, 1.0),
                    Kind::Climb => Color::srgb(0.4, 1.0, 0.5),
                    Kind::Dig => Color::srgb(0.75, 0.5, 0.25),
                    Kind::Fly | Kind::Swim => Color::srgb(0.3, 0.9, 1.0),
                };
                let color = if i < w.i { color.with_alpha(0.25) } else { color };
                gizmos.line_2d(f, p, color);
            }
            from = Some(p);
        }
    }
}

#[cfg(test)]
#[path = "way_bench.rs"]
mod bench;
