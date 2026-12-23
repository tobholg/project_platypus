//! `wits`: does a hunter look where it's going? Small grounds on the flat
//! arena's floor, one at a time (`PLATYPUS_WORLD=arena PLATYPUS_ARENA=flat`),
//! `PLATYPUS_KIND` (a skeleton) put down already hunting, both it and the
//! player healed every tick; a line each (there or not, what it was hurt)
//! and a tally by ground at the end of each round:
//!
//! - `lava`, `acid`, `spikes`: a strip 24 across between them, to jump.
//! - `moat`: lava 90 across, a stone walk up over it.
//! - `island`: both on a floor 120 wide, lava at either end, 8 s.
//! - `arrows`: arrows shot at it, where it'll be, as it runs at the player
//!   from 480 off, till it's 150 off; how many hit.
//! - `runner`: the player runs to and fro, 10 s; what it does to them.
//!
//! `PLATYPUS_WITS`: only these (comma between). `PLATYPUS_SHOT`: how fast
//! the arrows go (400 cells/s; a bow's 280–740, by how far it's drawn).

use super::*;
use crate::creatures::brain::{hunter::Hunter, senses::Alert};
use crate::creatures::{Creature, Health};
use platypus_sim::Cell;

#[derive(Component)]
pub(super) struct Tried;

const GROUNDS: [&str; 7] = ["lava", "acid", "spikes", "moat", "island", "arrows", "runner"];
/// The middle of it, and how far out it's made level again (cells).
const MID: i32 = 1000;
const WIDE: i32 = 260;

#[derive(Default)]
pub(super) struct Run {
    n: usize,
    /// (0: to lay, 1: laid, 2: under way.)
    phase: u8,
    since: f32,
    /// What it's been hurt, and how often; what the player has.
    hurt: f32,
    hits: u32,
    dealt: f32,
    shot: u32,
    /// When it came within 150 (`arrows`: no more are shot).
    near: Option<f32>,
    /// Where it was and what it was at when it was first hurt.
    first: String,
    there: Option<f32>,
    /// By ground: goes, got there, hurt, hits, dealt.
    tally: std::collections::BTreeMap<&'static str, (u32, u32, f32, u32, f32)>,
}

