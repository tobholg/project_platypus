//! The follower (`way.rs`) against real ground, without the game round it:
//! the generator's own caves, held still, a body steered through them by
//! `Ways::steer`, the locomotion and the collisions a tick at a time, as
//! fast as they'll go. A route is one the planner finds whole, so a body
//! that doesn't get there was let down by how it's followed.
//!
//! `cargo test --release -p platypus way_course -- --ignored --nocapture`
//! prints the whole table (`WAY_KIND`, `WAY_SEED`, `WAY_REGIONS`,
//! `WAY_MAP=1`: the ground where each one stuck).

use super::*;
use platypus_nav::find;
use platypus_physics::{Grid, Intent, Locomotion, move_and_collide};
use platypus_sim::{CHUNK, Cell, CellPos, ChunkPos, MaterialTable, World};
use platypus_worldgen::{ChunkGenerator, Preset, TerrainGen};

fn mats() -> Arc<MaterialTable> {
    Arc::new(MaterialTable::from_ron(include_str!("../../../../../assets/data/materials.ron")).unwrap())
}

fn unit(a: u64, b: u64) -> f32 {
    (platypus_sim::rng::hash(&[a, b, 0x1AB]) % 100_000) as f32 / 100_000.0
}

/// What a body steered along a way did.
#[derive(Clone, Debug, Default)]
pub(super) struct Went {
    pub there: bool,
    pub secs: f32,
    /// Seconds it spent within its own size of where it was 1.5 s before.
    pub stuck: f32,
    pub hops: u32,
    /// What it was at where it first stuck.
    pub why: String,
    pub at: Vec2,
}

/// Steer `kind` from `start` to `goal` (feet) till it's there or `secs` are up.
pub(super) fn go(world: &World, creatures: &Creatures, tempo: &crate::tempo::Tempo, kind: &str, start: Vec2, goal: Vec2, secs: f32) -> Went {
    const DT: f32 = 1.0 / crate::world::TICK_HZ as f32;
    let def = creatures.get(kind).unwrap().clone();
    let stats = tempo.apply(&def.movement, false);
    let grid = WorldGrid(world);
    let mut ways = Ways { tick_budget: 1_000_000, ..Ways::default() };
    let mut way = Way::default();
    let c = Creature { kind: kind.into() };
    let size = Vec2::new(def.size.0, def.size.1);
    let pos = start + Vec2::Y * (size.y * 0.5 + 0.01);
    let mut body = platypus_physics::Body::new(pos, size);
    body.step_height = def.movement.step_height;
    let mut k = Kinematics { body, loco: Locomotion::default(), prev_pos: pos };
    let mut out = Went::default();
    let mut trail: Vec<Vec2> = Vec::new();
    let mut log: Vec<String> = Vec::new();
    let (mut held, mut was_ground) = (false, false);
    for tick in 0..(secs / DT) as u64 {
        let s = ways.steer(world, creatures, tempo, &c, &k, &mut way, goal, false, tick + 1);
        let s = s.unwrap_or(Steer { move_x: (goal.x - k.body.pos.x).signum(), ..Steer::default() });
        held = if s.hold && held { true } else { s.jump && !held };
        k.loco.backed = stats.cling && platypus_nav::world::backed(world, k.body.pos);
        k.prev_pos = k.body.pos;
        let intent = Intent { move_x: s.move_x, move_y: s.move_y, jump: held, down: s.down, ..Intent::default() };
        log.push(format!("{tick}: feet {:.1} {:.1} vel {:.0} {:.0} {} hold {:?} step {} press {} {} {}{}{}", k.body.pos.x, k.body.pos.y - k.body.half.y, k.body.vel.x, k.body.vel.y, if k.loco.grounded() { "ground" } else { "" }, k.loco.clinging().map(|c| (c.x, c.y)), way.i, s.move_x, s.move_y, if held { "jump" } else { "" }, if way.back_off { " back" } else { "" }, if way.flight != 0.0 { " flight" } else { "" }));
        k.loco.steer(&stats, &intent, &mut k.body, DT);
        let contacts = move_and_collide(&grid, &mut k.body, DT);
        k.loco.after_move(contacts);
        let feet = k.body.pos - Vec2::Y * k.body.half.y;
        out.secs = tick as f32 * DT;
        let ground = k.loco.grounded();
        out.hops += (was_ground && !ground && k.body.vel.y > 40.0 && k.loco.clinging().is_none()) as u32;
        was_ground = ground;
        if (feet - goal).abs().max_element() < 14.0 {
            out.there = true;
            return out;
        }
        trail.push(k.body.pos);
        let near = size.max_element().max(12.0);
        if trail.len() > 90 && trail[trail.len() - 90..].iter().all(|p| p.distance(k.body.pos) < near) {
            out.stuck += DT;
            if out.why.is_empty() {
                let holds = match k.loco.clinging() {
                    Some(f) if f.y > 0.0 => "ceiling",
                    Some(f) if f.x != 0.0 => "wall",
                    Some(_) => "back wall",
                    None if ground => "ground",
                    None => "air",
                };
                let next = way.path.get(way.i).map_or("end".into(), |(_, m)| format!("{:?}", m.kind).split('(').next().unwrap().to_string());
                out.why = format!("{} {next} on {holds}", if way.whole { "whole" } else { "part" });
                out.at = k.body.pos;
                if std::env::var("WAY_MAP").is_ok() {
                    map(world, &k, &way, goal, &out.why);
                    println!("{}", log.iter().rev().take(100).rev().step_by(4).cloned().collect::<Vec<_>>().join("\n"));
                }
            }
        }
    }
    out
}

