//! Rigid bodies (things that break off and fall whole): how they should
//! behave, using the real `materials.ron`.

use std::sync::Arc;

use platypus_sim::rng::Rng;
use platypus_sim::{CHUNK, Cell, CellPos, Chunk, ChunkPos, MaterialId, MaterialTable, World};

const MATERIALS: &str = include_str!("../../../assets/data/materials.ron");

fn mats() -> Arc<MaterialTable> {
    Arc::new(MaterialTable::from_ron(MATERIALS).expect("materials.ron is valid"))
}

/// A `w`×`h`-chunk box: stone floor and walls, air inside.
fn boxed_world(w: i32, h: i32, seed: u64) -> World {
    let m = mats();
    let stone = Cell::new(m.expect_id("stone"), 0);
    let mut world = World::new(seed, m);
    for cy in 0..h {
        for cx in 0..w {
            world.insert_chunk(Chunk::filled(ChunkPos::new(cx, cy), Cell::AIR));
        }
    }
    let (wc, hc) = (w * CHUNK, h * CHUNK);
    for x in 0..wc {
        world.set(CellPos::new(x, 0), stone);
    }
    for y in 0..hc {
        world.set(CellPos::new(0, y), stone);
        world.set(CellPos::new(wc - 1, y), stone);
    }
    world
}

fn fill(w: &mut World, name: &str, x0: i32, x1: i32, y0: i32, y1: i32) {
    let id = w.materials().expect_id(name);
    let mut rng = Rng::seeded(&[x0 as u64, y0 as u64]);
    for x in x0..x1 {
        for y in y0..y1 {
            let c = w.materials().spawn(id, &mut rng);
            w.set(CellPos::new(x, y), c);
        }
    }
}

#[allow(dead_code)]
fn clear(w: &mut World, x0: i32, x1: i32, y0: i32, y1: i32) {
    for x in x0..x1 {
        for y in y0..y1 {
            w.set(CellPos::new(x, y), Cell::AIR);
        }
    }
}

/// Cells of `id`, in the playfield and in flying bodies.
#[allow(dead_code)]
fn all(w: &World, id: MaterialId) -> usize {
    w.chunks().flat_map(|c| c.cells()).filter(|c| c.material == id).count() + w.bodies().iter().map(|b| b.world_cells().filter(|(_, c)| c.material == id).count()).sum::<usize>()
}

/// Playfield cells of `id`: (count, leftmost x, rightmost x, lowest y, highest y).
fn extent(w: &World, id: MaterialId) -> (usize, i32, i32, i32, i32) {
    let mut e = (0, i32::MAX, i32::MIN, i32::MAX, i32::MIN);
    for c in w.chunks() {
        for (i, cell) in c.cells().iter().enumerate() {
            if cell.material == id {
                let p = c.pos.origin().offset(i as i32 % CHUNK, i as i32 / CHUNK);
                e = (e.0 + 1, e.1.min(p.x), e.2.max(p.x), e.3.min(p.y), e.4.max(p.y));
            }
        }
    }
    e
}

/// The world as text, `x0..x1` by `y0..y1` (top row first): a letter a
/// material (its first), capital in a flying body, `.` air.
fn picture(w: &World, x0: i32, x1: i32, y0: i32, y1: i32) -> String {
    let m = w.materials();
    let mut out = String::new();
    for y in (y0..y1).rev() {
        for x in x0..x1 {
            let p = CellPos::new(x, y);
            let flying = w.bodies().iter().find_map(|b| b.sample([x as f32 + 0.5, y as f32 + 0.5]));
            let ch = |c: Cell| m.def(c.material).name.chars().next().unwrap_or('?');
            out.push(match (flying, w.get(p)) {
                (Some(c), _) => ch(c).to_ascii_uppercase(),
                (None, Some(c)) if !c.is_air() => ch(c),
                _ => '.',
            });
        }
        out.push('\n');
    }
    out
}

/// Steps till nothing flies (bodies or particles); the ticks it took.
fn rest(w: &mut World, max: usize) -> usize {
    for t in 0..max {
        if w.bodies().is_empty() && w.particles().is_empty() {
            return t;
        }
        w.step();
    }
    panic!("still moving after {max} ticks:\n{}", picture(w, 0, 128, 0, 64));
}

