//! `spar`: how a hunter fights up close. `PLATYPUS_KIND` (a spider) and the
//! player on the flat arena's floor (`PLATYPUS_WORLD=arena
//! PLATYPUS_ARENA=flat`: no wall behind to climb), 10 s a go, the player
//! healed every tick and left standing, knocked about as it comes:
//!
//! - `open`: 140 off on open floor.
//! - `top`: the player put down on its back.
//! - `lair`: a lair's keeper, its lair 300 off, the player 60 from it.
//! - `shelf`: the player on a rock shelf 40 up, a drop either side.
//! - `runner`: the player running to and fro over 360 cells as fast as it
//!   can (143 cells/s).
//!
//! A line each: when its first blow landed, how many, what they did; how
//! long it was beside the player (within 50) and the longest it was there
//! doing nothing; how long it backed off; how it came in (from 100 off to
//! its blow, how long, and how much of that it stood still). A tally each
//! round. `PLATYPUS_SPAR`: only these (comma between).

use super::*;
use crate::creatures::brain::{hunter::Hunter, senses::Alert};
use crate::creatures::{Creature, Health};
use platypus_sim::Cell;

#[derive(Component)]
pub(super) struct Sparring;

const GROUNDS: [&str; 5] = ["open", "top", "lair", "shelf", "runner"];
const MID: i32 = 1000;
const WIDE: i32 = 300;
/// Each go (s); beside it (cells).
const GO: f32 = 10.0;
const BESIDE: f32 = 50.0;

/// What a go came to.
#[derive(Default, Clone, Copy)]
struct Sums {
    first: f32,
    blows: f32,
    dealt: f32,
    beside: f32,
    idle: f32,
    back: f32,
    coming: f32,
    stood: f32,
    came: f32,
    goes: f32,
}

#[derive(Default)]
pub(super) struct Run {
    n: usize,
    /// (0: to lay, 1: laid, 2: under way.)
    phase: u8,
    since: f32,
    last: f32,
    now: Sums,
    /// Beside the player with nothing under way, since.
    idling: f32,
    /// Coming in, since; how much of it standing.
    inward: Option<(f32, f32)>,
    /// Each move it started: when, what, from how far.
    moves: Vec<String>,
    doing: Option<String>,
    tally: std::collections::BTreeMap<&'static str, Sums>,
}

