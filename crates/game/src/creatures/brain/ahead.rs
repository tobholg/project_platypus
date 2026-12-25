//! Looking ahead: a hunter plays what it's about to press forward through
//! its own physics, over the cells as they are, for half a second (on to
//! its landing, if it's in the air by then), before it presses it. If that
//! ends badly (in lava, fire or acid as its kind minds them, a fall that
//! hurts, in the way of an arrow it's seen coming), it tries the other
//! things it could press the same way, and does the one that comes out
//! best, as near as may be to what it meant to do.
//!
//! On its feet the question is whether it may press this a moment more and
//! still stop in time (`BRIEF`), not where it'd be if it never let go: so it
//! goes right up to a brink, and stands there. A jump's played to its
//! landing, and once made for this, seen through to it.
//!
//! Only trouble makes it look further: with none, what it decided stands.
//! On open ground a glance at the next few cells is enough (`plain`), and
//! it looks every `LOOKS`th tick, not all of them at once. On a way (`way.rs`) the planner has kept it
//! out of what hurts, so there it looks out only for what's flying at it.
//!
//! What flies at it it may dodge (its `tactics`' `dodge`: the chance, each
//! shot; `react`: how long a shot's been in the air before it sees it): so
//! from close up none can.

use bevy::prelude::*;
use platypus_nav::{Dread, NavWorld, dreaded};
use platypus_physics::{Intent, MovementStats, move_and_collide};
use platypus_sim::CellPos;

use crate::creatures::{Kinematics, Team, WorldGrid};

const DT: f32 = 1.0 / crate::world::TICK_HZ as f32;

/// How far on is glanced at (cells): further than it goes before it could
/// look again and stop.
const GLANCE: f32 = 26.0;

/// Ticks looked ahead; in the air by then, on to its landing, this far.
const AHEAD: u32 = 30;
pub const LANDING: u32 = 84;
/// It looks every so many ticks.
pub const LOOKS: u32 = 4;
/// What it means to do, pressed this long before it's let go; what it could
/// do instead, this long (ticks).
const BRIEF: u32 = LOOKS + 2;
pub const INSTEAD: u32 = 10;
/// What it's in is looked at every so many ticks of a play.
const EVERY: u32 = 3;

/// What each thing that goes wrong is worth going out of its way for: a
/// look in what it won't go in, a node's worth of what it minds, being
/// hit, a fall that hurts (and each cell of it past safe), and each cell
/// off where it meant to be.
const MOLTEN: f32 = 60.0;
const MINDED: f32 = 5.0;
const STRUCK: f32 = 30.0;
const FALLEN: f32 = 15.0;
const ASTRAY: f32 = 0.1;
/// A jump, over staying on its feet.
const EFFORT: f32 = 2.5;

/// What to press for a while.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Press {
    pub move_x: f32,
    pub move_y: f32,
    pub down: bool,
    /// The jump key held so many ticks (0: not pressed).
    pub jump: u32,
}

impl Press {
    pub fn intent(&self, tick: u32) -> Intent {
        Intent { move_x: self.move_x, move_y: self.move_y, down: self.down, jump: tick < self.jump, ..Intent::default() }
    }
}

/// Something in the air that hurts: where, how fast, how it falls (cells/s²),
/// how long it's flown (s), whose.
#[derive(Clone, Copy, Debug)]
pub struct Flying {
    pub pos: Vec2,
    pub vel: Vec2,
    pub fall: f32,
    pub age: f32,
    pub by: Entity,
    pub team: Option<Team>,
}

impl Flying {
    /// Where it'll be in so many ticks.
    fn after(&self, ticks: u32) -> Vec2 {
        let t = ticks as f32 * DT;
        self.pos + self.vel * t - Vec2::Y * 0.5 * self.fall * t * t
    }

    /// Whether it's `tick`s old or more, and not its own or its side's.
    pub fn seen(&self, who: Entity, team: Option<Team>, react: f32) -> bool {
        self.age >= react && self.by != who && !matches!((self.team, team), (Some(a), Some(b)) if a.allied(b))
    }