/// The check the game makes after something's dug or blown away near `at`.
fn disturb(w: &mut World, at: CellPos) {
    w.loosen_fragments(at, 8);
}

#[test]
fn a_chunk_of_rock_cut_free_falls_whole_and_lands_as_it_was() {
    let mut w = boxed_world(2, 2, 7);
    let stone = w.materials().expect_id("stone");
    let floor = extent(&w, stone).0;
    fill(&mut w, "stone", 30, 60, 40, 60);
    disturb(&mut w, CellPos::new(45, 50));
    assert_eq!(w.bodies().len(), 1, "it came away as one body");
    assert!(w.get(CellPos::new(45, 50)).unwrap().is_air(), "out of the grid");
    rest(&mut w, 2000);
    let (n, x0, x1, y0, y1) = extent(&w, stone);
    assert_eq!(n - floor, 600, "no rock lost or made");
    // (Lying on the floor, the block it was: not a heap of rubble.)
    let block = (30..60).flat_map(|x| (1..21).map(move |y| CellPos::new(x, y))).filter(|&p| w.get(p).is_some_and(|c| c.material == stone && c.flags & platypus_sim::cell::flags::LOOSE == 0)).count();
    assert_eq!(block, 600, "the block, whole, on the floor ({x0}..{x1}, {y0}..{y1}):\n{}", picture(&w, 10, 80, 0, 30));
}

#[test]
fn a_crumb_cut_free_is_rubble() {
    let mut w = boxed_world(1, 1, 8);
    fill(&mut w, "stone", 30, 34, 30, 34);
    disturb(&mut w, CellPos::new(32, 32));
    assert!(w.bodies().is_empty(), "too small for a body");
    let loose = |w: &World, p: CellPos| w.get(p).unwrap().flags & platypus_sim::cell::flags::LOOSE != 0;
    assert!(loose(&w, CellPos::new(32, 32)), "it falls as rubble");
}

#[test]
fn a_clod_of_earth_breaks_up_where_it_lands_and_rock_from_high_breaks_too() {
    for (name, drop, pieces) in [("dirt", 40, 2), ("stone", 200, 2)] {
        let mut w = boxed_world(2, 5, 9);
        let id = w.materials().expect_id(name);
        let before = extent(&w, id).0;
        fill(&mut w, name, 50, 70, drop, drop + 14);
        disturb(&mut w, CellPos::new(60, drop + 7));
        assert_eq!(w.bodies().len(), 1, "{name}: it came away whole");
        let mut most = 1;
        for _ in 0..4000 {
            w.step();
            most = most.max(w.bodies().len());
            if w.bodies().is_empty() && w.particles().is_empty() {
                break;
            }
        }
        assert!(most >= pieces, "{name} from {drop} up broke as it landed (most bodies at once: {most})");
        assert_eq!(extent(&w, id).0 - before, 280, "{name}: none lost");
    }
}

#[test]
fn wood_floats_rock_sinks_and_the_water_is_all_still_there() {
    let mut w = boxed_world(2, 2, 6);
    let m = w.materials().clone();
    let (wood, stone, water) = (m.expect_id("wood"), m.expect_id("stone"), m.expect_id("water"));
    let floor = extent(&w, stone).0;
    fill(&mut w, "water", 1, 127, 1, 30);
    fill(&mut w, "wood", 20, 50, 45, 50);
    w.lift(CellPos::new(30, 46)).expect("a log lifts");
    fill(&mut w, "stone", 85, 97, 45, 55);
    disturb(&mut w, CellPos::new(90, 50));
    let wet = all(&w, water);
    assert_eq!(w.bodies().len(), 2, "a log and a rock, falling");
    let mut deepest = i32::MAX;
    for _ in 0..1500 {
        w.step();
        if let Some(b) = w.bodies().iter().find(|b| b.density < 1000.0) {
            deepest = deepest.min(b.pos[1] as i32);
        }
    }
    assert!(w.bodies().is_empty(), "both came to rest, and stay at rest (not lifted again and again): {} flying", w.bodies().len());
    let (n, _, _, y0, y1) = extent(&w, wood);
    assert_eq!(n, 150, "the log's whole");
    assert!(y0 >= 22 && y1 <= 36, "the log floats at the surface (rows {y0}..{y1}):\n{}", picture(&w, 0, 128, 0, 45));
    assert!(deepest >= 14, "it plunged in and bobbed up, not to the bottom (deepest {deepest})");
    let (n, _, _, y0, _) = extent(&w, stone);
    assert_eq!((n - floor, y0), (120, 0), "the rock's whole");
    assert!((85..97).any(|x| w.get(CellPos::new(x, 1)).unwrap().material == stone), "the rock's on the bottom:\n{}", picture(&w, 60, 128, 0, 45));
    assert_eq!(all(&w, water), wet, "no water lost");
}