fn lay(sim: &mut SimWorld, ground: &str) {
    let floor = platypus_worldgen::arena::FLOOR;
    let rock = Cell::new(sim.world.materials().expect_id("stone"), 0);
    let mut put = |x0: i32, x1: i32, y0: i32, y1: i32, cell: Cell| {
        for x in x0..x1 {
            for y in y0..y1 {
                sim.world.set(CellPos::new(x, y), cell);
            }
        }
    };
    put(MID - WIDE, MID + WIDE, floor - 24, floor, rock);
    put(MID - WIDE, MID + WIDE, floor, floor + 150, Cell::AIR);
    if ground == "shelf" {
        put(MID + 60, MID + 140, floor, floor + 40, rock);
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn spar_script(
    mut commands: Commands,
    s: Res<Scenario>,
    mut sim: ResMut<SimWorld>,
    book: Res<crate::creatures::moves::MoveBook>,
    mut hits: MessageReader<crate::combat::Hit>,
    mut day: ResMut<crate::light::Daylight>,
    mut player: Query<(Entity, &mut Kinematics, &mut Health), With<LocalPlayer>>,
    others: Query<Entity, (With<Creature>, Without<LocalPlayer>, Without<Sparring>)>,
    mut tried: Query<(Entity, &Kinematics, &mut Health, &crate::creatures::moves::Moves), (With<Sparring>, Without<LocalPlayer>)>,
    mut r: Local<Run>,
) {
    if s.name != "spar" {
        return;
    }
    let Ok((me, mut pk, mut mine)) = player.single_mut() else { return };
    for e in &others {
        commands.entity(e).try_despawn();
    }
    let kind = std::env::var("PLATYPUS_KIND").unwrap_or_else(|_| "spider".into());
    let only = std::env::var("PLATYPUS_SPAR").unwrap_or_default();
    let grounds: Vec<&'static str> = GROUNDS.into_iter().filter(|g| only.is_empty() || only.split(',').any(|o| o == *g)).collect();
    let t = s.elapsed;
    day.skipped = (day.skipped + 23.0 - day.time * 24.0).rem_euclid(24.0);
    if t < 1.0 || grounds.is_empty() {
        return;
    }
    let ground = grounds[r.n % grounds.len()];
    let round = (r.n / grounds.len()) as f32;
    let fl = platypus_worldgen::arena::FLOOR as f32;
    let runs = |since: f32| Vec2::new(MID as f32 + 180.0 - ((since * 143.0 + 180.0) % 720.0 - 360.0).abs(), fl + 14.5);
    let (you, it) = match ground {
        "top" => (Vec2::new(MID as f32, fl + 18.0 + 15.0), Vec2::new(MID as f32, fl)),
        "lair" => (Vec2::new(MID as f32 + 30.0, fl + 14.5), Vec2::new(MID as f32 - 30.0, fl)),
        "shelf" => (Vec2::new(MID as f32 + 100.0, fl + 40.0 + 14.5), Vec2::new(MID as f32 - 40.0, fl)),
        "runner" => (runs(0.0), Vec2::new(MID as f32 - 100.0, fl)),
        _ => (Vec2::new(MID as f32 + 70.0, fl + 14.5), Vec2::new(MID as f32 - 70.0 - round % 3.0 * 4.0, fl)),
    };
    let took = (mine.max - mine.hp).max(0.0);
    mine.hp = mine.max;
    if r.phase < 2 {
        (pk.body.pos, pk.prev_pos, pk.body.vel) = (you, you, Vec2::ZERO);
        if r.phase == 0 {
            for (e, ..) in &tried {
                commands.entity(e).try_despawn();
            }
            lay(&mut sim, ground);
            (r.phase, r.since) = (1, t);
        } else if t > r.since + 0.4 {
            crate::creatures::def::spawn_creature(&mut commands, &kind, it, move |e| {
                e.insert((Sparring, Alert::spotted(you)));
                if let Some(mut k) = e.get_mut::<Kinematics>() {
                    k.loco.facing = (you.x - it.x + 0.1).signum();
                }
                if ground == "lair" {
                    e.insert(crate::clock::Keeps((MID + 30 - 300, fl as i32)));
                } else if let Some(mut h) = e.get_mut::<Hunter>() {
                    h.leash = 0.0;
                }
            });
            *r = Run { n: r.n, phase: 2, since: t, last: t, tally: std::mem::take(&mut r.tally), ..Run::default() };
            hits.clear();
        }
        return;
    }
    let (since, dt) = (t - r.since, t - r.last);
    r.last = t;
    if ground == "runner" {
        let at = runs(since);
        let k = &mut *pk;
        k.prev_pos = k.body.pos;
        k.body.vel = Vec2::new(((at.x - k.body.pos.x) * 60.0).clamp(-143.0, 143.0), 0.0);
        k.body.pos = at;
    }
    r.now.dealt += took;
    let landed = hits.read().filter(|h| h.target == me && h.by.is_some_and(|b| tried.contains(b))).count() as f32;
    if let Ok((_, k, mut h, moves)) = tried.single_mut() {
        h.hp = h.max;
        let doing = moves.doing(&book).map(|d| d.0.to_string());
        if doing != r.doing {
            if let Some(m) = &doing {
                let off = pk.body.pos.distance(k.body.pos);
                r.moves.push(format!("{since:.1} {} {off:.0}", m.trim_start_matches(&format!("{kind}_"))));
            }
            r.doing = doing.clone();
        }
        let to = pk.body.pos - k.body.pos;
        let d = to.length();
        let went = (k.body.pos - k.prev_pos) * 60.0;
        let (near, busy) = (d < BESIDE, doing.is_some());
        r.now.beside += if near { dt } else { 0.0 };
        r.idling = if near && !busy { r.idling + dt } else { 0.0 };
        r.now.idle = r.now.idle.max(r.idling);
        r.now.back += if !busy && went.dot(to.normalize_or_zero()) < -30.0 { dt } else { 0.0 };
        if d > 100.0 {
            r.inward = Some((t, 0.0));
        } else if let Some(i) = &mut r.inward
            && went.length() < 25.0
        {
            i.1 += dt;
        }
        if landed > 0.0 {
            if r.now.blows == 0.0 {
                r.now.first = since;
            }
            r.now.blows += landed;
            if let Some((at, stood)) = r.inward.take() {
                r.now.coming += t - at;
                r.now.stood += stood;
                r.now.came += 1.0;
            }
        }
    }
    if since > GO {
        let mut v = r.now;
        v.goes = 1.0;
        if v.blows == 0.0 {
            v.first = GO;
        }
        let line = |v: &Sums| {
            let (g, c) = (v.goes, v.came.max(1.0));
            format!("first {:.1} s, {:.1} blows, dealt {:.0}, beside {:.1} s, idle there {:.1} s at most, backing off {:.1} s, came in {:.1} times: {:.2} s from 100 off, {:.2} standing", v.first / g, v.blows / g, v.dealt / g, v.beside / g, v.idle / g, v.back / g, v.came / g, v.coming / c, v.stood / c)
        };
        info!("spar: {kind} {ground}: {}; {}", line(&v), r.moves.join(", "));
        let a = r.tally.entry(ground).or_default();
        *a = Sums { first: a.first + v.first, blows: a.blows + v.blows, dealt: a.dealt + v.dealt, beside: a.beside + v.beside, idle: a.idle + v.idle, back: a.back + v.back, coming: a.coming + v.coming, stood: a.stood + v.stood, came: a.came + v.came, goes: a.goes + 1.0 };
        r.n += 1;
        r.phase = 0;
        if r.n.is_multiple_of(grounds.len()) {
            for (g, v) in &r.tally {
                info!("spar: {kind} so far, {g}: {}", line(v));
            }
        }
    }
}