    /// The same shot, whenever it's asked (its first tick).
    pub fn born(&self, tick: u64) -> u64 {
        tick.saturating_sub((self.age / DT).round() as u64)
    }
}

/// Everything in the air that hurts, this tick.
#[derive(Resource, Default)]
pub struct Threats(pub Vec<Flying>);

/// What's in the air, seen once for everyone.
pub fn look_out(mut threats: ResMut<Threats>, sim: Res<crate::world::SimWorld>, weapons: Option<Res<crate::combat::Weapons>>, arrows: Query<(&crate::archery::Arrow, &Transform)>, spells: Query<&crate::magic::Spell>, teams: Query<&Team>) {
    threats.0.clear();
    let g = weapons.as_ref().and_then(|w| w.arrow_def()).map_or(0.0, |a| a.gravity);
    threats.0.extend(arrows.iter().filter_map(|(a, tf)| {
        let pos = tf.translation.truncate();
        a.coming().map(|(by, team, age)| Flying { pos, vel: a.vel * a.slow, fall: g * sim.world.gravity(pos.y), age, by, team })
    }));
    threats.0.extend(spells.iter().filter_map(|s| {
        let (pos, vel) = s.flight();
        s.coming().map(|(by, age, fall)| Flying { pos, vel, fall: fall * sim.world.gravity(pos.y), age, by, team: teams.get(by).ok().copied() })
    }));
}

/// One creature looking ahead: as it is now, how it moves, what it minds,
/// how far it may fall unhurt (none: any height).
pub struct Ahead<'a> {
    pub world: &'a platypus_sim::World,
    pub k: &'a Kinematics,
    pub stats: &'a MovementStats,
    pub dread: Dread,
    pub safe: Option<f32>,
    /// At home on webs.
    pub webs: bool,
}

/// How a play came out.
#[derive(Clone, Copy, Debug, Default)]
pub struct Went {
    pub at: Vec2,
    /// What was wrong with it (0: nothing).
    pub bad: f32,
}