/// The ground laid: level, bare, and what this one has.
fn lay(sim: &mut SimWorld, ground: &str) {
    let floor = platypus_worldgen::arena::FLOOR;
    let id = |n: &str| sim.world.materials().expect_id(n);
    let (stone, lava, acid, spikes) = (id("stone"), id("lava"), id("acid"), id("spikes"));
    let mut put = |x0: i32, x1: i32, y0: i32, y1: i32, cell: Cell| {
        for x in x0..x1 {
            for y in y0..y1 {
                sim.world.set(CellPos::new(x, y), cell);
            }
        }
    };
    let rock = Cell::new(stone, 0);
    put(MID - WIDE, MID + WIDE, floor - 24, floor, rock);
    put(MID - WIDE, MID + WIDE, floor, floor + 130, Cell::AIR);
    let mut pool = |x0: i32, x1: i32, m| {
        put(x0, x1, floor - 12, floor - 1, Cell::new(m, 0));
        put(x0, x1, floor - 1, floor, Cell::AIR);
    };
    match ground {
        "lava" => pool(MID - 12, MID + 12, lava),
        "acid" => pool(MID - 12, MID + 12, acid),
        "moat" => {
            pool(MID - 45, MID + 45, lava);
            put(MID - 75, MID - 50, floor, floor + 18, rock);
            put(MID - 50, MID + 50, floor + 30, floor + 36, rock);
            put(MID + 50, MID + 75, floor, floor + 18, rock);
        }
        "island" => {
            pool(MID - 120, MID - 60, lava);
            pool(MID + 60, MID + 120, lava);
        }
        "spikes" => put(MID - 12, MID + 12, floor, floor + 3, Cell::new(spikes, 0)),
        _ => {}
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn wits_script(
    mut commands: Commands,
    s: Res<Scenario>,
    mut sim: ResMut<SimWorld>,
    weapons: Option<Res<crate::combat::Weapons>>,
    mut player: Query<(Entity, &mut Kinematics, &mut Health, Option<&crate::creatures::Team>), With<LocalPlayer>>,
    others: Query<Entity, (With<Creature>, Without<LocalPlayer>, Without<Tried>)>,
    mut tried: Query<(Entity, &Kinematics, &mut Health, Option<&crate::creatures::moves::Moves>, &crate::creatures::brain::way::Way), (With<Tried>, Without<LocalPlayer>)>,
    mut r: Local<Run>,
) {
    if s.name != "wits" {
        return;
    }
    let (Ok((me, mut pk, mut mine, team)), Some(weapons)) = (player.single_mut(), weapons) else { return };
    for e in &others {
        commands.entity(e).try_despawn();
    }
    let kind = std::env::var("PLATYPUS_KIND").unwrap_or_else(|_| "skeleton".into());
    let only = std::env::var("PLATYPUS_WITS").unwrap_or_default();
    let grounds: Vec<&'static str> = GROUNDS.into_iter().filter(|g| only.is_empty() || only.split(',').any(|o| o == *g)).collect();
    let t = s.elapsed;
    if t < 1.0 || grounds.is_empty() {
        return;
    }
    let ground = grounds[r.n % grounds.len()];
    let fl = platypus_worldgen::arena::FLOOR as f32;
    let you = |ground: &str, since: f32| {
        Vec2::new(
            MID as f32
                + match ground {
                    // (Up and down 60 cells at 100 a second.)
                    "runner" => 60.0 - (since * 100.0 % 240.0 - 120.0).abs(),
                    "island" => -8.0,
                    "arrows" => 240.0,
                    _ => 100.0,
                },
            fl + 14.5,
        )
    };
    let hold = |pk: &mut Kinematics, at: Vec2| {
        pk.prev_pos = pk.body.pos;
        pk.body.vel = Vec2::new(((at.x - pk.body.pos.x) * 60.0).clamp(-100.0, 100.0), 0.0);
        pk.body.pos = at;
    };
    // (Healed: what it was hurt since last looked at.)
    let took = (mine.max - mine.hp).max(0.0);
    mine.hp = mine.max;
    if r.phase < 2 {
        hold(&mut pk, you(ground, 0.0));
        if r.phase == 0 {
            for (e, ..) in &tried {
                commands.entity(e).try_despawn();
            }
            lay(&mut sim, ground);
            (r.phase, r.since) = (1, t);
        } else if t > r.since + 0.5 {
            let aware = pk.body.pos;
            // (Not quite the same place each round.)
            let round = (r.n / grounds.len()) as f32;
            let at = Vec2::new(MID as f32 + match ground {
                "island" => 35.0,
                "arrows" => -230.0,
                _ => -100.0,
            } - round % 3.0 * 3.0, fl + 14.0);
            crate::creatures::def::spawn_creature(&mut commands, &kind, at, move |e| {
                e.insert((Tried, Alert::hunting(aware)));
                if let Some(mut h) = e.get_mut::<Hunter>() {
                    (h.aggro, h.leash) = (4000.0, 0.0);
                }
            });
            *r = Run { n: r.n, phase: 2, since: t, tally: std::mem::take(&mut r.tally), ..Run::default() };
        }
        return;
    }
    let since = t - r.since;
    hold(&mut pk, you(ground, since));
    r.dealt += took;
    let mut gone = true;
    if let Ok((_, k, mut h, moves, way)) = tried.single_mut() {
        gone = false;
        let hurt = (h.max - h.hp).max(0.0);
        r.hurt += hurt;
        if hurt > 0.0 && r.first.is_empty() {
            r.first = format!(", first at ({:.0}, {:.0}) going {:.0} at {since:.1} s ({}{:?} {:?} {:?})", k.body.pos.x - MID as f32, k.body.pos.y - k.body.half.y - fl, k.body.vel, if moves.is_some_and(|m| m.busy()) { "a move, " } else { "" }, k.loco.state, k.loco.clinging(), way.step());
        }
        r.hits += (hurt > 2.0) as u32;
        h.hp = h.max;
        let d = k.body.pos - pk.body.pos;
        if r.near.is_none() && d.x.abs() < 150.0 {
            r.near = Some(since);
        }
        if r.there.is_none() && d.x.abs() < 50.0 && d.y.abs() < 24.0 {
            r.there = Some(since);
        }
        if ground == "arrows" && d.x.abs() > 150.0 && since > 0.3 + r.shot as f32 * 0.5 {
            r.shot += 1;
            let from = pk.body.pos + Vec2::new(-10.0, 4.0);
            let speed = std::env::var("PLATYPUS_SHOT").ok().and_then(|v| v.parse().ok()).unwrap_or(400.0);
            let fly = (k.body.pos - from).length() / speed;
            let g = weapons.arrow_def().map_or(0.0, |a| a.gravity);
            let to = k.body.pos + Vec2::X * k.body.vel.x * fly + Vec2::Y * 0.5 * g * fly * fly;
            crate::archery::spawn_arrow(&mut commands, &weapons, from, (to - from).normalize_or_zero() * speed, me, team.copied(), (8.0, false), 60.0, 0.05);
        }
    }
    let over = match ground {
        "arrows" => since > 8.0 || r.near.is_some_and(|at| since > at + 0.6),
        "runner" => since > 10.0,
        "island" => since > 8.0,
        _ => r.there.is_some_and(|at| since > at + 0.7) || since > 10.0,
    };
    if over || gone && since > 1.0 {
        let there = r.there;
        let v = r.tally.get(ground).copied().unwrap_or_default();
        let now = (v.0 + 1, v.1 + there.is_some() as u32, v.2 + r.hurt, v.3 + r.hits, v.4 + r.dealt);
        r.tally.insert(ground, now);
        info!("wits: {kind} {ground}: {}, hurt {:.0} ({} hits{}), dealt {:.0}{}{}", there.map_or("NOT THERE".into(), |at| format!("there in {at:.1} s")), r.hurt, r.hits, if r.shot > 0 { format!(" of {}", r.shot) } else { String::new() }, r.dealt, if gone { ", GONE" } else { "" }, r.first);
        r.n += 1;
        r.phase = 0;
        if r.n.is_multiple_of(grounds.len()) {
            let all: Vec<String> = r.tally.iter().map(|(g, v)| format!("{g} {}/{} hurt {:.0} ({} hits) dealt {:.0}", v.1, v.0, v.2 / v.0 as f32, v.3, v.4 / v.0 as f32)).collect();
            info!("wits: {kind} so far (each go): {}", all.join("; "));
        }
    }
}