/// The ground where one stuck (S: it; o: its way's next steps; P: where
/// it's going).
fn map(world: &World, k: &Kinematics, way: &Way, goal: Vec2, why: &str) {
    let g = WorldGrid(world);
    let c = k.body.pos;
    let next: Vec<Vec2> = way.path.iter().skip(way.i).take(5).map(|(n, _)| node_feet(*n)).collect();
    let mut s = format!("\n{why}: at {:.1} feet {:.1} contacts {:?}\n next {:?}\n", c, c.y - k.body.half.y, k.loco.contacts, way.path.iter().skip(way.i).take(4).map(|(n, m)| (node_feet(*n), m.kind)).collect::<Vec<_>>());
    for y in (c.y as i32 - 26..=c.y as i32 + 26).rev() {
        for x in c.x as i32 - 45..=c.x as i32 + 45 {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let inside = (p - c).abs().cmplt(k.body.half).all();
            s.push(if next.iter().any(|n| (*n - p).abs().max_element() < 1.0) {
                'o'
            } else if (p - goal).abs().max_element() < 2.0 {
                'P'
            } else if g.solid(x, y) {
                if inside { 'X' } else { '#' }
            } else if inside {
                'S'
            } else if platypus_nav::world::backed(world, p) {
                ':'
            } else {
                '.'
            });
        }
        s.push('\n');
    }
    println!("{s}");
}

/// A piece of the generated world, `W` × `H` chunks from `lo`.
fn patch(g: &TerrainGen, m: &Arc<MaterialTable>, middle: Vec2) -> World {
    const W: i32 = 13;
    const H: i32 = 11;
    let mut w = World::new(1, m.clone());
    let lo = (middle / CHUNK as f32).floor().as_ivec2() - IVec2::new(W / 2, H / 2);
    for y in 0..H {
        for x in 0..W {
            w.insert_chunk(g.generate(ChunkPos::new(lo.x + x, lo.y + y)));
        }
    }
    w
}

/// Routes the planner finds whole in a patch (feet to feet, never digging).
fn routes(world: &World, creatures: &Creatures, tempo: &crate::tempo::Tempo, kind: &str, middle: Vec2, seed: u64, most: usize) -> Vec<(Vec2, Vec2, f32)> {
    let def = creatures.get(kind).unwrap().clone();
    let mut ways = Ways::default();
    let p = ways.profile(kind, &def, tempo, 8, false);
    let grid = WorldGrid(world);
    let mut v = ways.nav.view(&grid, p.size);
    let mut spots = Vec::new();
    for i in 0..3000 {
        let n = node_of(middle + Vec2::new((unit(seed, i * 2) - 0.5) * 640.0, (unit(seed, i * 2 + 1) - 0.5) * 500.0));
        if v.stand(n).is_some() && !v.wet(n) {
            spots.push(n);
        }
    }
    let mut out = Vec::new();
    for i in 0..60u64 {
        if spots.len() < 2 || out.len() >= most {
            break;
        }
        let pick = |salt: u64| spots[(unit(seed ^ salt, i) * spots.len() as f32) as usize % spots.len()];
        let (a, b) = (pick(0xA), pick(0xB));
        if !(35.0..110.0).contains(&(a - b).as_vec2().length()) {
            continue;
        }
        let path = find(&mut v, &p, a, b, 1, 12_000);
        // (Not through water: bodies here don't swim as the game's do.)
        if path.whole && path.steps.iter().all(|(n, m)| m.kind != Kind::Swim && !v.wet(*n)) {
            let feet = |v: &mut platypus_nav::View<_>, n: NodePos| Vec2::new(node_feet(n).x, v.stand(n).unwrap_or(n.y * NODE) as f32);
            out.push((feet(&mut v, a), feet(&mut v, b), path.steps.iter().map(|s| s.1.secs).sum()));
        }
    }
    out
}