impl Ahead<'_> {
    /// How it minds what a body touches where it is (its box and the ring
    /// round it, as it's hurt: `World::exposure`). Only the ring's looked
    /// at: what gets into the box comes through it.
    fn minds(&self, b: &platypus_physics::Body) -> f32 {
        let grid = WorldGrid(self.world);
        let (lo, hi) = b.cells_at(b.pos);
        let mut harm = 0;
        for x in lo.x - 1..=hi.x + 1 {
            harm |= grid.harm(x, lo.y - 1) | grid.harm(x, lo.y) | grid.harm(x, hi.y + 1);
        }
        for y in lo.y..=hi.y {
            harm |= grid.harm(lo.x - 1, y) | grid.harm(hi.x + 1, y);
        }
        match dreaded(&self.dread, harm) {
            d if d.is_infinite() => MOLTEN,
            d => d * MINDED,
        }
    }

    /// Whether it's in something it minds now.
    pub fn in_it(&self) -> bool {
        self.dread != [0.0; 3] && self.minds(&self.k.body) > 0.0
    }

    /// On its feet, with nothing amiss as far as it could get before it
    /// looks again: no need to play it.
    pub fn plain(&self, wish: &Press) -> bool {
        let b = &self.k.body;
        let feet = b.pos - Vec2::Y * b.half.y;
        // (At a rush, as far as it takes to look again and stop.)
        let v = self.stats.run_speed;
        let stop = v * BRIEF as f32 * DT + v * v / (2.0 * self.stats.ground_decel.max(1.0)) + 4.0;
        let on = wish.move_x.signum() * (b.half.x + GLANCE.max(stop));
        self.k.loco.grounded() && wish.jump == 0 && !wish.down && super::way::straight(self.world, feet, feet + Vec2::X * on, b.half, b.step_height as f32, &self.dread, false)
    }

    /// How it goes, pressed for so many ticks and then let go (given up on
    /// once it's as bad as `most`).
    fn press(&self, p: &Press, ticks: u32, flying: &[Flying], most: f32) -> Went {
        let grid = WorldGrid(self.world);
        let (mut b, mut l) = (self.k.body, self.k.loco);
        let mut bad = 0.0;
        let mut top = b.pos.y;
        let mut struck = [false; 8];
        for i in 0..LANDING {
            l.backed = self.stats.cling && (platypus_nav::world::backed(self.world, b.pos) || self.webs && crate::creatures::stuck_in(self.world, &b));
            let intent = if i < ticks { p.intent(i) } else { Intent::default() };
            l.steer(self.stats, &intent, &mut b, DT);
            let c = move_and_collide(&grid, &mut b, DT);
            l.after_move(c);
            if self.dread != [0.0; 3] && i % EVERY == EVERY - 1 {
                bad += self.minds(&b);
            }
            for (f, struck) in flying.iter().zip(&mut struck) {
                // (Its point, a little ahead of it.)
                let tip = f.after(i + 1) + f.vel.normalize_or_zero() * 5.0;
                if !*struck && (tip - b.pos).abs().cmple(b.half + 3.0).all() {
                    *struck = true;
                    bad += STRUCK;
                }
            }
            let held = l.grounded() || l.clinging().is_some() || c.submerged > 0.5;
            top = if held {
                if let Some(safe) = self.safe.filter(|s| l.grounded() && top - b.pos.y > *s) {
                    bad += FALLEN + (top - b.pos.y - safe);
                }
                b.pos.y
            } else {
                top.max(b.pos.y)
            };
            if bad >= most {
                break;
            }
            // (Let go, and come to rest: that's where it stays.)
            let still = flying.is_empty() && i >= ticks && b.vel.length_squared() < 1.0;
            if held && (still || i + 1 >= AHEAD) {
                break;
            }
        }
        // (Still falling: further than it should.)
        if let Some(safe) = self.safe.filter(|s| top - b.pos.y > *s) {
            bad += FALLEN + (top - b.pos.y - safe);
        }
        Went { at: b.pos, bad }
    }

    /// What to press instead of `wish`, if that ends badly and something
    /// else ends better.
    pub fn instead(&self, wish: &Press, flying: &[Flying]) -> Option<Press> {
        // (Something coming at it: where it'll be when it's here.)
        let on_feet = |p: &Press, ticks: u32| match p.jump {
            _ if !flying.is_empty() => LANDING,
            0 if self.k.loco.grounded() || self.k.loco.clinging().is_some() => ticks,
            _ => LANDING,
        };
        let went = self.press(wish, on_feet(wish, BRIEF), flying, f32::MAX);
        if went.bad <= 0.0 {
            return None;
        }
        let up = |x: f32, jump: u32| Press { move_x: x, jump, ..Press::default() };
        let go = |x: f32, y: f32| Press { move_x: x, move_y: y, ..Press::default() };
        let mut tries = vec![up(0.0, 0), up(-1.0, 0), up(1.0, 0), up(0.0, 20), up(-1.0, 20), up(1.0, 20), up(-1.0, 4), up(1.0, 4), up(0.0, 4)];
        if self.stats.cling || self.stats.climb_walls {
            tries.extend([go(0.0, 1.0), go(0.0, -1.0), go(-1.0, 1.0), go(1.0, 1.0), go(-1.0, -1.0), go(1.0, -1.0)]);
        }
        // (Standing still first: nothing wrong with that, and that's that;
        // all of them's fifteen plays.)
        let mut best: Option<(Press, f32)> = None;
        for p in tries {
            let most = best.map_or(went.bad, |(_, c)| c.min(went.bad));
            let effort = if p.jump > 0 { EFFORT } else { 0.0 };
            let w = self.press(&p, on_feet(&p, INSTEAD), flying, most - effort);
            let cost = w.bad + w.at.distance(went.at) * ASTRAY + effort;
            if w.bad < went.bad && best.is_none_or(|(_, c)| cost < c) {
                best = Some((p, cost));
            }
            if w.bad <= 0.0 && p == Press::default() {
                break;
            }
        }
        best.map(|(p, _)| p)
    }
}