fn ball(w: &mut World, cx: i32, cy: i32, r: i32) -> u32 {
    let boulder = w.materials().expect_id("boulder");
    for y in cy - r..=cy + r {
        for x in cx - r..=cx + r {
            if (x - cx) * (x - cx) + (y - cy) * (y - cy) <= r * r {
                w.set(CellPos::new(x, y), Cell::new(boulder, 128));
            }
        }
    }
    w.lift(CellPos::new(cx, cy)).expect("a boulder lifts")
}

/// Most cells two flying bodies share at once, till all's at rest.
fn most_overlap(w: &mut World, max: usize) -> usize {
    let mut most = 0;
    for _ in 0..max {
        w.step();
        let b = w.bodies();
        for i in 0..b.len() {
            for j in i + 1..b.len() {
                most = most.max(b[i].world_cells().filter(|(p, _)| b[j].sample([p.x as f32 + 0.5, p.y as f32 + 0.5]).is_some()).count());
            }
        }
        if w.bodies().is_empty() && w.particles().is_empty() {
            return most;
        }
    }
    panic!("still moving:\n{}", picture(w, 0, 128, 0, 64));
}

#[test]
fn flying_bodies_do_not_pass_through_each_other() {
    let mut w = boxed_world(2, 2, 3);
    let boulder = w.materials().expect_id("boulder");
    ball(&mut w, 40, 12, 6);
    ball(&mut w, 42, 30, 6);
    let before = all(&w, boulder);
    let overlap = most_overlap(&mut w, 3000);
    assert!(overlap <= 14, "one landed on the other, not through it (most cells shared: {overlap})");
    assert_eq!(all(&w, boulder), before, "no rock lost");
    // (Two boulders' worth of ground covered or stacked: neither squeezed
    // into the other's place.)
    let (_, x0, x1, _, y1) = extent(&w, boulder);
    assert!(x1 - x0 >= 22 || y1 >= 22, "side by side or one on the other ({x0}..{x1}, up to {y1}):\n{}", picture(&w, 10, 90, 0, 32));
}

#[test]
fn a_heavy_body_shoves_a_light_one_and_is_hardly_slowed() {
    // A big boulder rolling along the floor, into a small one or into nothing.
    let run = |with: bool| {
        let mut w = boxed_world(3, 2, 4);
        let big = ball(&mut w, 40, 14, 12);
        let small = with.then(|| ball(&mut w, 70, 6, 4));
        w.body_mut(big).unwrap().vel = [1.5, 0.0];
        let mut pushed = 0.0f32;
        for _ in 0..40 {
            w.step();
            if let Some(b) = w.bodies().iter().find(|b| Some(b.id) == small) {
                pushed = pushed.max(b.vel[0]);
            }
        }
        (w.bodies().iter().find(|b| b.id == big).map_or(0.0, |b| b.pos[0]), pushed)
    };
    let ((alone, _), (shoving, pushed)) = (run(false), run(true));
    assert!(pushed > 0.5, "the small one's knocked along ({pushed})");
    assert!(shoving - 40.0 > (alone - 40.0) * 0.6, "the big one rolls on nearly as far ({shoving} against {alone} alone)");
}