/// Every route of `regions` patches of caves, followed: how each went.
fn course(kind: &str, seed: u64, regions: u64) -> Vec<(Vec2, Vec2, f32, Went)> {
    use rayon::prelude::*;
    let m = mats();
    let g = TerrainGen::new(seed, Preset::Medium, &m);
    let creatures = Creatures::load_for_tests();
    let tempo = crate::tempo::Tempo::load_for_tests();
    let home = g.spawn_point();
    (0..regions)
        .into_par_iter()
        .flat_map_iter(|r| {
            let at = Vec2::new(home.x as f32 + (unit(r, 1) - 0.5) * 8000.0, home.y as f32 - 300.0 - unit(r, 2) * 1500.0);
            let world = patch(&g, &m, at);
            let rs = routes(&world, &creatures, &tempo, kind, at, r, 5);
            rs.into_iter().map(|(a, b, ideal)| (a, b, ideal, go(&world, &creatures, &tempo, kind, a, b, ideal * 3.0 + 6.0))).collect::<Vec<_>>()
        })
        .collect()
}

fn table(kind: &str, went: &[(Vec2, Vec2, f32, Went)]) -> f32 {
    let there = went.iter().filter(|w| w.3.there).count();
    let mut whys: std::collections::BTreeMap<&str, (u32, f32)> = Default::default();
    for w in went.iter().filter(|w| !w.3.why.is_empty()) {
        let e = whys.entry(&w.3.why).or_default();
        e.0 += 1;
        e.1 += w.3.stuck;
    }
    let mut whys: Vec<_> = whys.into_iter().collect();
    whys.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
    let slow: f32 = went.iter().filter(|w| w.3.there).map(|w| w.3.secs / w.2.max(0.3)).sum::<f32>() / there.max(1) as f32;
    println!("way: {kind}: {there} of {} there ({:.0} %), {slow:.2} x the planned time, stuck {:.0} s in all, {} hops", went.len(), there as f32 * 100.0 / went.len().max(1) as f32, went.iter().map(|w| w.3.stuck).sum::<f32>(), went.iter().map(|w| w.3.hops).sum::<u32>());
    for (why, (n, s)) in whys.iter().take(9) {
        println!("way:     {n:3} first stuck {why} ({s:.0} s)");
    }
    there as f32 / went.len().max(1) as f32
}

#[test]
#[ignore = "a measurement: prints a table"]
fn way_course() {
    let kinds = std::env::var("WAY_KIND").unwrap_or_else(|_| "spider,spiderling,rat,skeleton,orc,zombie".into());
    let get = |n: &str, or: u64| std::env::var(n).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    for kind in kinds.split(',') {
        table(kind, &course(kind, get("WAY_SEED", 1), get("WAY_REGIONS", 60)));
    }
}

/// A stone block of each height on a flat floor: gone over, whatever its
/// height is to the grid's nodes. (It was climbed to its node's bottom, up
/// to three cells short: a spider hung for good on one 7, 11, 15, 19 high.)
#[test]
fn a_climber_gets_over_a_block_of_any_height() {
    let m = mats();
    let stone = Cell::new(m.expect_id("stone"), 0);
    let (creatures, tempo) = (Creatures::load_for_tests(), crate::tempo::Tempo::load_for_tests());
    let mut failed = Vec::new();
    for h in 2..=30 {
        let mut w = World::new(1, m.clone());
        for cy in 0..3 {
            for cx in 0..7 {
                w.insert_chunk(platypus_sim::Chunk::filled(ChunkPos::new(cx, cy), Cell::AIR));
            }
        }
        for x in 0..7 * CHUNK {
            for y in 0..if (200..212).contains(&x) { 32 + h } else { 32 } {
                w.set(CellPos::new(x, y), stone);
            }
        }
        let went = go(&w, &creatures, &tempo, "spider", Vec2::new(300.0, 32.0), Vec2::new(100.0, 32.0), 6.0);
        if !went.there || went.stuck > 0.5 {
            failed.push((h, went.why));
        }
    }
    assert!(failed.is_empty(), "stuck on blocks this high: {failed:?}");
}