/// Whether something a body minds touching is at this cell.
pub fn minded(world: &platypus_sim::World, dread: &Dread, x: i32, y: i32) -> bool {
    world.get(CellPos::new(x, y)).is_some_and(|c| dreaded(dread, platypus_nav::world::harm_of(world, x, y, c)) > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creatures::def::Creatures;
    use platypus_physics::{Body, Locomotion};
    use platypus_sim::{CHUNK, Cell, Chunk, ChunkPos, MaterialTable, World};
    use std::sync::Arc;

    const FLOOR: i32 = 40;

    /// A stone floor, and a pool of something in it from 200 to 260.
    fn ground(pool: Option<&str>) -> World {
        let m = Arc::new(MaterialTable::from_ron(include_str!("../../../../../assets/data/materials.ron")).unwrap());
        let mut w = World::new(1, m.clone());
        for cy in 0..6 {
            for cx in 0..8 {
                w.insert_chunk(Chunk::filled(ChunkPos::new(cx, cy), Cell::AIR));
            }
        }
        for x in 0..8 * CHUNK {
            for y in 0..FLOOR {
                let of = pool.filter(|_| (200..260).contains(&x) && y >= FLOOR - 8).unwrap_or("stone");
                w.set(CellPos::new(x, y), Cell::new(m.expect_id(of), 0));
            }
        }
        w
    }

    /// One of a kind standing at `x`, and its physics carried on by hand.
    struct One {
        k: Kinematics,
        stats: MovementStats,
        dread: Dread,
        safe: Option<f32>,
    }

    impl One {
        fn new(world: &World, kind: &str, x: f32) -> One {
            let def = Creatures::load_for_tests().get(kind).unwrap().clone();
            let size = Vec2::new(def.size.0, def.size.1);
            let mut body = Body::new(Vec2::new(x, FLOOR as f32 + size.y * 0.5 + 0.01), size);
            body.step_height = def.movement.step_height;
            let mut one = One { k: Kinematics { body, loco: Locomotion::default(), prev_pos: body.pos }, stats: crate::tempo::Tempo::load_for_tests().apply(&def.movement, false), dread: def.dread(), safe: def.fall_damage.map(|f| f.safe_height) };
            for _ in 0..10 {
                one.step(world, &Intent::default());
            }
            one
        }
        fn step(&mut self, world: &World, i: &Intent) {
            self.k.loco.steer(&self.stats, i, &mut self.k.body, DT);
            let c = move_and_collide(&WorldGrid(world), &mut self.k.body, DT);
            self.k.loco.after_move(c);
        }
        fn ahead<'a>(&'a self, world: &'a World) -> Ahead<'a> {
            Ahead { world, k: &self.k, stats: &self.stats, dread: self.dread, safe: self.safe, webs: false }
        }
    }

    /// Told to walk into the pool for four seconds, looking ahead: how far
    /// it got, and whether it was ever in it.
    fn walked(kind: &str, pool: Option<&str>) -> (f32, bool) {
        let w = ground(pool);
        let mut one = One::new(&w, kind, 100.0);
        let (mut instead, mut burnt): (Option<(Press, u32)>, bool) = (None, false);
        for t in 0..240 {
            let was = instead.is_some();
            let wish = Press { move_x: 1.0, ..Press::default() };
            let on = instead.filter(|(p, since)| t - since < INSTEAD || p.jump > 0 && !one.k.loco.grounded());
            instead = on.or_else(|| ((was || t % LOOKS == 0) && !one.ahead(&w).plain(&wish)).then(|| one.ahead(&w).instead(&wish, &[]).map(|p| (p, t))).flatten());
            let i = instead.map_or(wish.intent(0), |(p, since)| p.intent(t - since));
            one.step(&w, &i);
            burnt |= one.ahead(&w).in_it();
        }
        (one.k.body.pos.x + one.k.body.half.x, burnt)
    }

    #[test]
    fn it_stops_at_the_brink_of_what_it_minds() {
        for kind in ["skeleton", "spider", "spiderling", "orc"] {
            let (at, burnt) = walked(kind, Some("lava"));
            assert!(!burnt, "a {kind} walked into the lava");
            // (Right up to it, not from half a second off.)
            assert!((180.0..=202.0).contains(&at), "a {kind} stopped at {at}, the pool's at 200");
            assert!(walked(kind, None).0 > 300.0, "a {kind} on a bare floor walks on");
        }
        // Its own acid doesn't stop a spider; it does an orc.
        assert!(walked("spider", Some("acid")).0 > 202.0);
        assert!(walked("orc", Some("acid")).0 <= 202.0);
        // A zombie doesn't look.
        assert!(walked("zombie", Some("lava")).0 > 202.0);
    }

    /// Shot at from `off` cells away, level, as it stands: whether it's hit,
    /// seeing the shot `react` s after it's loosed.
    fn hit(kind: &str, off: f32, speed: f32, react: f32) -> bool {
        let w = ground(None);
        let mut one = One::new(&w, kind, 100.0);
        let fly = off / speed;
        let mut f = Flying { pos: one.k.body.pos + Vec2::X * off, vel: Vec2::new(-speed, 0.5 * 470.0 * fly), fall: 470.0, age: 0.0, by: Entity::PLACEHOLDER, team: None };
        let mut instead: Option<(Press, u32)> = None;
        for t in 0..120 {
            if f.age >= react && instead.is_none() {
                instead = one.ahead(&w).instead(&Press::default(), &[f]).map(|p| (p, t));
            }
            let i = instead.map_or(Intent::default(), |(p, since)| p.intent(t - since));
            one.step(&w, &i);
            (f.pos, f.age) = (f.after(1), f.age + DT);
            f.vel.y -= f.fall * DT;
            // (Every cell of the way: it goes ten a tick, and a spiderling's
            // not much longer.)
            let tip = f.pos + f.vel.normalize_or_zero() * 6.0;
            if (0..12).any(|i| (tip - f.vel * DT * i as f32 / 12.0 - one.k.body.pos).abs().cmple(one.k.body.half).all()) {
                return true;
            }
        }
        false
    }

    #[test]
    fn it_dodges_a_shot_it_has_time_to_and_not_one_from_close_up() {
        for kind in ["skeleton", "spider", "spiderling", "orc"] {
            assert!(hit(kind, 220.0, 400.0, 9.0), "not looking, a {kind} is hit");
            assert!(!hit(kind, 220.0, 400.0, 0.18), "a {kind} dodges from 220 off");
            assert!(hit(kind, 70.0, 600.0, 0.18), "a {kind} can't from 70 off");
        }
    }

    /// What it costs (µs): looking ahead with nothing wrong, and in trouble.
    #[test]
    #[ignore = "a measurement"]
    fn what_looking_ahead_costs() {
        let w = ground(Some("lava"));
        for kind in ["skeleton", "spider"] {
            for (what, x) in [("nothing wrong", 60.0), ("at the brink", 178.0)] {
                let one = One::new(&w, kind, x);
                let wish = Press { move_x: 1.0, ..Press::default() };
                let started = std::time::Instant::now();
                let some = (0..2000).filter(|_| one.ahead(&w).instead(std::hint::black_box(&wish), &[]).is_some()).count();
                let took = started.elapsed().as_secs_f64() * 1e6 / 2000.0;
                let started = std::time::Instant::now();
                let plain = (0..2000).filter(|_| one.ahead(&w).plain(std::hint::black_box(&wish))).count();
                println!("ahead: a {kind}, {what}: {took:.1} µs ({some} of 2000 changed), a glance {:.1} µs ({plain} plain)", started.elapsed().as_secs_f64() * 1e6 / 2000.0);
            }
        }
    }
}