/// Hunters get where the planner says they can, through real caves: the
/// share of routes followed to the end, by kind. (Before the follower was
/// made to go by floors, holds and landings as they are: spider 44 %,
/// spiderling 28 %, rat 52 %, skeleton 86 %.)
#[test]
fn hunters_get_through_the_caves() {
    for (kind, least) in [("spider", 0.9), ("spiderling", 0.9), ("rat", 0.65), ("skeleton", 0.92)] {
        let went = course(kind, 1, 24);
        let there = table(kind, &went);
        assert!(went.len() > 60 && there >= least, "{kind}: {there:.2} of {} routes, not {least}", went.len());
    }
}

/// A ledge 40 wide with its near face straight up: a walker jumps onto it,
/// as high as its best jump goes, wherever that is to the grid's nodes.
#[test]
fn a_walker_gets_onto_any_ledge_it_can_jump() {
    let m = mats();
    let stone = Cell::new(m.expect_id("stone"), 0);
    let (creatures, tempo) = (Creatures::load_for_tests(), crate::tempo::Tempo::load_for_tests());
    let mut failed = Vec::new();
    for h in 8..=52 {
        let mut w = World::new(1, m.clone());
        for cy in 0..4 {
            for cx in 0..7 {
                w.insert_chunk(platypus_sim::Chunk::filled(ChunkPos::new(cx, cy), Cell::AIR));
            }
        }
        for x in 0..7 * CHUNK {
            for y in 0..if (200..240).contains(&x) { 32 + h } else { 32 } {
                w.set(CellPos::new(x, y), stone);
            }
        }
        let went = go(&w, &creatures, &tempo, "skeleton", Vec2::new(130.0, 32.0), Vec2::new(222.0, 32.0 + h as f32), 7.0);
        if !went.there {
            failed.push((h, went.why, went.hops));
        }
    }
    assert!(failed.is_empty(), "never got onto ledges this high: {failed:?}");
}

/// Straight on is only straight where it can walk: over a slope, not up a
/// lip higher than its step, nor over a pit, nor through lava.
#[test]
fn straight_on_is_no_lip_no_pit_and_no_lava() {
    let m = mats();
    let floor = |of: &dyn Fn(i32) -> (i32, &'static str)| {
        let mut w = World::new(1, m.clone());
        for cx in 0..4 {
            w.insert_chunk(platypus_sim::Chunk::filled(ChunkPos::new(cx, 0), Cell::AIR));
        }
        for x in 0..4 * CHUNK {
            let (top, what) = of(x);
            for y in 0..top {
                w.set(CellPos::new(x, y), Cell::new(m.expect_id(if y + 3 > top { what } else { "stone" }), 0));
            }
        }
        w
    };
    let dread = [f32::INFINITY, 1.0, 1.0];
    let to = |w: &World, rise: f32, dread| straight(w, Vec2::new(60.0, 20.0), Vec2::new(160.0, 20.0 + rise), Vec2::new(6.0, 12.5), 3.0, dread, false);
    assert!(to(&floor(&|_| (20, "stone")), 0.0, &dread));
    assert!(to(&floor(&|x| (20 + ((x - 60) / 16).clamp(0, 6), "stone")), 6.0, &dread), "up a slope");
    assert!(to(&floor(&|x| (if x < 110 { 20 } else { 23 }, "stone")), 3.0, &dread), "up a step");
    assert!(!to(&floor(&|x| (if x < 150 { 20 } else { 26 }, "stone")), 6.0, &dread), "not up a lip");
    assert!(!to(&floor(&|x| (if (100..120).contains(&x) { 4 } else { 20 }, "stone")), 0.0, &dread), "not over a pit");
    let lava = floor(&|x| (20, if (100..120).contains(&x) { "lava" } else { "stone" }));
    assert!(!to(&lava, 0.0, &dread), "not through lava");
    assert!(to(&lava, 0.0, &[0.0; 3]), "one that doesn't mind, through it");
}
