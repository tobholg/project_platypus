//! Behavioural tests of the cell world, using the real `materials.ron`.

use std::sync::Arc;

use platypus_sim::rng::Rng;
use platypus_sim::{CHUNK, CHUNK_AREA, Cell, CellPos, Chunk, ChunkPos, Landing, MaterialId, MaterialTable, Particle, World, WorldEdit, store};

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

/// The box's floor and walls made ground (held by bedrock): what stands
/// on them is held up, as in the real world.
fn anchor(w: &mut World) {
    let bedrock = w.materials().expect_id("bedrock");
    w.set(CellPos::new(0, 0), Cell::new(bedrock, 0));
}

fn count(world: &World, id: MaterialId) -> usize {
    world.chunks().flat_map(|c| c.cells()).filter(|c| c.material == id).count()
}

fn burning(world: &World) -> usize {
    world.chunks().flat_map(|c| c.cells()).filter(|c| c.flags & platypus_sim::cell::flags::BURNING != 0).count()
}

fn run_until_asleep(world: &mut World, max_ticks: usize) -> usize {
    for t in 0..max_ticks {
        if world.step().active_chunks == 0 {
            return t;
        }
    }
    panic!("world did not settle within {max_ticks} ticks");
}

#[test]
fn sand_falls_piles_and_sleeps() {
    let mut w = boxed_world(1, 1, 1);
    let sand = w.materials().expect_id("sand");
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(32, 50), radius: 6, material: sand, overwrite: false });
    let before = count(&w, sand);
    run_until_asleep(&mut w, 2_000);
    assert_eq!(count(&w, sand), before, "sand is conserved");
    // Everything rests on the floor or on other sand: nothing floating.
    for x in 1..CHUNK - 1 {
        for y in 2..CHUNK {
            let here = w.get(CellPos::new(x, y)).unwrap();
            if here.material == sand {
                let below = w.get(CellPos::new(x, y - 1)).unwrap();
                assert!(!below.is_air(), "floating sand at ({x},{y})");
            }
        }
    }
    // A pile, not a column: sand spread sideways.
    let bottom: usize = (1..CHUNK - 1).filter(|&x| w.get(CellPos::new(x, 1)).unwrap().material == sand).count();
    assert!(bottom > 13, "sand should spread into a pile, bottom row has {bottom}");
}

#[test]
fn water_flows_across_chunk_borders_and_levels() {
    let mut w = boxed_world(3, 1, 2);
    let water = w.materials().expect_id("water");
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(20, 30), radius: 14, material: water, overwrite: false });
    let before = count(&w, water);
    for _ in 0..3_000 {
        w.step();
    }
    assert_eq!(count(&w, water), before, "water is conserved");
    let right_chunk = w.chunk(ChunkPos::new(2, 0)).unwrap().cells().iter().filter(|c| c.material == water).count();
    assert!(right_chunk > 0, "water reached the far chunk");
    // Level: no column is more than 2 cells higher than another.
    let heights: Vec<i32> = (1..3 * CHUNK - 1)
        .map(|x| (1..CHUNK).filter(|&y| w.get(CellPos::new(x, y)).unwrap().material == water).count() as i32)
        .collect();
    let (lo, hi) = (heights.iter().min().unwrap(), heights.iter().max().unwrap());
    assert!(hi - lo <= 2, "water not level: {lo}..{hi}: {heights:?}");
}

/// Drops on a wide flat floor (rain on a plain) look far along the row for
/// lower ground: the look stops at the edge of the chunks a job holds (it
/// used to run 128 cells, reading the wrong chunk past them, or panicking
/// when the row under it was the chunk below's).
#[test]
fn drops_on_a_wide_flat_floor_look_only_within_reach() {
    let mut w = boxed_world(5, 3, 3);
    let (water, stone) = (w.materials().expect_id("water"), w.materials().expect_id("stone"));
    // A floor on a chunk's top row, air under it: the drops sit on the
    // bottom row of the chunk above, each near its chunk's edge, open floor
    // either side.
    for x in 1..5 * CHUNK - 1 {
        w.set(CellPos::new(x, 2 * CHUNK - 1), Cell::new(stone, 0));
    }
    for x in [2 * CHUNK + 1, 3 * CHUNK - 2] {
        w.set(CellPos::new(x, 2 * CHUNK), Cell::new(water, 0));
    }
    let before = count(&w, water);
    for _ in 0..400 {
        w.step();
    }
    assert_eq!(count(&w, water), before, "water is conserved");
}

#[test]
fn oil_floats_on_water() {
    let mut w = boxed_world(1, 1, 3);
    let (water, oil) = (w.materials().expect_id("water"), w.materials().expect_id("oil"));
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(32, 12), radius: 6, material: oil, overwrite: false });
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(32, 40), radius: 8, material: water, overwrite: false });
    for _ in 0..3_000 {
        w.step();
    }
    let mean_y = |id| {
        let ys: Vec<i32> =
            (0..CHUNK).flat_map(|x| (0..CHUNK).map(move |y| (x, y))).filter(|&(x, y)| w.get(CellPos::new(x, y)).unwrap().material == id).map(|(_, y)| y).collect();
        ys.iter().sum::<i32>() as f32 / ys.len() as f32
    };
    assert!(mean_y(oil) > mean_y(water), "oil should end up above water");
}

#[test]
fn lava_meets_water() {
    let mut w = boxed_world(1, 1, 4);
    let m = w.materials().clone();
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(32, 8), radius: 5, material: m.expect_id("water"), overwrite: false });
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(32, 40), radius: 4, material: m.expect_id("lava"), overwrite: false });
    for _ in 0..400 {
        w.step();
    }
    assert!(count(&w, m.expect_id("obsidian")) > 0, "lava + water makes obsidian");
    assert!(count(&w, m.expect_id("steam")) + count(&w, m.expect_id("water")) > 0);
}

/// A heavy gas (miasma) sinks where smoke rises: released mid-air, it ends
/// up low in the box.
#[test]
fn heavy_gas_sinks_where_smoke_rises() {
    let mean_y = |name: &str| {
        let mut w = boxed_world(1, 2, 21);
        let id = w.materials().expect_id(name);
        w.apply_edit(&WorldEdit::Paint { center: CellPos::new(32, 64), radius: 6, material: id, overwrite: false });
        for _ in 0..150 {
            w.step();
        }
        let ys: Vec<i32> = (0..CHUNK).flat_map(|x| (0..2 * CHUNK).map(move |y| (x, y))).filter(|&(x, y)| w.get(CellPos::new(x, y)).unwrap().material == id).map(|(_, y)| y).collect();
        assert!(!ys.is_empty(), "some {name} left");
        ys.iter().sum::<i32>() as f32 / ys.len() as f32
    };
    let (smoke, miasma) = (mean_y("smoke"), mean_y("miasma"));
    assert!(smoke > 70.0, "smoke rose: {smoke}");
    assert!(miasma < 40.0, "miasma sank: {miasma}");
}

/// Lava holds its heat against a passing chill (a frost bolt's), but
/// enough cold at once (a frost ray's, swept over it) crusts it to basalt.
#[test]
fn lava_crusts_under_hard_cold() {
    let crust = |amount: i16| {
        let mut w = boxed_world(1, 1, 22);
        let m = w.materials().clone();
        w.apply_edit(&WorldEdit::Paint { center: CellPos::new(32, 6), radius: 5, material: m.expect_id("lava"), overwrite: false });
        for _ in 0..60 {
            w.step();
        }
        // (Swept across it, as a beam is.)
        for i in 0..30 {
            w.apply_edit(&WorldEdit::Heat { center: CellPos::new(24 + i / 2, 1), radius: 2, amount });
            w.step();
        }
        count(&w, m.expect_id("basalt"))
    };
    assert_eq!(crust(-150), 0, "a frost bolt's chill doesn't crust lava");
    assert!(crust(-350) > 3, "a frost ray's does");
}

/// Wood left of a 40×5 slab lit at one end with a fire of `radius`, per seed.
fn slab_fire(radius: i32) -> Vec<usize> {
    // (Forty: a fire takes or it doesn't, so twenty swing on a whim.)
    let mut left: Vec<usize> = (100..140)
        .map(|seed| {
            let mut w = boxed_world(1, 1, seed);
            let m = w.materials().clone();
            let wood = m.expect_id("wood");
            for x in 10..50 {
                for y in 1..6 {
                    w.set(CellPos::new(x, y), Cell::new(wood, 0));
                }
            }
            w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(12, 3), radius });
            // Wood fire creeps; give it time to finish.
            for _ in 0..12_000 {
                w.step();
            }
            assert_eq!(burning(&w), 0, "seed {seed}: burned out");
            assert_eq!(count(&w, m.expect_id("fire")), 0, "seed {seed}: flames gone");
            count(&w, wood)
        })
        .collect();
    left.sort();
    left
}

/// Wood is hard to get going (SPEC §3.8): a spark sometimes fizzles, often
/// only scorches; a proper fire usually burns most of it. Every fire ends.
#[test]
fn a_spark_on_wood_often_fizzles_a_proper_fire_takes() {
    let spark = slab_fire(1);
    let fire = slab_fire(3);
    assert!(spark.iter().filter(|&&l| l > 150).count() >= 6, "sparks sometimes fizzle: {spark:?} of 200 left");
    assert!(spark.iter().filter(|&&l| l < 60).count() >= 6, "and sometimes take: {spark:?}");
    // (By its mean: a fire takes or it doesn't, so the middle one flips
    // between the two on a whim.)
    assert!(fire.iter().sum::<usize>() / fire.len() < 110, "a proper fire burns most of it: {fire:?}");
}

#[test]
fn painted_flames_light_wood() {
    let mut w = boxed_world(1, 1, 5);
    let m = w.materials().clone();
    let wood = m.expect_id("wood");
    for x in 10..50 {
        for y in 1..6 {
            w.set(CellPos::new(x, y), Cell::new(wood, 0));
        }
    }
    // A bonfire's worth of flames on top of it. (The stone under it holds the
    // heat, so it burns on a while: give it two and a half minutes.)
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(14, 7), radius: 4, material: m.expect_id("fire"), overwrite: true });
    for _ in 0..9_000 {
        w.step();
    }
    assert!(count(&w, wood) < 150, "the flames lit the wood, {} left", count(&w, wood));
    assert_eq!(count(&w, m.expect_id("fire")), 0, "fire burned out");
}

#[test]
fn settled_world_costs_nothing() {
    let mut w = boxed_world(2, 2, 6);
    let sand = w.materials().expect_id("sand");
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(60, 100), radius: 10, material: sand, overwrite: false });
    run_until_asleep(&mut w, 3_000);
    let s = w.step();
    assert_eq!(s.active_chunks, 0);
    assert_eq!(s.visited_cells, 0);
}

#[test]
fn unloaded_neighbours_are_walls_until_loaded() {
    let m = mats();
    let water = m.expect_id("water");
    let stone = Cell::new(m.expect_id("stone"), 0);
    let mut w = World::new(7, m);
    w.insert_chunk(Chunk::filled(ChunkPos::new(0, 0), Cell::AIR));
    for x in 0..CHUNK {
        w.set(CellPos::new(x, 0), stone);
    }
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(60, 10), radius: 6, material: water, overwrite: false });
    let before = count(&w, water);
    run_until_asleep(&mut w, 3_000);
    assert_eq!(count(&w, water), before, "nothing leaks into unloaded chunks");

    // Loading the neighbour wakes the border and water flows in.
    let mut right = Chunk::filled(ChunkPos::new(1, 0), Cell::AIR);
    for x in 0..CHUNK as usize {
        right.set(x, 0, stone);
    }
    w.insert_chunk(right);
    for _ in 0..500 {
        w.step();
    }
    let moved = w.chunk(ChunkPos::new(1, 0)).unwrap().cells().iter().filter(|c| c.material == water).count();
    assert!(moved > 0, "water flowed into the newly loaded chunk");
}

#[test]
fn store_roundtrips_chunks() {
    let mut w = boxed_world(1, 1, 8);
    let sand = w.materials().expect_id("sand");
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(30, 30), radius: 9, material: sand, overwrite: false });
    let chunk = w.chunk(ChunkPos::new(0, 0)).unwrap();
    let bytes = store::encode(chunk);
    assert!(bytes.len() < 32 * 1024 / 4, "compresses well ({} bytes)", bytes.len());
    let back = store::decode(chunk.pos, &bytes).unwrap();
    assert_eq!(store::checksum(&back), store::checksum(chunk));
}

#[test]
fn dig_reports_removed_materials_and_respects_hardness() {
    let mut w = boxed_world(1, 1, 9);
    let m = w.materials().clone();
    let (dirt, bedrock) = (m.expect_id("dirt"), m.expect_id("bedrock"));
    for x in 20..40 {
        for y in 20..40 {
            w.set(CellPos::new(x, y), Cell::new(if x < 30 { dirt } else { bedrock }, 0));
        }
    }
    let r = w.apply_edit(&WorldEdit::Dig { center: CellPos::new(30, 30), radius: 4, max_hardness: 100 });
    assert_eq!(r.removed.len(), 1);
    assert_eq!(r.removed[0].0, dirt);
    assert!(w.get(CellPos::new(31, 30)).unwrap().material == bedrock, "bedrock survives");
}

/// The co-op contract: same seed + same edits = same world, for any thread count.
#[test]
fn stepping_is_deterministic_across_thread_counts() {
    fn run(threads: usize) -> Vec<u64> {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| {
            let mut w = boxed_world(4, 3, 42);
            let m = w.materials().clone();
            let palette = ["sand", "water", "oil", "lava", "gravel", "fire", "wood", "acid", "stone", "methane", "ice"];
            let mut rng = Rng::seeded(&[99]);
            for _ in 0..60 {
                let name = palette[(rng.next_u32() as usize) % palette.len()];
                let x = 8 + (rng.next_u32() % (4 * CHUNK as u32 - 16)) as i32;
                let y = 8 + (rng.next_u32() % (3 * CHUNK as u32 - 16)) as i32;
                w.apply_edit(&WorldEdit::Paint { center: CellPos::new(x, y), radius: 5, material: m.expect_id(name), overwrite: false });
            }
            w.apply_edit(&WorldEdit::Heat { center: CellPos::new(100, 90), radius: 20, amount: 1600 });
            w.apply_edit(&WorldEdit::Explode { center: CellPos::new(60, 40), radius: 12, power: 90 });
            w.splash([150.0, 150.0], m.expect_id("water"), 120, 3.0);
            plant_tree(&mut w, 200);
            w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(200, 10), radius: 2 });
            for _ in 0..600 {
                w.step();
            }
            let mut sums: Vec<(ChunkPos, u64)> = w.chunks().map(|c| (c.pos, store::checksum(c))).collect();
            sums.sort();
            sums.into_iter().map(|(_, s)| s).collect()
        })
    }
    let one = run(1);
    assert_eq!(one, run(8));
    assert_eq!(one, run(3));
}

/// Ticks of mining a single cell of `name` needs with a given pickaxe.
fn ticks_to_mine(name: &str, power: u8) -> Option<usize> {
    let mut w = boxed_world(1, 1, 10);
    let id = w.materials().expect_id(name);
    let at = CellPos::new(30, 30);
    w.set(at, Cell::new(id, 0));
    for t in 1..=400 {
        w.apply_edit(&WorldEdit::Mine { center: at, radius: 0, power, max_hardness: 200, back: false });
        if w.get(at).unwrap().is_air() {
            return Some(t);
        }
    }
    None
}

#[test]
fn mining_time_scales_with_hardness() {
    let (dirt, stone, obsidian) = (ticks_to_mine("dirt", 4), ticks_to_mine("stone", 4), ticks_to_mine("obsidian", 4));
    let (dirt, stone, obsidian) = (dirt.unwrap(), stone.unwrap(), obsidian.unwrap());
    assert!(dirt < stone && stone < obsidian, "dirt {dirt} < stone {stone} < obsidian {obsidian}");
    assert_eq!(ticks_to_mine("bedrock", 50), None, "bedrock never breaks");
    assert!(ticks_to_mine("stone", 12).unwrap() < stone, "a stronger pickaxe is faster");
}

#[test]
fn mining_damage_persists_between_swings() {
    let mut w = boxed_world(1, 1, 11);
    let stone = w.materials().expect_id("stone");
    let at = CellPos::new(20, 20);
    w.set(at, Cell::new(stone, 0));
    w.apply_edit(&WorldEdit::Mine { center: at, radius: 0, power: 10, max_hardness: 200, back: false });
    let c = w.get(at).unwrap();
    assert_eq!(c.material, stone);
    assert!(c.life >= 10, "damage recorded in the cell");
}

#[test]
fn explosions_crater_crumble_and_spare_bedrock() {
    let mut w = boxed_world(2, 2, 12);
    let m = w.materials().clone();
    let (stone, bedrock, wood) = (m.expect_id("stone"), m.expect_id("bedrock"), m.expect_id("wood"));
    for x in 1..127 {
        for y in 1..60 {
            let id = if x == 64 { bedrock } else if y > 50 { wood } else { stone };
            w.set(CellPos::new(x, y), Cell::new(id, 0));
        }
    }
    let r = w.apply_edit(&WorldEdit::Explode { center: CellPos::new(64, 40), radius: 14, power: 90 });
    assert!(r.removed.iter().any(|&(id, n)| id == stone && n > 200), "crater dug: {:?}", r.removed);
    assert!((1..60).all(|y| w.get(CellPos::new(64, y)).unwrap().material == bedrock), "bedrock untouched");
    assert!(count(&w, m.expect_id("gravel")) > 0, "rim crumbled into gravel");
    assert!(count(&w, m.expect_id("fire")) > 0, "fire in the crater or burning wood");
}

/// A blast throws gold (`flung`) rather than destroying it: every cell of
/// it lands somewhere (as dust, or molten where the blast heated it).
#[test]
fn a_blast_throws_gold_whole() {
    let mut w = boxed_world(3, 3, 14);
    let m = w.materials().clone();
    let (gold, molten) = (m.expect_id("gold"), m.expect_id("molten_gold"));
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(96, 8), radius: 6, material: gold, overwrite: false });
    run_until_asleep(&mut w, 2_000);
    let before = count(&w, gold);
    let r = w.apply_edit(&WorldEdit::Explode { center: CellPos::new(96, 4), radius: 10, power: 60 });
    assert!(r.removed.iter().all(|&(id, _)| id != gold), "no gold destroyed: {:?}", r.removed);
    for _ in 0..3_000 {
        w.step();
        if w.particles().is_empty() {
            break;
        }
    }
    let after = count(&w, gold) + count(&w, molten);
    assert_eq!(after, before, "all of it landed");
    let spread = w.chunks().flat_map(|c| (0..CHUNK).flat_map(move |y| (0..CHUNK).map(move |x| (c, x, y)))).filter(|(c, x, y)| c.get(*x as usize, *y as usize).material == gold).map(|(c, x, _)| c.pos.origin().x + x).fold((i32::MAX, i32::MIN), |(a, b), x| (a.min(x), b.max(x)));
    assert!(spread.1 - spread.0 > 20, "thrown about: x {spread:?}");
}

/// Objects (`object` materials: wood): a kick lifts the log whole and sends
/// it along, and it lands whole; one whose prop is dug away falls whole (a
/// body, not rubble); ground (stone) doesn't lift.
#[test]
fn objects_are_kicked_and_fall_whole() {
    let mut w = boxed_world(4, 2, 15);
    let m = w.materials().clone();
    let (wood, stone) = (m.expect_id("wood"), m.expect_id("stone"));
    let settle = |w: &mut World| {
        for _ in 0..3_000 {
            w.step();
            if w.bodies().is_empty() && w.particles().is_empty() {
                return;
            }
        }
        panic!("still moving");
    };
    let span = |w: &World| {
        let xs: Vec<i32> = w.chunks().flat_map(|c| (0..CHUNK).flat_map(move |y| (0..CHUNK).map(move |x| (c, x, y)))).filter(|(c, x, y)| c.get(*x as usize, *y as usize).material == wood).map(|(c, x, _)| c.pos.origin().x + x).collect();
        (xs.len(), xs.iter().copied().min().unwrap_or(0))
    };
    // A log on the floor.
    for x in 40..70 {
        for y in 1..6 {
            w.set(CellPos::new(x, y), Cell::new(wood, 128));
        }
    }
    let (n, x0) = span(&w);
    assert_eq!(w.kick(CellPos::new(34, 1), CellPos::new(42, 8), [1.6, 0.4], 300.0).0, 1, "the log lifts");
    settle(&mut w);
    let (after, x1) = span(&w);
    assert_eq!(after, n, "it lands whole");
    assert!(x1 > x0 + 10, "and further on: {x0} -> {x1}");
    // Ground doesn't lift.
    assert!(w.lift(CellPos::new(100, 0)).is_none(), "the stone floor stays");
    // A log on a stone post: the post dug away, it falls whole.
    for y in 1..20 {
        w.set(CellPos::new(160, y), Cell::new(stone, 0));
    }
    for x in 150..171 {
        for y in 20..24 {
            w.set(CellPos::new(x, y), Cell::new(wood, 128));
        }
    }
    let before = span(&w).0;
    // (The post's foot: what's left of it hangs from the log and comes too.)
    w.apply_edit(&WorldEdit::Dig { center: CellPos::new(160, 6), radius: 5, max_hardness: 250 });
    for _ in 0..3 {
        w.step();
    }
    assert!(!w.bodies().is_empty(), "the log comes away as a body");
    settle(&mut w);
    assert_eq!(span(&w).0, before, "and lands whole");
}

/// The unloaded world is a wall to a body, as to cells: kicked off the
/// loaded area, a log stops at its edge instead of falling out of the world.
#[test]
fn a_body_stays_in_the_loaded_world() {
    let m = mats();
    let (stone, wood) = (m.expect_id("stone"), m.expect_id("wood"));
    let mut w = World::new(16, m);
    w.insert_chunk(Chunk::filled(ChunkPos::new(0, 0), Cell::AIR));
    for x in 0..CHUNK {
        w.set(CellPos::new(x, 0), Cell::new(stone, 0));
    }
    for x in 40..60 {
        for y in 1..4 {
            w.set(CellPos::new(x, y), Cell::new(wood, 128));
        }
    }
    w.kick(CellPos::new(38, 1), CellPos::new(42, 4), [1.6, 0.4], 600.0);
    for _ in 0..600 {
        w.step();
        if w.bodies().is_empty() {
            break;
        }
    }
    assert!(w.bodies().iter().all(|b| b.pos[1] > 0.0 && b.pos[0] < CHUNK as f32 + 2.0), "no body out of the world");
    assert_eq!(count(&w, wood), 60, "the log came to rest whole, in the world");
}

/// Casting: molten copper poured into a stone cup cools and sets into as
/// much solid copper, and the cup holds (copper runs at 1 200, stone gives
/// way at 1 400).
#[test]
fn molten_metal_sets_in_its_mould() {
    let mut w = boxed_world(1, 1, 17);
    let m = w.materials().clone();
    let (stone, molten, copper) = (m.expect_id("stone"), m.expect_id("molten_copper"), m.expect_id("copper"));
    for y in 1..12 {
        w.set(CellPos::new(20, y), Cell::new(stone, 0));
        w.set(CellPos::new(31, y), Cell::new(stone, 0));
    }
    for x in 20..32 {
        w.set(CellPos::new(x, 1), Cell::new(stone, 0));
    }
    let cup = count(&w, stone);
    for x in 21..31 {
        for y in 2..6 {
            w.set(CellPos::new(x, y), m.spawn(molten, &mut Rng::seeded(&[x as u64, y as u64])));
        }
    }
    let mut took = 0;
    for t in 0..8_000 {
        w.step();
        if count(&w, molten) == 0 {
            took = t;
            break;
        }
    }
    assert_eq!(count(&w, molten), 0, "it set");
    // (~100 ticks: a second or two to run and fill, then it's set.)
    assert!((60..=420).contains(&took), "it runs a while, then sets ({took} ticks)");
    assert_eq!(count(&w, copper), 40, "every cell of it");
    assert_eq!(count(&w, stone), cup, "the cup held");
}

/// A round boulder (brittle): dropped from high it breaks (pieces, rubble)
/// and no rock is lost; dropped from low it lands whole; set on a slope it
/// rolls down.
#[test]
fn boulders_roll_and_break() {
    let m = mats();
    let boulder = m.expect_id("boulder");
    let stone = m.expect_id("stone");
    let ball = |w: &mut World, cx: i32, cy: i32| {
        for y in cy - 8..=cy + 8 {
            for x in cx - 8..=cx + 8 {
                if (x - cx) * (x - cx) + (y - cy) * (y - cy) <= 64 {
                    w.set(CellPos::new(x, y), Cell::new(boulder, 128));
                }
            }
        }
        w.lift(CellPos::new(cx, cy)).expect("a boulder lifts")
    };
    let rest = |w: &mut World| {
        let mut most = 0;
        for _ in 0..4_000 {
            w.step();
            most = most.max(w.bodies().len());
            if w.bodies().is_empty() && w.particles().is_empty() {
                return most;
            }
        }
        panic!("still moving");
    };
    // From high: it breaks.
    let mut w = boxed_world(5, 4, 18);
    ball(&mut w, 144, 225);
    let n = count(&w, boulder) + w.bodies().iter().map(|b| b.world_cells().count()).sum::<usize>();
    let most = rest(&mut w);
    assert!(most > 1, "it broke into pieces (at most {most} bodies at once)");
    assert_eq!(count(&w, boulder), n, "no rock lost");
    // From low: whole.
    let mut w = boxed_world(5, 4, 19);
    ball(&mut w, 144, 18);
    assert_eq!(rest(&mut w), 1, "a short drop doesn't break it");
    // On a slope (1 in 2, falling to the right): it rolls down.
    let mut w = boxed_world(6, 3, 20);
    for x in 1..300 {
        for y in 1..(150 - x / 2).max(1) {
            w.set(CellPos::new(x, y), Cell::new(stone, 0));
        }
    }
    ball(&mut w, 30, 145);
    rest(&mut w);
    let xs: Vec<i32> = w.chunks().flat_map(|c| (0..CHUNK).flat_map(move |y| (0..CHUNK).map(move |x| (c, x, y)))).filter(|(c, x, y)| c.get(*x as usize, *y as usize).material == boulder).map(|(c, x, _)| c.pos.origin().x + x).collect();
    let at = xs.iter().sum::<i32>() / xs.len().max(1) as i32;
    assert!(at > 90, "it rolled down the slope: now at x {at}");
}

#[test]
fn igniting_burns_flammables_only() {
    let mut w = boxed_world(1, 1, 13);
    let m = w.materials().clone();
    let (stone, oil) = (m.expect_id("stone"), m.expect_id("oil"));
    for x in 10..30 {
        w.set(CellPos::new(x, 10), Cell::new(if x < 20 { stone } else { oil }, 0));
    }
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(20, 10), radius: 12 });
    let burning_at = |x| w.get(CellPos::new(x, 10)).unwrap().flags & platypus_sim::cell::flags::BURNING != 0;
    assert!((10..20).all(|x| w.get(CellPos::new(x, 10)).unwrap().material == stone && !burning_at(x)), "stone doesn't burn");
    assert!((20..30).all(|x| w.get(CellPos::new(x, 10)).unwrap().material == oil && burning_at(x)), "oil burns in place");
}

#[test]
fn detached_fragments_fall_but_anchored_rock_stays() {
    let mut w = boxed_world(1, 1, 14);
    let stone = w.materials().expect_id("stone");
    // A floating 6×2 slab, and a pillar standing on the floor.
    for x in 20..26 {
        for y in 40..42 {
            w.set(CellPos::new(x, y), Cell::new(stone, 0));
        }
    }
    for y in 1..30 {
        w.set(CellPos::new(45, y), Cell::new(stone, 0));
    }
    // Knock a corner off the slab and the top off the pillar.
    w.apply_edit(&WorldEdit::Dig { center: CellPos::new(20, 40), radius: 0, max_hardness: 200 });
    w.apply_edit(&WorldEdit::Dig { center: CellPos::new(45, 29), radius: 1, max_hardness: 200 });
    for _ in 0..300 {
        w.step();
    }
    let slab_left = (20..26).flat_map(|x| (40..42).map(move |y| (x, y))).filter(|&(x, y)| w.get(CellPos::new(x, y)).unwrap().material == stone).count();
    assert_eq!(slab_left, 0, "the slab fell");
    let on_floor = (1..63).filter(|&x| w.get(CellPos::new(x, 1)).unwrap().material == stone && x != 45).count();
    assert!(on_floor >= 3, "slab rubble reached the floor ({on_floor})");
    assert!((1..28).all(|y| w.get(CellPos::new(45, y)).unwrap().material == stone), "pillar still stands");
}

#[test]
fn explosions_leave_no_floating_specks() {
    let mut w = boxed_world(2, 2, 15);
    let m = w.materials().clone();
    let stone = m.expect_id("stone");
    for x in 1..127 {
        for y in 1..90 {
            w.set(CellPos::new(x, y), Cell::new(stone, 0));
        }
    }
    let center = CellPos::new(64, 60);
    w.apply_edit(&WorldEdit::Explode { center, radius: 20, power: 100 });
    for _ in 0..400 {
        w.step();
    }
    // No non-loose stone cell near the crater may be without solid neighbours.
    let solid = |x: i32, y: i32| {
        w.get(CellPos::new(x, y)).is_none_or(|c| matches!(m.phys(c.material).kind, platypus_sim::Kind::Static | platypus_sim::Kind::Powder))
    };
    for x in 30..98 {
        for y in 30..90 {
            let c = w.get(CellPos::new(x, y)).unwrap();
            if c.material == stone && c.flags & platypus_sim::cell::flags::LOOSE == 0 {
                let neighbours = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().filter(|(dx, dy)| solid(x + dx, y + dy)).count();
                assert!(neighbours > 0, "floating stone speck at ({x},{y})");
            }
        }
    }
}

// ---- temperature ----------------------------------------------------------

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

#[test]
fn enough_heat_melts_stone_into_magma() {
    let mut w = boxed_world(1, 1, 20);
    fill(&mut w, "stone", 1, 63, 1, 30);
    w.apply_edit(&WorldEdit::Heat { center: CellPos::new(32, 20), radius: 5, amount: 2500 });
    for _ in 0..30 {
        w.step();
    }
    assert!(count(&w, w.materials().expect_id("magma")) > 20, "stone melted");
}

#[test]
fn lava_heats_rock_without_melting_it_and_the_region_sleeps() {
    let mut w = boxed_world(1, 1, 21);
    fill(&mut w, "stone", 1, 63, 1, 40);
    fill(&mut w, "lava", 20, 44, 20, 40);
    let stone_before = count(&w, w.materials().expect_id("stone"));
    let settled = run_until_asleep(&mut w, 6_000);
    let stone = w.materials().expect_id("stone");
    assert_eq!(count(&w, stone), stone_before, "lava (1200 °C) can't melt stone (1400 °C)");
    let touching = w.get(CellPos::new(19, 30)).unwrap();
    assert_eq!(touching.material, stone);
    assert!(touching.heat > 500, "rock next to lava glows, heat {}", touching.heat);
    let far = w.get(CellPos::new(3, 5)).unwrap();
    assert_eq!(far.heat, 0, "far rock stays at ambient");
    assert!(settled < 6_000);
}

#[test]
fn hot_rock_cools_back_to_ambient_and_sleeps() {
    let mut w = boxed_world(1, 1, 22);
    fill(&mut w, "stone", 1, 63, 1, 30);
    w.apply_edit(&WorldEdit::Heat { center: CellPos::new(32, 15), radius: 8, amount: 900 });
    run_until_asleep(&mut w, 6_000);
    let hot = w.chunks().flat_map(|c| c.cells()).filter(|c| c.heat != 0).count();
    assert_eq!(hot, 0, "all heat dissipated");
}

/// A heat gun held on rock two seconds: the rock under it melts, and the
/// heat soaks out through the rock round it (rock in rock keeps its heat),
/// so the glow spreads well past where the gun reached; then it all cools
/// back to ambient and sleeps.
#[test]
fn heat_soaks_through_rock_and_its_glow_spreads() {
    let mut w = boxed_world(2, 1, 30);
    fill(&mut w, "stone", 1, 127, 1, 60);
    let mut furthest_glow = 0;
    for t in 0..12_000 {
        if t < 120 {
            w.apply_edit(&WorldEdit::Heat { center: CellPos::new(64, 30), radius: 8, amount: 60 });
        }
        w.step();
        if t < 900 {
            let glowing = (0..30).rev().find(|d| w.temperature(CellPos::new(64 + d, 30)).unwrap() >= 480).unwrap_or(0);
            furthest_glow = furthest_glow.max(glowing);
        }
    }
    assert!(furthest_glow >= 12, "the glow spread out through the rock, to {furthest_glow} (the gun reached 8)");
    let warm = w.chunks().flat_map(|c| c.cells()).filter(|c| c.heat != 0).count();
    assert_eq!(warm, 0, "all of it cooled back to ambient");
}

/// A heat gun held on rock: once what's under it is as hot as it gets, its
/// heat goes on soaking out through the rock round it, the glow spreading
/// further the longer it's held; let go, it all cools and sleeps.
#[test]
fn heat_held_on_rock_keeps_spreading() {
    let mut w = boxed_world(3, 2, 32);
    fill(&mut w, "stone", 1, 191, 1, 100);
    let c = CellPos::new(96, 60);
    let glow = |w: &World| (0..90).rev().find(|d| w.temperature(c.offset(*d, 0)).is_some_and(|t| t >= 480)).unwrap_or(0);
    let mut at = Vec::new();
    for t in 1..=2400 {
        w.apply_edit(&WorldEdit::Heat { center: c, radius: 8, amount: 60 });
        w.step();
        if t % 600 == 0 {
            at.push(glow(&w));
        }
    }
    assert!(at.windows(2).all(|p| p[1] > p[0]) && at[3] >= 22, "held 10, 20, 30, 40 s, it glowed out to {at:?}");
    run_until_asleep(&mut w, 30_000);
    assert_eq!(w.chunks().flat_map(|ch| ch.cells()).filter(|x| x.heat != 0).count(), 0, "let go, it all cooled");
}

/// Rock melted is magma: it gives up its heat and crusts into basalt. The
/// world's lava is fed: it stays lava.
#[test]
fn melted_rock_crusts_into_basalt_and_lava_stays_lava() {
    let mut w = boxed_world(1, 1, 31);
    let m = w.materials().clone();
    fill(&mut w, "stone", 1, 63, 1, 30);
    fill(&mut w, "lava", 50, 60, 20, 30);
    w.apply_edit(&WorldEdit::Heat { center: CellPos::new(20, 15), radius: 5, amount: 2500 });
    for _ in 0..30 {
        w.step();
    }
    let melted = count(&w, m.expect_id("magma"));
    assert!(melted > 20, "the rock melted into magma ({melted})");
    for _ in 0..3_000 {
        w.step();
    }
    assert_eq!(count(&w, m.expect_id("magma")), 0, "the magma crusted over");
    assert!(count(&w, m.expect_id("basalt")) >= melted / 2, "into basalt");
    assert!(count(&w, m.expect_id("lava")) >= 90, "the lava's still lava");
}

#[test]
fn water_boils_and_freezes() {
    let mut w = boxed_world(1, 1, 23);
    let m = w.materials().clone();
    fill(&mut w, "water", 10, 20, 1, 6);
    fill(&mut w, "water", 40, 50, 1, 6);
    // A heat gun held on one, the freeze on the other, a second: the heat it
    // takes to boil (and to freeze) gone in, it boils (and freezes).
    for _ in 0..60 {
        w.apply_edit(&WorldEdit::Heat { center: CellPos::new(15, 3), radius: 6, amount: 60 });
        w.apply_edit(&WorldEdit::Heat { center: CellPos::new(45, 3), radius: 6, amount: -30 });
        w.step();
    }
    assert!(count(&w, m.expect_id("steam")) > 10, "boiled");
    assert!(count(&w, m.expect_id("ice")) > 10, "froze");
    // In a 15 °C world the ice melts again.
    // Ice in a 15 °C room melts over a minute or so.
    for _ in 0..12_000 {
        w.step();
    }
    assert_eq!(count(&w, m.expect_id("ice")), 0, "ice melted back");
}

#[test]
fn blood_boils_and_freezes_like_water() {
    let mut w = boxed_world(1, 1, 25);
    let m = w.materials().clone();
    fill(&mut w, "blood", 10, 20, 1, 6);
    fill(&mut w, "blood", 40, 50, 1, 6);
    // A heat gun held on one, the freeze on the other, a second: the heat it
    // takes to boil (and to freeze) gone in, it boils (and freezes).
    for _ in 0..60 {
        w.apply_edit(&WorldEdit::Heat { center: CellPos::new(15, 3), radius: 6, amount: 60 });
        w.apply_edit(&WorldEdit::Heat { center: CellPos::new(45, 3), radius: 6, amount: -30 });
        w.step();
    }
    assert!(count(&w, m.expect_id("blood_steam")) > 10, "boiled");
    assert!(count(&w, m.expect_id("frozen_blood")) > 10, "froze");
    // Ice in a 15 °C room melts over a minute or so.
    for _ in 0..12_000 {
        w.step();
    }
    assert_eq!(count(&w, m.expect_id("frozen_blood")), 0, "thawed");
    assert_eq!(count(&w, m.expect_id("blood_steam")), 0, "the haze settled");
    assert!(count(&w, m.expect_id("blood")) > 40, "most came back down as blood");
}

#[test]
fn wood_catches_fire_from_heat_alone() {
    let mut w = boxed_world(1, 1, 24);
    fill(&mut w, "wood", 10, 30, 1, 10);
    w.apply_edit(&WorldEdit::Heat { center: CellPos::new(20, 5), radius: 3, amount: 400 });
    for _ in 0..10 {
        w.step();
    }
    assert!(burning(&w) > 0, "hot wood started burning");
}

/// The climate varies across the world too (biomes): the same water freezes
/// in a cold column and stays water in a mild one.
#[test]
fn water_freezes_in_a_cold_column_only() {
    let mut w = boxed_world(2, 1, 26);
    let mut climate = platypus_sim::Climate { surface_temp: 5, column_width: 64, ..Default::default() };
    climate.columns[1] = -15; // x 64..127: -10 °C
    w.set_climate(climate);
    fill(&mut w, "stone", 1, 127, 1, 4);
    for x in [19, 44, 83, 108] {
        fill(&mut w, "stone", x, x + 1, 4, 12); // pool walls
    }
    fill(&mut w, "water", 20, 44, 4, 8);
    fill(&mut w, "water", 84, 108, 4, 8);
    for _ in 0..12_000 {
        w.step();
    }
    let ice = w.materials().expect_id("ice");
    let frozen = |x0: i32| (x0..x0 + 24).flat_map(|x| (4..8).map(move |y| (x, y))).filter(|&(x, y)| w.get(CellPos::new(x, y)).unwrap().material == ice).count();
    assert_eq!(frozen(20), 0, "the mild column stays water");
    assert!(frozen(84) > 60, "the cold column froze ({} of 96)", frozen(84));
}

#[test]
fn snow_depends_on_climate() {
    for (temp, survives) in [(-10, true), (15, false)] {
        let mut w = boxed_world(1, 1, 25);
        w.set_climate(platypus_sim::Climate { surface_temp: temp, ..Default::default() });
        let snow = w.materials().expect_id("snow");
        for x in 10..20 {
            w.set(CellPos::new(x, 1), Cell::new(snow, 0)); // at ambient
        }
        // Snow at 15 °C melts over a few seconds (latent heat); give it a minute.
        for _ in 0..3_600 {
            w.step();
        }
        assert_eq!(count(&w, snow) > 0, survives, "snow at {temp} °C");
    }
}

#[test]
fn hot_shrapnel_cools_before_it_rains_down_but_lava_stays_hot() {
    let mut w = boxed_world(1, 2, 42);
    let m = w.materials().clone();
    for (x, material, heat) in [(14.0, "stone", 450), (36.0, "lava", 1200)] {
        let mut cell = Cell::new(m.expect_id(material), 0);
        cell.heat = heat;
        w.emit(Particle::new([x, 110.0], [0.0, 0.0], cell, 150, Landing::Settle));
    }
    for _ in 0..21 {
        w.step();
    }
    let heat = |mat| w.particles().iter().find(|p| p.cell.material == m.expect_id(mat)).unwrap().cell.heat;
    assert!(heat("stone") < 40);
    assert_eq!(heat("lava"), 1200);
}

#[test]
fn stray_methane_burns_without_blasting_even_beside_a_sealed_reservoir() {
    for seed in 0..16 {
        let mut w = boxed_world(2, 1, seed);
        fill(&mut w, "stone", 1, 127, 1, 63);
        fill(&mut w, "methane", 62, 66, 30, 33);
        fill(&mut w, "methane", 60, 70, 35, 45);
        w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(63, 31), radius: 0 });
        let mut flashed = 0;
        for _ in 0..12 {
            let s = w.step();
            flashed += s.flashed.len();
            assert!(s.detonated.is_empty(), "tiny wisp blasted on seed {seed}");
        }
        assert!(flashed > 0);
    }
}

#[test]
fn a_methane_pocket_goes_up_in_a_chain_of_explosions() {
    let mut w = boxed_world(3, 2, 26);
    fill(&mut w, "stone", 1, 191, 1, 127);
    let m = w.materials().clone();
    // Carve a long sealed cavity and fill it with gas.
    fill(&mut w, "methane", 30, 160, 50, 70);
    let stone_before = count(&w, m.expect_id("stone"));
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(31, 60), radius: 2 });
    let mut reported = 0;
    for _ in 0..600 {
        reported += w.step().detonated.len();
    }
    let methane_left = count(&w, m.expect_id("methane"));
    let blasted = stone_before - count(&w, m.expect_id("stone"));
    assert!(methane_left < 200, "the pocket burned through ({methane_left} left)");
    assert!(blasted > 1_000, "chain of explosions tore up the rock ({blasted} cells)");
    // The game shakes the camera for each one.
    assert!(reported >= 3, "detonations are reported ({reported})");
}

/// Gas going up is reported cell by cell as it flashes (the game's
/// whoomph, what bodies feel of it): all of a pocket, from the edit that
/// lit it and the burning that spread.
#[test]
fn gas_flashing_into_flame_is_reported() {
    let mut w = boxed_world(3, 2, 26);
    fill(&mut w, "stone", 1, 191, 1, 127);
    let m = w.materials().clone();
    fill(&mut w, "firedamp", 30, 160, 50, 70);
    let gas = count(&w, m.expect_id("firedamp"));
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(31, 60), radius: 2 });
    let mut flashed = 0;
    for _ in 0..600 {
        let step = w.step();
        assert!(step.detonated.is_empty() && step.explosions.is_empty());
        assert!(step.flashed.iter().all(|&(_, id)| id == m.expect_id("firedamp")));
        let exposure = w.exposure(CellPos::new(31, 51), CellPos::new(159, 69));
        assert!(exposure.flames <= 0.08 && exposure.heat == 0.0);
        flashed += step.flashed.len();
    }
    assert!(count(&w, m.expect_id("firedamp")) < 50, "it burned through");
    assert!(flashed * 10 > gas * 7, "{flashed} of {gas} cells reported flashing");
}

#[test]
fn a_blue_flash_can_relay_to_explosive_gas_but_not_through_rock() {
    for sealed in [true, false] {
        let mut w = boxed_world(3, 2, 26);
        fill(&mut w, "stone", 1, 191, 1, 127);
        fill(&mut w, "firedamp", 30, 80, 50, 70);
        fill(&mut w, "methane", if sealed { 82 } else { 79 }, 130, 50, 70);
        w.ignite_gas(CellPos::new(31, 60));
        let mut blasts = 0;
        for _ in 0..160 {
            blasts += w.step().detonated.len();
        }
        assert_eq!(blasts > 0, !sealed);
    }
}

/// Every non-loose solid cell must be held up (edge-connected to the floor
/// row or a wall through what bears weight: solids, and the powder, liquid
/// and rubble a fallen log may lie on); returns the ones that aren't.
fn floating_solids(w: &World, x0: i32, x1: i32, y1: i32) -> Vec<(i32, i32)> {
    use platypus_sim::Kind;
    use platypus_sim::cell::flags::LOOSE;
    let m = w.materials();
    let solid = |x: i32, y: i32| w.get(CellPos::new(x, y)).is_some_and(|c| m.phys(c.material).kind == Kind::Static && c.flags & LOOSE == 0);
    let holds = |x: i32, y: i32| w.get(CellPos::new(x, y)).is_some_and(|c| !c.is_air() && matches!(m.phys(c.material).kind, Kind::Static | Kind::Powder | Kind::Liquid));
    let mut attached = std::collections::HashSet::new();
    let mut stack: Vec<(i32, i32)> = (x0..x1).map(|x| (x, 0)).filter(|&(x, y)| solid(x, y)).collect();
    while let Some((x, y)) = stack.pop() {
        if !attached.insert((x, y)) {
            continue;
        }
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (nx, ny) = (x + dx, y + dy);
            if nx >= x0 && nx < x1 && ny >= 0 && ny < y1 && holds(nx, ny) && !attached.contains(&(nx, ny)) {
                stack.push((nx, ny));
            }
        }
    }
    (x0..x1).flat_map(|x| (0..y1).map(move |y| (x, y))).filter(|&(x, y)| solid(x, y) && !attached.contains(&(x, y))).collect()
}

#[test]
fn a_burning_tree_leaves_nothing_floating() {
    let mut w = boxed_world(2, 2, 30);
    // Trunk, two branches, and twigs hanging off them.
    fill(&mut w, "wood", 62, 66, 1, 70);
    fill(&mut w, "wood", 40, 62, 50, 53);
    fill(&mut w, "wood", 66, 90, 60, 63);
    for x in (42..60).step_by(4) {
        fill(&mut w, "wood", x, x + 1, 53, 58);
    }
    for x in (68..88).step_by(3) {
        fill(&mut w, "wood", x, x + 1, 55, 60);
    }
    // Single-pixel twigs touching the branches only by a corner.
    for x in (70..88).step_by(5) {
        for k in 0..6 {
            fill(&mut w, "wood", x + k, x + k + 1, 63 + k, 64 + k);
        }
    }
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(64, 30), radius: 3 });
    // (Until it's burnt out: what the last flames leave is checked last.)
    let fire = w.materials().expect_id("fire");
    for t in 0..12_000 {
        w.step();
        if t > 4_000 && burning(&w) == 0 && count(&w, fire) == 0 && w.bodies().is_empty() {
            break;
        }
    }
    for _ in 0..60 {
        w.step();
    }
    let floating = floating_solids(&w, 1, 127, 127);
    assert!(floating.is_empty(), "{} solid cells left floating, e.g. {:?}", floating.len(), &floating[..floating.len().min(5)]);
}

// ---- particles --------------------------------------------------------------

fn run_until_landed(w: &mut World, max_ticks: usize) {
    for _ in 0..max_ticks {
        if w.particles().is_empty() {
            return;
        }
        w.step();
    }
    panic!("{} particles still flying after {max_ticks} ticks", w.particles().len());
}

#[test]
fn a_splash_lands_as_real_cells() {
    let mut w = boxed_world(2, 2, 40);
    let water = w.materials().expect_id("water");
    w.splash([64.0, 60.0], water, 200, 2.5);
    assert_eq!(w.particles().len(), 200);
    run_until_landed(&mut w, 400);
    assert_eq!(count(&w, water), 200, "every drop became a water cell");
}

#[test]
fn blast_debris_lands_as_loose_rubble() {
    let mut w = boxed_world(3, 2, 41);
    fill(&mut w, "stone", 1, 191, 1, 40);
    let stone = w.materials().expect_id("stone");
    w.apply_edit(&WorldEdit::Explode { center: CellPos::new(96, 39), radius: 16, power: 100 });
    assert!(w.particles().len() > 50, "the blast threw debris and sparks");
    run_until_landed(&mut w, 600);
    run_until_asleep(&mut w, 3_000);
    let loose = w.chunks().flat_map(|c| c.cells()).filter(|c| c.material == stone && c.flags & platypus_sim::cell::flags::LOOSE != 0).count();
    assert!(loose > 20, "debris piled up as loose rubble ({loose})");
    assert!(floating_solids(&w, 1, 191, 127).is_empty(), "nothing floating");
}

#[test]
fn particles_leaving_the_loaded_world_disappear() {
    let mut w = boxed_world(1, 1, 42);
    let sand = w.materials().expect_id("sand");
    let cell = w.materials().spawn(sand, &mut Rng::seeded(&[1]));
    // Straight up and out of the only loaded chunk.
    w.emit(Particle::new([32.0, 60.0], [0.0, 7.0], cell, 500, Landing::Settle));
    run_until_landed(&mut w, 100);
    assert_eq!(count(&w, sand), 0);
}

#[test]
fn embers_set_fire_where_they_land() {
    let mut w = boxed_world(1, 1, 43);
    fill(&mut w, "wood", 20, 40, 1, 5);
    let wood = w.materials().expect_id("wood");
    let ember = Cell::new(wood, 0);
    // Each has a chance (and some go out on the way): a shower lights it.
    for i in 0..20 {
        w.emit(Particle::new([21.5 + i as f32, 12.0], [0.0, 0.0], ember, 200, Landing::Ember));
    }
    run_until_landed(&mut w, 200);
    assert!(burning(&w) > 0, "the embers lit the wood");
}

#[test]
fn mining_dust_is_only_visual() {
    let mut w = boxed_world(1, 1, 44);
    fill(&mut w, "dirt", 20, 44, 1, 20);
    let dirt = w.materials().expect_id("dirt");
    let before = count(&w, dirt) as u32;
    let mut removed = 0;
    for _ in 0..200 {
        let r = w.apply_edit(&WorldEdit::Mine { center: CellPos::new(32, 12), radius: 5, power: 6, max_hardness: 200, back: false });
        removed += r.removed.iter().map(|&(_, n)| n).sum::<u32>();
        w.step();
    }
    run_until_landed(&mut w, 200);
    assert!(removed > 50);
    assert_eq!(count(&w, dirt) as u32, before - removed, "dust never became dirt");
}

// ---- background layer, plants, wind -----------------------------------------

fn fill_bg(w: &mut World, name: &str, x0: i32, x1: i32, y0: i32, y1: i32) {
    let id = w.materials().expect_id(name);
    let mut rng = Rng::seeded(&[x0 as u64, y0 as u64, 7]);
    for x in x0..x1 {
        for y in y0..y1 {
            let c = w.materials().spawn(id, &mut rng);
            w.set_bg(CellPos::new(x, y), c);
        }
    }
}

fn count_bg(world: &World, id: MaterialId) -> usize {
    world.chunks().flat_map(|c| c.background()).filter(|c| c.material == id).count()
}

/// A charred trunk (charcoal in the background, as a burnt forest's) cut
/// through near its foot: what's over the cut comes down, as a tree's
/// would, and ends as charcoal in the playfield; the stump stays. Rock
/// behind a cave (a wall) cut the same way stays where it is.
#[test]
fn a_charred_trunk_cut_off_from_the_ground_comes_down() {
    let mut w = boxed_world(3, 3, 5);
    anchor(&mut w);
    let m = mats();
    let (charcoal, stone) = (m.expect_id("charcoal"), m.expect_id("stone"));
    assert!(m.phys(charcoal).remains && !m.phys(stone).remains && !m.phys(m.expect_id("wood")).remains);
    fill_bg(&mut w, "charcoal", 60, 80, 0, 70);
    fill_bg(&mut w, "stone", 120, 140, 0, 70);
    for x in [60, 120] {
        for dx in 0..20 {
            for y in 8..14 {
                w.set_bg(CellPos::new(x + dx, y), Cell::AIR);
            }
        }
        w.loosen_background(CellPos::new(x + 10, 11), 12);
    }
    let high = |w: &World, mat: MaterialId, x0: i32| (x0..x0 + 20).flat_map(|x| (14..70).map(move |y| CellPos::new(x, y))).filter(|&p| w.get_bg(p).is_some_and(|c| c.material == mat)).count();
    assert_eq!(high(&w, stone, 120), 20 * 56, "a wall hangs where it is");
    assert_eq!(high(&w, charcoal, 60), 0, "the trunk over the cut left the background at once");
    assert_eq!(w.bodies().len(), 1, "as one piece");
    for _ in 0..900 {
        w.step();
    }
    assert!(w.bodies().is_empty(), "it came to rest");
    assert_eq!(count_bg(&w, charcoal), 20 * 8, "the stump stays");
    assert!(count(&w, charcoal) > 20 * 56 * 8 / 10, "and lies as charcoal in the playfield: {}", count(&w, charcoal));
}

/// Background cells not connected (by edges, through background) to one that
/// rests against solid playfield.
fn floating_background(w: &World) -> Vec<CellPos> {
    let m = w.materials();
    let solid_front = |p: CellPos| {
        w.get(p).is_some_and(|c| matches!(m.phys(c.material).kind, platypus_sim::Kind::Static | platypus_sim::Kind::Powder) && c.flags & platypus_sim::cell::flags::LOOSE == 0)
    };
    let all: Vec<CellPos> = w
        .chunks()
        .flat_map(|c| (0..CHUNK_AREA).filter(move |&i| !c.background()[i].is_air()).map(move |i| c.pos.origin().offset((i % 64) as i32, (i / 64) as i32)))
        .collect();
    let set: std::collections::HashSet<CellPos> = all.iter().copied().collect();
    let mut held: std::collections::HashSet<CellPos> = std::collections::HashSet::new();
    let mut stack: Vec<CellPos> = all.iter().copied().filter(|&p| solid_front(p)).collect();
    while let Some(p) = stack.pop() {
        if !held.insert(p) {
            continue;
        }
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let q = p.offset(dx, dy);
            if set.contains(&q) && !held.contains(&q) {
                stack.push(q);
            }
        }
    }
    all.into_iter().filter(|p| !held.contains(p)).collect()
}

/// A background tree: trunk rooted behind the stone floor, a crown of leaves.
fn plant_tree(w: &mut World, x: i32) {
    fill_bg(w, "wood", x - 2, x + 2, 0, 60);
    fill_bg(w, "wood", x - 14, x + 14, 44, 46);
    fill_bg(w, "leaves", x - 16, x + 16, 46, 58);
}

/// Melt water frozen in a burning crown (ice in the playfield, in the
/// air) held the whole tree up once its trunk had burnt through: solid
/// in front of a growth holds it only if it's on the ground itself.
#[test]
fn ice_in_its_crown_doesnt_hold_a_cut_tree_up() {
    let mut w = boxed_world(2, 2, 50);
    plant_tree(&mut w, 64);
    // (Its trunk whole, up through its crown.)
    fill_bg(&mut w, "wood", 62, 66, 0, 60);
    fill(&mut w, "ice", 60, 66, 48, 52);
    for y in 10..14 {
        for x in 60..68 {
            w.set_bg(CellPos::new(x, y), Cell::AIR);
        }
    }
    w.loosen_background(CellPos::new(64, 12), 6);
    assert!(!w.bodies().is_empty(), "it comes down");
    for _ in 0..900 {
        w.step();
    }
    let hanging = floating_background(&w);
    assert!(hanging.is_empty(), "{} background cells left hanging", hanging.len());
    let ice = w.materials().expect_id("ice");
    let up = (0..128).flat_map(|x| (30..128).map(move |y| CellPos::new(x, y))).filter(|&p| w.get(p).is_some_and(|c| c.material == ice)).count();
    assert_eq!(up, 0, "nor the ice");
}

/// A length of trunk in the playfield, in the air, with a flake of ash
/// under it (or a crumb of rubble caught in its fork): not resting.
#[test]
fn a_log_in_the_air_isnt_resting_on_a_flake_under_it() {
    let mut w = boxed_world(2, 2, 51);
    fill(&mut w, "wood", 40, 80, 60, 66);
    fill(&mut w, "wood", 40, 46, 50, 60);
    fill(&mut w, "ash", 60, 61, 59, 60);
    let wood = w.materials().expect_id("wood");
    w.loosen_fragments(CellPos::new(60, 62), 8);
    for _ in 0..600 {
        w.step();
    }
    let up = (0..128).flat_map(|x| (30..128).map(move |y| CellPos::new(x, y))).filter(|&p| w.get(p).is_some_and(|c| c.material == wood)).count();
    assert_eq!(up, 0, "it fell");
}

/// Wood of tree `tag` (`marks::tree`) in the background.
fn fill_tree(w: &mut World, tag: u8, x0: i32, x1: i32, y0: i32, y1: i32) {
    let wood = w.materials().expect_id("wood");
    for y in y0..y1 {
        for x in x0..x1 {
            let mut c = Cell::new(wood, 128);
            c.marks = platypus_sim::cell::marks::with_tree(0, tag);
            w.set_bg(CellPos::new(x, y), c);
        }
    }
}

fn count_tree(w: &World, tag: u8) -> usize {
    (0..128).flat_map(|x| (0..128).map(move |y| CellPos::new(x, y))).filter(|&p| w.get_bg(p).is_some_and(|c| !c.is_air() && platypus_sim::cell::marks::tree(c) == tag)).count()
}

/// Two trees whose limbs cross are one mass of wood, but each stands on
/// its own roots: one cut through comes down, though its limb lies on
/// the other's trunk (and runs on behind it); the other stands.
#[test]
fn a_cut_tree_isnt_held_up_by_the_tree_its_limb_crosses() {
    let mut w = boxed_world(2, 2, 50);
    // (One, its limb out to the right; the other's trunk over that.)
    fill_tree(&mut w, 1, 38, 43, 0, 60);
    fill_tree(&mut w, 1, 26, 92, 44, 47);
    fill_tree(&mut w, 2, 68, 73, 0, 70);
    let (one, other) = (count_tree(&w, 1), count_tree(&w, 2));
    // Whole, a look at them finds nothing loose: the limb's far end is
    // held, through the trunk it runs behind.
    w.loosen_background(CellPos::new(80, 45), 6);
    assert!(w.bodies().is_empty(), "nothing comes away from two whole trees");
    assert_eq!((count_tree(&w, 1), count_tree(&w, 2)), (one, other));
    for y in 10..14 {
        for x in 36..45 {
            w.set_bg(CellPos::new(x, y), Cell::AIR);
        }
    }
    w.loosen_background(CellPos::new(40, 12), 6);
    assert_eq!(w.bodies().len(), 1, "the cut one comes down");
    assert_eq!(count_tree(&w, 2), other, "the other stands, whole");
    // (All of it over the cut: its far end too. Its stump stays.)
    assert_eq!(count_tree(&w, 1), 5 * 10, "only its stump is left");
}

/// A tree cut through comes down whole (no axe: no logs), and where its
/// thin limbs strike the ground they snap off it; its trunk doesn't
/// break, and next to none of its wood is lost (the splinters).
#[test]
fn a_falling_trees_thin_limbs_snap_and_its_trunk_holds() {
    let mut w = boxed_world(4, 3, 52);
    let wood = w.materials().expect_id("wood");
    // A trunk ten wide, leaning a little (it falls to the right), thin
    // limbs out from it up its length.
    fill_bg(&mut w, "wood", 60, 70, 0, 90);
    fill_bg(&mut w, "wood", 70, 74, 60, 90);
    for y in [40, 55, 70, 85] {
        fill_bg(&mut w, "wood", 70, 110, y, y + 2);
        fill_bg(&mut w, "wood", 108, 110, y - 14, y);
    }
    let all = |w: &World| count_bg(w, wood) + w.chunks().flat_map(|c| c.cells()).filter(|c| c.material == wood).count();
    let before = all(&w);
    for y in 6..10 {
        for x in 56..80 {
            w.set_bg(CellPos::new(x, y), Cell::AIR);
        }
    }
    w.loosen_background(CellPos::new(65, 8), 8);
    // (Its larger limbs bodies of their own, jointed to its stem.)
    assert_eq!(w.bodies().iter().filter(|b| !b.jointed()).count(), 1, "it comes down, in one piece");
    let mut most = 0;
    for _ in 0..900 {
        w.step();
        most = most.max(w.bodies().len());
    }
    assert!(w.bodies().is_empty(), "and comes to rest");
    assert!(w.snapped >= 1, "a limb snapped: {}", w.snapped);
    assert!(most >= 2, "and flew on as pieces of their own");
    let after = all(&w);
    assert!(after * 100 >= before * 93, "next to no wood is lost: {before} -> {after}");
    // Its trunk is whole, however it lies: one piece of wood as big.
    let is_wood = |p: CellPos| [w.get(p), w.get_bg(p)].iter().flatten().any(|c| c.material == wood);
    let mut seen = std::collections::HashSet::new();
    let mut biggest = 0;
    for y in 10..3 * 64 {
        for x in 0..4 * 64 {
            let start = CellPos::new(x, y);
            if !is_wood(start) || !seen.insert(start) {
                continue;
            }
            let (mut stack, mut n) = (vec![start], 0);
            while let Some(p) = stack.pop() {
                n += 1;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let q = p.offset(dx, dy);
                    if q.y >= 10 && is_wood(q) && seen.insert(q) {
                        stack.push(q);
                    }
                }
            }
            biggest = biggest.max(n);
        }
    }
    let lies = biggest >= 10 * 80 * 9 / 10;
    assert!(lies, "its trunk is whole: its biggest piece {biggest} cells");
}

#[test]
fn a_background_tree_stands_on_its_own() {
    let mut w = boxed_world(2, 2, 50);
    plant_tree(&mut w, 64);
    let wood = w.materials().expect_id("wood");
    let before = count_bg(&w, wood);
    run_until_asleep(&mut w, 500);
    assert_eq!(count_bg(&w, wood), before, "nothing fell");
}

/// Step until no body is flying; returns ticks taken.
fn run_until_bodies_settle(w: &mut World, max_ticks: usize) -> usize {
    for t in 0..max_ticks {
        if w.bodies().is_empty() {
            return t;
        }
        w.step();
    }
    panic!("{} bodies still flying after {max_ticks} ticks", w.bodies().len());
}

/// Playfield cells of `id`: (count, lowest y, highest y, leftmost x, rightmost x).
fn extent(w: &World, id: MaterialId) -> (usize, i32, i32, i32, i32) {
    let mut e = (0, i32::MAX, i32::MIN, i32::MAX, i32::MIN);
    for c in w.chunks() {
        for (i, cell) in c.cells().iter().enumerate() {
            if cell.material == id {
                let p = c.pos.origin().offset((i % 64) as i32, (i / 64) as i32);
                e = (e.0 + 1, e.1.min(p.y), e.2.max(p.y), e.3.min(p.x), e.4.max(p.x));
            }
        }
    }
    e
}

#[test]
fn a_felled_tree_topples_as_one_piece_and_lies_on_the_ground_as_a_log() {
    let mut w = boxed_world(3, 2, 51);
    fill(&mut w, "stone", 1, 191, 1, 10);
    // Trunk rooted behind the stone floor, a crown. (With a crossbar branch
    // it can land propped up on the branch, like a fallen T.)
    let tree = |w: &mut World| {
        fill_bg(w, "wood", 94, 99, 1, 70);
        fill_bg(w, "leaves", 80, 113, 60, 76);
    };
    tree(&mut w);
    let (wood, leaves) = (w.materials().expect_id("wood"), w.materials().expect_id("leaves"));
    let bg_wood = count_bg(&w, wood);
    // Cut through the trunk just above the ground.
    w.apply_edit(&WorldEdit::Dig { center: CellPos::new(96, 14), radius: 4, max_hardness: 200 });
    assert_eq!(w.bodies().len(), 1, "the tree came away whole");
    assert_eq!(count_bg(&w, leaves), 0, "crown and all");
    let ticks = run_until_bodies_settle(&mut w, 900);
    assert!(ticks > 30, "it takes a while to fall ({ticks} ticks)");
    run_until_landed(&mut w, 600);

    let (logs, lo, hi, left, right) = extent(&w, wood);
    assert!(logs > (bg_wood - 50) * 6 / 10, "most of the wood lies in the playfield ({logs} of ~{bg_wood})");
    assert!(lo >= 10, "on the ground, not in it (lowest {lo})");
    assert!(hi - lo < 12, "lying down: {}x{} ", right - left, hi - lo);
    assert!(right - left > 35, "the trunk is still long ({})", right - left);
    let hanging = floating_solids(&w, 1, 191, 127);
    assert!(hanging.len() < 20, "{} wood cells hanging in the air", hanging.len());
    assert!(w.get_bg(CellPos::new(96, 5)).unwrap().material == wood, "the stump stays");
}

#[test]
fn warm_rock_underfoot_is_harmless_but_hot_water_scalds() {
    let mut w = boxed_world(1, 1, 62);
    fill(&mut w, "stone", 1, 63, 1, 10);
    // Rock heated to ~150 °C under where the body stands (as rock round
    // lava soaks heat): touched, not hot enough to burn through boots.
    for x in 20..40 {
        for y in 1..10 {
            let p = CellPos::new(x, y);
            let mut c = w.get(p).unwrap();
            c.heat = 130;
            w.set(p, c);
        }
    }
    let (lo, hi) = (CellPos::new(28, 10), CellPos::new(32, 20));
    assert_eq!(w.exposure(lo, hi).heat, 0.0, "warm rock underfoot");
    // Standing in water as hot: it scalds.
    fill(&mut w, "water", 26, 34, 10, 14);
    for x in 26..34 {
        for y in 10..14 {
            let p = CellPos::new(x, y);
            let mut c = w.get(p).unwrap();
            c.heat = 80;
            w.set(p, c);
        }
    }
    assert!(w.exposure(lo, hi).heat > 0.0, "hot water you're in");
}

#[test]
fn a_lone_speck_hanging_in_the_air_is_swept_and_falls() {
    let mut w = boxed_world(1, 1, 62);
    fill(&mut w, "stone", 1, 63, 1, 10);
    let basalt = w.materials().expect_id("basalt");
    // A drop that crusted in the air, and two alone together.
    w.set(CellPos::new(20, 40), platypus_sim::Cell::new(basalt, 0));
    w.set(CellPos::new(40, 44), platypus_sim::Cell::new(basalt, 0));
    w.set(CellPos::new(41, 44), platypus_sim::Cell::new(basalt, 0));
    for _ in 0..240 {
        w.sweep_specks(CellPos::new(32, 32), (32, 32));
        w.step();
    }
    let hanging = (11..63).flat_map(|y| (1..63).map(move |x| CellPos::new(x, y))).filter(|&p| w.get(p).is_some_and(|c| c.material == basalt) && w.get(p.offset(0, -1)).is_some_and(|c| c.is_air())).count();
    assert_eq!(hanging, 0, "they fell");
    assert_eq!(lowest(&w, basalt, 1, 63, 63), Some(10), "onto the floor");
}

/// The lowest cell of a material (or none).
fn lowest(w: &World, id: MaterialId, x0: i32, x1: i32, y1: i32) -> Option<i32> {
    (0..y1).find(|&y| (x0..x1).any(|x| w.get(CellPos::new(x, y)).is_some_and(|c| c.material == id)))
}

#[test]
fn a_gold_casting_sinks_when_the_rock_under_it_melts_into_a_pool() {
    let mut w = boxed_world(3, 2, 61);
    fill(&mut w, "stone", 1, 191, 1, 10);
    let gold = w.materials().expect_id("solid_gold");
    // A pool of water in a basin, a casting held over it on a stone shelf
    // that is then taken away (as if melted): the casting sits on water.
    fill(&mut w, "stone", 60, 62, 10, 40);
    fill(&mut w, "stone", 98, 100, 10, 40);
    fill(&mut w, "water", 62, 98, 10, 30);
    fill(&mut w, "solid_gold", 74, 86, 30, 36);
    w.apply_edit(&WorldEdit::Dig { center: CellPos::new(80, 31), radius: 0, max_hardness: 0 });
    // (The casting resting on the water now: the check its support had.)
    w.loosen_fragments(CellPos::new(80, 30), 12);
    run_until_bodies_settle(&mut w, 900);
    for _ in 0..120 {
        w.step();
    }
    let bottom = lowest(&w, gold, 62, 98, 60).expect("the gold is still there");
    assert!(bottom <= 12, "it sank to the bottom of the pool (lowest at {bottom})");
}

#[test]
fn a_log_afloat_falls_when_the_water_drains_from_under_it() {
    let mut w = boxed_world(3, 2, 61);
    fill(&mut w, "stone", 1, 191, 1, 10);
    let wood = w.materials().expect_id("wood");
    fill(&mut w, "stone", 60, 62, 10, 50);
    fill(&mut w, "stone", 98, 100, 10, 50);
    fill(&mut w, "water", 62, 98, 10, 30);
    fill(&mut w, "wood", 70, 90, 30, 34);
    w.loosen_fragments(CellPos::new(80, 30), 12);
    for _ in 0..60 {
        w.step();
    }
    assert!(lowest(&w, wood, 62, 98, 60).is_some_and(|y| y >= 28), "it floats");
    // Drained (the water gone: let out below).
    for x in 62..98 {
        for y in 10..30 {
            w.set(CellPos::new(x, y), platypus_sim::Cell::AIR);
        }
    }
    run_until_bodies_settle(&mut w, 900);
    for _ in 0..120 {
        w.step();
    }
    let bottom = lowest(&w, wood, 62, 98, 60).expect("the log is still there");
    assert!(bottom <= 12, "it fell to the basin's floor (lowest at {bottom})");
}

#[test]
fn an_axe_fells_a_tree_whose_branches_touch_its_neighbours() {
    let mut w = boxed_world(3, 2, 57);
    fill(&mut w, "stone", 1, 191, 1, 10);
    let wood = w.materials().expect_id("wood");
    // Two trunks, a branch of the left one reaching into the right one's.
    fill_bg(&mut w, "wood", 60, 66, 1, 70);
    fill_bg(&mut w, "wood", 120, 126, 1, 70);
    fill_bg(&mut w, "wood", 66, 120, 50, 53);
    // An axe through the left trunk, block by block (the blocks over
    // cells 60..66, a block up off the ground).
    use platypus_sim::BLOCK;
    for bx in 60 / BLOCK..=65 / BLOCK {
        w.apply_edit(&WorldEdit::MineBlock { block: CellPos::new(bx, 12 / BLOCK + 1), power: 50, max_hardness: 100, back: true });
    }
    assert_eq!(w.bodies().len(), 1, "it came away");
    assert_eq!(w.get_bg(CellPos::new(123, 40)).map(|c| c.material), Some(wood), "the neighbour stands");
    assert_eq!(w.get_bg(CellPos::new(115, 51)).map(|c| c.material), Some(wood), "with its share of the branch");
}

/// Felled by an axe, a tree tips, cracks up from the cut into logs, its
/// crown bursting; every log comes to rest as loot (`take_logged`): all
/// the wood above the cut, none left as cells to chop again. The stump
/// stays.
#[test]
fn an_axe_felled_tree_cracks_into_logs_that_come_to_rest_as_loot() {
    let mut w = boxed_world(3, 2, 58);
    anchor(&mut w);
    fill(&mut w, "stone", 1, 191, 1, 10);
    let (wood, leaves) = (w.materials().expect_id("wood"), w.materials().expect_id("leaves"));
    fill_bg(&mut w, "wood", 94, 99, 1, 70);
    fill_bg(&mut w, "wood", 80, 113, 50, 52);
    fill_bg(&mut w, "leaves", 76, 117, 60, 78);
    let before = count_bg(&w, wood);
    use platypus_sim::BLOCK;
    let row = 12 / BLOCK + 1;
    let mut cut = 0;
    for bx in 94 / BLOCK..=99 / BLOCK {
        let r = w.apply_edit(&WorldEdit::MineBlock { block: CellPos::new(bx, row), power: 50, max_hardness: 100, back: true });
        cut += r.removed.iter().filter(|(m, _)| *m == wood).map(|&(_, n)| n).sum::<u32>() as usize;
    }
    assert_eq!(w.bodies().len(), 1, "it came away whole, to begin with");
    assert!(w.bodies()[0].logging(), "cracking into logs");
    let mut most_logs = 0;
    let mut loot = 0usize;
    for _ in 0..900 {
        w.step();
        most_logs = most_logs.max(w.bodies().iter().filter(|b| b.log).count());
        for l in w.take_logged() {
            loot += l.loot.iter().filter(|(m, _)| *m == wood).map(|&(_, n)| n).sum::<u32>() as usize;
        }
        if w.bodies().is_empty() {
            break;
        }
    }
    assert!(w.bodies().is_empty(), "every log came to rest");
    assert!((4..=24).contains(&most_logs), "it cracked into a handful of logs ({most_logs})");
    let stump = count_bg(&w, wood);
    assert_eq!(loot + stump + cut, before, "all the wood: {loot} as loot, {stump} the stump, {cut} cut ({before})");
    assert!(loot > before / 2, "most of it as loot ({loot} of {before})");
    assert_eq!(count(&w, wood), 0, "no log left lying as cells");
    assert_eq!(count_bg(&w, leaves), 0, "the crown burst");
    assert!(w.get_bg(CellPos::new(96, 5)).unwrap().material == wood, "the stump stays");
}

#[test]
fn an_axe_fells_a_trunk_buried_on_its_high_side() {
    let mut w = boxed_world(3, 2, 57);
    fill(&mut w, "stone", 1, 191, 1, 10);
    // The ground rises on the trunk's right: its right half buried to 20.
    fill(&mut w, "dirt", 63, 191, 10, 20);
    fill_bg(&mut w, "wood", 54, 72, 1, 80);
    // Everything an axe can reach in the block row over the ground, below
    // where the dirt reaches (the left half, in the open).
    use platypus_sim::BLOCK;
    assert!(2 * BLOCK <= 20, "the row's under the dirt's top");
    for bx in 54 / BLOCK..=62 / BLOCK {
        w.apply_edit(&WorldEdit::MineBlock { block: CellPos::new(bx, 1), power: 50, max_hardness: 100, back: true });
    }
    assert_eq!(w.bodies().len(), 1, "cut as far as it reaches, it snaps");
}

#[test]
fn a_felled_tree_is_not_held_up_by_its_neighbours_crown() {
    let mut w = boxed_world(3, 2, 57);
    fill(&mut w, "stone", 1, 191, 1, 10);
    let (wood, leaves) = (w.materials().expect_id("wood"), w.materials().expect_id("leaves"));
    // Two trees whose crowns overlap.
    fill_bg(&mut w, "wood", 60, 65, 1, 70);
    fill_bg(&mut w, "wood", 110, 115, 1, 70);
    fill_bg(&mut w, "leaves", 40, 136, 60, 80);
    fill_bg(&mut w, "wood", 60, 65, 60, 70);
    fill_bg(&mut w, "wood", 110, 115, 60, 70);
    let crown = count_bg(&w, leaves);
    w.apply_edit(&WorldEdit::Dig { center: CellPos::new(62, 14), radius: 4, max_hardness: 200 });
    assert_eq!(w.bodies().len(), 1, "the cut tree falls");
    run_until_bodies_settle(&mut w, 900);
    run_until_landed(&mut w, 600);
    run_until_asleep(&mut w, 2_000);
    assert!(w.get_bg(CellPos::new(112, 65)).unwrap().material == wood, "the other tree still stands");
    let kept = count_bg(&w, leaves);
    assert!(kept > crown / 5 && kept < crown * 4 / 5, "the crown was shared out ({kept} of {crown})");
    let hanging = floating_background(&w);
    assert!(hanging.is_empty(), "{} background cells hanging", hanging.len());
}

#[test]
fn felling_is_deterministic() {
    let run = || {
        let mut w = boxed_world(3, 2, 55);
        fill(&mut w, "stone", 1, 191, 1, 10);
        fill_bg(&mut w, "wood", 90, 95, 1, 80);
        fill_bg(&mut w, "wood", 95, 120, 60, 62);
        w.apply_edit(&WorldEdit::Dig { center: CellPos::new(92, 14), radius: 4, max_hardness: 200 });
        let mut trace = Vec::new();
        for _ in 0..300 {
            w.step();
            trace.extend(w.bodies().iter().map(|b| (b.pos[0].to_bits(), b.pos[1].to_bits(), b.rot[0].to_bits())));
        }
        trace
    };
    let a = run();
    assert!(!a.is_empty(), "something fell");
    assert_eq!(a, run());
}

#[test]
fn a_small_branch_still_drops_as_rubble() {
    // Also guards the ground check: the trunk above the cut once came away
    // as a body because cells proven grounded were skipped as "seen".
    let mut w = boxed_world(2, 2, 56);
    fill(&mut w, "stone", 1, 127, 1, 10);
    fill_bg(&mut w, "wood", 60, 64, 1, 60);
    fill_bg(&mut w, "wood", 64, 76, 40, 42); // 24 cells
    w.apply_edit(&WorldEdit::Dig { center: CellPos::new(65, 41), radius: 1, max_hardness: 200 });
    assert!(w.bodies().is_empty());
    run_until_landed(&mut w, 400);
    assert!(count(&w, w.materials().expect_id("wood")) > 10, "it fell as rubble");
}

#[test]
fn a_forest_fire_burns_through_the_background_and_leaves_nothing_hanging() {
    let mut w = boxed_world(3, 2, 52);
    // Crowns touching: fire spreads through the canopy (embers alone
    // seldom carry it across a gap).
    plant_tree(&mut w, 40);
    plant_tree(&mut w, 72);
    plant_tree(&mut w, 104);
    let leaves = w.materials().expect_id("leaves");
    // A crown fire (a spark on a trunk may just fizzle).
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(40, 52), radius: 3 });
    for _ in 0..8_000 {
        w.step();
    }
    assert!(count_bg(&w, leaves) < 150, "the canopy burned ({} leaves left)", count_bg(&w, leaves));
    let hanging = floating_background(&w);
    assert!(hanging.is_empty(), "{} background cells left hanging, e.g. {:?}", hanging.len(), &hanging[..hanging.len().min(5)]);
    assert_eq!(burning(&w), 0, "the fire burned out");
}

#[test]
fn a_burnt_wooden_wall_leaves_no_scraps_hanging() {
    // A house's back wall of planks with windows and a door, on a stone
    // floor, set alight: fire spreads cell to cell and can leave the last
    // few unlit, and a built wall never falls; what's left alone comes
    // apart with the fire beside it.
    let mut w = boxed_world(3, 2, 57);
    fill(&mut w, "stone", 1, 191, 1, 10);
    fill_bg(&mut w, "planks", 40, 150, 10, 50);
    for (x0, x1, y0, y1) in [(50, 60, 25, 35), (80, 92, 10, 26), (110, 118, 30, 40), (130, 140, 20, 28)] {
        for x in x0..x1 {
            for y in y0..y1 {
                w.set_bg(CellPos::new(x, y), Cell::AIR);
            }
        }
    }
    let planks = w.materials().expect_id("planks");
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(70, 30), radius: 4 });
    for _ in 0..12_000 {
        w.step();
    }
    assert!(count_bg(&w, planks) < 400, "the wall burned ({} left)", count_bg(&w, planks));
    let lone: Vec<CellPos> = (0..192)
        .flat_map(|x| (0..128).map(move |y| CellPos::new(x, y)))
        .filter(|&p| w.get_bg(p).is_some_and(|c| c.material == planks))
        .filter(|&p| [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)].iter().filter(|&&(dx, dy)| w.get_bg(p.offset(dx, dy)).is_some_and(|c| !c.is_air())).count() <= 1)
        .collect();
    assert!(lone.is_empty(), "{} scraps of wall hanging alone, e.g. {:?}", lone.len(), &lone[..lone.len().min(5)]);
}

#[test]
fn a_wet_forest_is_slow_to_burn() {
    // The same canopy fire, on dry land and on soaked (the world clock's
    // wetness, `Climate::wet`): the wet one loses much less.
    let burnt = |wet: u8| {
        let mut w = boxed_world(3, 2, 52);
        let mut climate = w.climate();
        climate.wet = [wet; platypus_sim::climate::WET_COLUMNS];
        w.set_climate(climate);
        plant_tree(&mut w, 40);
        plant_tree(&mut w, 72);
        plant_tree(&mut w, 104);
        let leaves = w.materials().expect_id("leaves");
        let before = count_bg(&w, leaves);
        w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(40, 52), radius: 3 });
        for _ in 0..3_000 {
            w.step();
        }
        before - count_bg(&w, leaves)
    };
    // (Crowns touching, a big fire pushes through even so: slower.)
    let (dry, soaked) = (burnt(0), burnt(255));
    assert!((soaked as f32) < dry as f32 * 0.6, "soaked {soaked} leaves burnt, dry {dry}");
}

#[test]
fn tall_grass_is_crushed_by_sand_and_withers_without_ground() {
    let mut w = boxed_world(1, 1, 53);
    let m = w.materials().clone();
    let (grass, sand) = (m.expect_id("tall_grass"), m.expect_id("sand"));
    fill(&mut w, "dirt", 1, 63, 1, 10);
    fill(&mut w, "tall_grass", 10, 50, 10, 16);
    run_until_asleep(&mut w, 200);
    let start = count(&w, grass);
    assert_eq!(start, 40 * 6, "grass stands on dirt");
    // Dig out the ground under the left part: those blades wither.
    w.apply_edit(&WorldEdit::Dig { center: CellPos::new(15, 5), radius: 5, max_hardness: 100 });
    // Pour sand on the right part: it crushes the grass it lands on.
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(42, 30), radius: 5, material: sand, overwrite: false });
    run_until_asleep(&mut w, 3_000);
    // Columns fully undercut by the dig (its round edge leaves dirt at x=10 and 19).
    let left = (12..18).flat_map(|x| (1..30).map(move |y| (x, y))).filter(|&(x, y)| w.get(CellPos::new(x, y)).unwrap().material == grass).count();
    assert_eq!(left, 0, "unsupported grass withered");
    assert!(count(&w, grass) < start - 60, "sand crushed grass");
}

#[test]
fn wind_is_smooth_bounded_and_seeded() {
    let m = mats();
    let mut a = World::new(1, m.clone());
    let b = World::new(1, m.clone());
    let c = World::new(2, m);
    assert_eq!(a.wind(), b.wind());
    assert_ne!(a.wind(), c.wind());
    let mut last = a.wind();
    let (mut lo, mut hi) = (1.0f32, -1.0f32);
    for _ in 0..20_000 {
        a.step();
        let w = a.wind();
        assert!((-1.0..=1.0).contains(&w));
        assert!((w - last).abs() < 0.02, "wind jumps");
        lo = lo.min(w);
        hi = hi.max(w);
        last = w;
    }
    assert!(hi - lo > 0.3, "wind varies ({lo}..{hi})");
}

#[test]
fn store_roundtrips_the_background() {
    let mut w = boxed_world(1, 1, 54);
    plant_tree(&mut w, 32);
    let chunk = w.chunk(ChunkPos::new(0, 0)).unwrap();
    let back = store::decode(chunk.pos, &store::encode(chunk)).unwrap();
    assert_eq!(store::checksum(&back), store::checksum(chunk));
    assert_eq!(back.background(), chunk.background());
}

/// A meadow like the generated ones: dirt, a grass surface, tall grass
/// blades of varied height with bare gaps. Returns (world, grass cells).
fn meadow(seed: u64) -> (World, usize) {
    let mut w = boxed_world(5, 1, seed);
    fill(&mut w, "dirt", 1, 287, 1, 12);
    fill(&mut w, "grass", 1, 287, 12, 13);
    let tall = w.materials().expect_id("tall_grass");
    let mut rng = Rng::seeded(&[seed, 0x3EAD]);
    for x in 1..287 {
        let h = [0, 3, 5, 6, 8, 9, 11, 12][(rng.next_u32() % 8) as usize];
        for y in 13..13 + h {
            let c = w.materials().spawn(tall, &mut rng);
            w.set(CellPos::new(x, y), c);
        }
    }
    let n = count(&w, tall) + count(&w, w.materials().expect_id("grass"));
    (w, n)
}

/// How much of a meadow one spark burns, across seeds (sorted fractions).
fn meadow_burn_fractions(seeds: std::ops::Range<u64>) -> Vec<f32> {
    let mut out: Vec<f32> = seeds
        .map(|seed| {
            let (mut w, n) = meadow(seed);
            let (tall, grass) = (w.materials().expect_id("tall_grass"), w.materials().expect_id("grass"));
            w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(144, 14), radius: 2 });
            for _ in 0..6_000 {
                w.step();
            }
            let left = count(&w, tall) + count(&w, grass);
            1.0 - left as f32 / n as f32
        })
        .collect();
    out.sort_by(|a, b| a.total_cmp(b));
    out
}

/// Fire spread is tuned near the tipping point: one spark in a meadow sometimes
/// fizzles, usually burns a patch, rarely takes everything (SPEC §3.8).
#[test]
fn a_spark_in_a_meadow_burns_a_patch_not_the_world() {
    // 40 sparks: with 20, whether one fizzles was down to luck.
    let f = meadow_burn_fractions(300..340);
    let median = f[f.len() / 2];
    assert!(f[0] < 0.25, "some sparks fizzle: {f:?}");
    assert!((0.3..=0.75).contains(&median), "a typical spark burns a patch: median {median}");
    assert!(f.iter().filter(|&&v| v > 0.95).count() <= 3, "a spark rarely takes everything: {f:?}");
}

/// A tree catches over seconds, not instantly, and burns for a while.
#[test]
fn a_tree_fire_climbs_then_burns_for_a_while() {
    let mut w = boxed_world(2, 2, 60);
    plant_tree(&mut w, 64);
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(64, 10), radius: 2 });
    let bg_burning = |w: &World| w.chunks().flat_map(|c| c.background()).filter(|b| b.flags & platypus_sim::cell::flags::BURNING != 0).count();
    for _ in 0..60 {
        w.step();
    }
    assert!(bg_burning(&w) < 300, "one second in, the fire is still climbing ({} burning)", bg_burning(&w));
    // The standing tree burns for a while; what falls burns on the ground
    // (a log pile) a good while longer, and then it's all out.
    let mut secs = 1;
    let mut tree_secs = None;
    while (bg_burning(&w) > 0 || burning(&w) > 0) && secs < 200 {
        for _ in 0..60 {
            w.step();
        }
        secs += 1;
        if bg_burning(&w) == 0 {
            tree_secs.get_or_insert(secs);
        }
    }
    let tree_secs = tree_secs.expect("the tree stopped burning");
    assert!((8..=40).contains(&tree_secs), "the tree burned for {tree_secs} s");
    assert!(secs < 200, "the fallen wood burned out ({secs} s)");
}

#[test]
fn a_blast_flings_loose_sand_beyond_the_crater() {
    let mut w = boxed_world(3, 2, 27);
    fill(&mut w, "sand", 1, 191, 1, 60);
    let m = w.materials().clone();
    let sand = m.expect_id("sand");
    let before = count(&w, sand);
    w.apply_edit(&WorldEdit::Explode { center: CellPos::new(96, 59), radius: 16, power: 100 });
    let in_flight = w.particles().len();
    // Past the crater and its shattered rim, some sand is gone into the air.
    let rim_sand = (0..128).flat_map(|x| (1..60).map(move |y| CellPos::new(x + 32, y)))
        .filter(|p| { let d = (((p.x - 96).pow(2) + (p.y - 59).pow(2)) as f32).sqrt(); d > 20.0 && d < 23.0 })
        .filter(|&p| w.get(p).is_some_and(|c| c.material == sand))
        .count();
    let rim_total = (0..128).flat_map(|x| (1..60).map(move |y| CellPos::new(x + 32, y)))
        .filter(|p| { let d = (((p.x - 96).pow(2) + (p.y - 59).pow(2)) as f32).sqrt(); d > 20.0 && d < 23.0 })
        .count();
    assert!(in_flight > 300, "debris and flung sand fly ({in_flight})");
    assert!(rim_sand < rim_total * 3 / 4, "the shockwave thinned the rim ({rim_sand}/{rim_total})");
    run_until_landed(&mut w, 1200);
    assert!(count(&w, sand) > before * 7 / 10, "flung sand lands again, it isn't deleted");
}


#[test]
fn a_blast_spares_stone_and_earth_walls_but_not_wood() {
    // A dug-out tunnel: stone playfield with a stone and dirt back wall, and
    // a plank wall in one stretch of it.
    let mut w = boxed_world(3, 2, 28);
    fill(&mut w, "stone", 1, 191, 1, 100);
    fill_bg(&mut w, "stone", 1, 96, 1, 100);
    fill_bg(&mut w, "dirt", 96, 191, 1, 100);
    fill_bg(&mut w, "planks", 88, 104, 40, 60);
    let m = w.materials().clone();
    let (stone, dirt, planks) = (m.expect_id("stone"), m.expect_id("dirt"), m.expect_id("planks"));
    let (s0, d0, p0) = (count_bg(&w, stone), count_bg(&w, dirt), count_bg(&w, planks));
    w.apply_edit(&WorldEdit::Explode { center: CellPos::new(96, 50), radius: 16, power: 100 });
    assert!(count(&w, stone) < 190 * 99 - 400, "the blast dug a crater");
    assert_eq!((count_bg(&w, stone), count_bg(&w, dirt)), (s0, d0), "the back wall still stands");
    assert!(count_bg(&w, planks) < p0 / 4, "a wooden wall is blown away ({} of {p0} left)", count_bg(&w, planks));
}


// ---- charring ----------------------------------------------------------------

/// A background tree in a box, lit at the base. Returns (tick the first
/// piece broke off, wood in it).
fn base_fire(materials: Arc<MaterialTable>) -> (Option<usize>, usize) {
    let stone = Cell::new(materials.expect_id("stone"), 0);
    let mut w = World::new(61, materials.clone());
    for cy in 0..2 {
        for cx in 0..3 {
            w.insert_chunk(Chunk::filled(ChunkPos::new(cx, cy), Cell::AIR));
        }
    }
    for x in 0..192 {
        for y in 0..10 {
            w.set(CellPos::new(x, y), stone);
        }
    }
    fill_bg(&mut w, "wood", 90, 100, 1, 90);
    fill_bg(&mut w, "leaves", 76, 114, 76, 100);
    let wood = materials.expect_id("wood");
    // A fire right round the base (a spark on a trunk may just fizzle).
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(95, 12), radius: 6 });
    for t in 0..6_000 {
        w.step();
        if let Some(b) = w.bodies().first() {
            return (Some(t), b.world_cells().filter(|(_, c)| c.material == wood).count());
        }
    }
    (None, 0)
}

#[test]
fn a_tree_burning_at_the_base_snaps_before_it_burns_through() {
    let charring = base_fire(mats());
    // The same tree if charred wood held until it was gone.
    let tough = MATERIALS.replace("chars_into: \"charcoal\",", "chars_into: \"charcoal\", chars_at: 1.0,");
    assert_ne!(tough, MATERIALS);
    let holding = base_fire(Arc::new(MaterialTable::from_ron(&tough).unwrap()));
    let (Some(t_char), Some(t_hold)) = (charring.0, holding.0) else {
        panic!("both trees fell: charring {charring:?}, holding {holding:?}");
    };
    assert!(t_char < t_hold * 2 / 3, "charred wood gives way sooner: {t_char} vs {t_hold} ticks");
    // (The crown has burned off either way: flames race up the trunk.)
    assert!(charring.1 > 400, "the trunk comes down in one big piece ({} wood of ~780)", charring.1);
}

#[test]
fn burnt_wood_leaves_charcoal_and_doused_charred_wood_is_charcoal() {
    let mut w = boxed_world(2, 1, 62);
    let m = w.materials().clone();
    let (charcoal, wood) = (m.expect_id("charcoal"), m.expect_id("wood"));
    // Burn a block of wood out completely.
    fill(&mut w, "wood", 20, 40, 1, 12);
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(30, 6), radius: 12 });
    for _ in 0..4_000 {
        w.step();
    }
    assert_eq!(count(&w, wood), 0, "it burned");
    let left = count(&w, charcoal);
    assert!(left > 0, "some charcoal is left");

    // Charred wood that meets water stops burning as charcoal.
    let mut w = boxed_world(2, 1, 63);
    for x in 60..70 {
        let mut c = Cell::new(wood, 0);
        c.flags |= platypus_sim::cell::flags::BURNING;
        c.life = 10; // well into its burn
        assert!(m.is_charred(c));
        w.set(CellPos::new(x, 1), c);
    }
    fill(&mut w, "water", 60, 70, 2, 6);
    for _ in 0..4 {
        w.step();
    }
    assert!(count(&w, charcoal) >= 8, "put out as charcoal ({})", count(&w, charcoal));
}

// ---- acid and exposure ---------------------------------------------------------

/// Boil a pool of acid (under a stone roof at `roof`, if any); returns the
/// world, the most fumes at once, and the most acid seen after it boiled away.
fn boil_acid(roof: Option<i32>, seed: u64) -> (World, usize, usize) {
    let mut w = boxed_world(2, 2, seed);
    let m = w.materials().clone();
    let (acid, fumes) = (m.expect_id("acid"), m.expect_id("acid_fumes"));
    if let Some(y) = roof {
        fill(&mut w, "stone", 1, 127, y, y + 10);
    }
    // A glass floor, which acid doesn't eat, so the rain collects.
    fill(&mut w, "glass", 1, 127, 1, 3);
    fill(&mut w, "acid", 50, 70, 3, 7);
    w.apply_edit(&WorldEdit::Heat { center: CellPos::new(60, 5), radius: 12, amount: 300 });
    let mut most_fumes = 0;
    for _ in 0..300 {
        w.step();
        most_fumes = most_fumes.max(count(&w, fumes));
    }
    assert!(count(&w, acid) < 10, "the pool boiled away");
    let mut rained = 0;
    for _ in 0..3_000 {
        w.step();
        rained = rained.max(count(&w, acid));
    }
    (w, most_fumes, rained)
}

#[test]
fn acid_fumes_trapped_under_rock_eat_into_it() {
    let (w, most_fumes, _) = boil_acid(Some(40), 70);
    assert!(most_fumes > 30, "it boiled into fumes ({most_fumes})");
    let stone = w.materials().expect_id("stone");
    let roof_left = (1..127).flat_map(|x| (40..50).map(move |y| CellPos::new(x, y))).filter(|&p| w.get(p).unwrap().material == stone).count();
    assert!(roof_left < 126 * 10 - 20, "the fumes ate into the roof ({} of {} left)", roof_left, 126 * 10);
}

#[test]
fn acid_fumes_in_the_open_rain_back_down_as_acid() {
    let (_, most_fumes, rained) = boil_acid(None, 73);
    assert!(most_fumes > 30, "it boiled into fumes ({most_fumes})");
    assert!(rained > 5, "and came back down as acid ({rained})");
}

#[test]
fn a_spark_flashes_acid_fumes_into_fire() {
    let mut w = boxed_world(1, 1, 71);
    let m = w.materials().clone();
    let fumes = m.expect_id("acid_fumes");
    fill(&mut w, "stone", 1, 63, 50, 60);
    fill(&mut w, "acid_fumes", 10, 50, 40, 50);
    let before = count(&w, fumes);
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(12, 44), radius: 2 });
    for _ in 0..120 {
        w.step();
    }
    assert!(count(&w, fumes) < before / 4, "the cloud burned ({} of {before} left)", count(&w, fumes));
}

#[test]
fn exposure_reads_heat_corrosion_fire_and_water_from_the_cells() {
    let mut w = boxed_world(1, 1, 72);
    let box_at = |x: i32| (CellPos::new(x, 1), CellPos::new(x + 3, 6));
    fill(&mut w, "lava", 5, 9, 1, 7);
    fill(&mut w, "acid", 15, 19, 1, 7);
    fill(&mut w, "fire", 25, 29, 1, 7);
    fill(&mut w, "water", 35, 39, 1, 7);
    let (lo, hi) = box_at(5);
    let lava = w.exposure(lo, hi);
    assert!(lava.heat > 80.0, "lava burns: {lava:?}");
    let (lo, hi) = box_at(15);
    let acid = w.exposure(lo, hi);
    assert_eq!(acid.corrosion, 30.0, "{acid:?}");
    assert!(acid.heat == 0.0 && !acid.ignites, "{acid:?}");
    let (lo, hi) = box_at(25);
    assert!(w.exposure(lo, hi).ignites, "flames set you alight");
    let (lo, hi) = box_at(35);
    let water = w.exposure(lo, hi);
    assert_eq!(water.coat, Some(w.materials().expect_id("water")), "{water:?}");
    assert!(water.submerged > 0.8 && water.heat == 0.0 && water.corrosion == 0.0, "{water:?}");
    let (lo, hi) = box_at(45);
    assert_eq!(w.exposure(lo, hi), platypus_sim::Exposure::default(), "air is harmless");
}

#[test]
fn an_oil_slick_burns_on_the_water_it_floats_on() {
    let mut w = boxed_world(2, 1, 80);
    fill(&mut w, "water", 1, 127, 1, 12);
    fill(&mut w, "oil", 20, 100, 12, 15);
    run_until_asleep(&mut w, 2_000);
    let oil = w.materials().expect_id("oil");
    let before = count(&w, oil);
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(22, 13), radius: 2 });
    for _ in 0..900 {
        w.step();
    }
    assert!(count(&w, oil) < before / 10, "the slick burned away ({} of {before} left)", count(&w, oil));
    // The fire boils the top of the water; the steam comes back down later.
    let wet = count(&w, w.materials().expect_id("water")) + count(&w, w.materials().expect_id("steam"));
    assert!(wet > 1100, "the water under it is still there, some as steam ({wet} of 1386)");
}

#[test]
fn a_freezing_floor_leaves_feet_alone_and_a_hot_one_burns_them() {
    let mut w = boxed_world(1, 1, 81);
    fill(&mut w, "stone", 1, 63, 1, 5);
    // A body standing on the floor: its box starts just above it.
    let (lo, hi) = (CellPos::new(20, 5), CellPos::new(23, 12));
    assert_eq!(w.exposure(lo, hi), platypus_sim::Exposure::default(), "ordinary ground does nothing");
    w.apply_edit(&WorldEdit::Heat { center: CellPos::new(21, 3), radius: 4, amount: -150 });
    let cold = w.exposure(lo, hi);
    assert!(cold.cold == 0.0 && cold.heat == 0.0, "frozen stone underfoot neither chills nor bites (a frozen lake is walked on): {cold:?}");
    // Buried in it, it does.
    let inside = w.exposure(CellPos::new(20, 1), CellPos::new(23, 4));
    assert!(inside.cold > 0.9 && inside.freeze > 5.0 && inside.heat == 0.0, "frozen stone chills and bites what's in it: {inside:?}");
    w.apply_edit(&WorldEdit::Heat { center: CellPos::new(21, 3), radius: 4, amount: 800 });
    let hot = w.exposure(lo, hi);
    assert!(hot.heat > 30.0 && hot.cold == 0.0, "glowing stone burns feet: {hot:?}");
}

// ---- weather -----------------------------------------------------------------

/// A severe front used to spend the entire particle budget at once, leaving
/// a visible band of empty sky before any of the first drops could land.
#[test]
fn a_storm_keeps_emitting_rain_and_snow_throughout_the_fall() {
    use platypus_sim::particles::{RAIN_LIFE, SNOW_LIFE};
    for (temp, landing, life) in [(12, Landing::Rain, RAIN_LIFE), (-12, Landing::Snow, SNOW_LIFE)] {
        let mut w = boxed_world(12, 4, 93);
        w.set_climate(platypus_sim::Climate { surface_temp: temp, ..Default::default() });
        w.set_weather(platypus_sim::Weather::new(93, 768, 200, 264).rain_from(250));
        w.set_view(210, 20);
        w.apply_edit(&WorldEdit::Weather { x: 384, radius: 380, storm: true });
        let mut counts = Vec::new();
        for _ in 0..100 {
            w.step();
            counts.push(w.particles().iter().filter(|p| p.landing == landing && p.life == life).count());
        }
        let rates: Vec<usize> = counts.chunks_exact(4).map(|batch| batch.iter().sum()).collect();
        let low = *rates.iter().min().unwrap();
        let high = *rates.iter().max().unwrap();
        assert!(low > 0 && high < low * 3, "{landing:?} per weather step {rates:?}");
    }
}

#[test]
fn melting_snow_keeps_the_drop_visible() {
    use platypus_sim::particles::{RAIN_FADE, RAIN_LIFE, SNOW_LIFE};
    let mut w = boxed_world(1, 1, 94);
    w.set_climate(platypus_sim::Climate { surface_temp: 12, ..Default::default() });
    let snow = Cell::new(w.materials().expect_id("snow"), 0);
    w.emit(Particle::new([25., 40.], [0., -0.6], snow, SNOW_LIFE - 50, Landing::Snow));
    w.step();
    let p = w.particles().iter().find(|p| p.landing == Landing::Rain).expect("melted flake");
    assert!(p.life <= RAIN_LIFE - RAIN_FADE && p.life > 0);
}

/// Three background trees under a band of sky, the first set alight; `rain`
/// feeds the clouds over them. Returns (leaves, water) after 20 s.
fn forest_fire_under_sky(rain: bool) -> (usize, usize) {
    let mut w = boxed_world(3, 2, 90);
    w.set_weather(platypus_sim::Weather::new(90, 192, 96, 28));
    plant_tree(&mut w, 40);
    plant_tree(&mut w, 100);
    plant_tree(&mut w, 150);
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(40, 50), radius: 6 });
    for _ in 0..1_200 {
        if rain {
            for x in (4..188).step_by(4) {
                w.weather_mut().unwrap().feed(x, 0.4);
            }
        }
        w.step();
    }
    (count_bg(&w, w.materials().expect_id("leaves")), count(&w, w.materials().expect_id("water")))
}

/// Rain douses what it falls through (flames, burning canopies) and what it
/// lands on. A big burning block only loses its surface fire: rain doesn't
/// soak in.
#[test]
fn rain_stops_a_forest_fire_and_puddles() {
    let (dry, _) = forest_fire_under_sky(false);
    let (wet, puddles) = forest_fire_under_sky(true);
    // Three crowns of 32×12 leaves; dry, the first one burns down.
    assert!(dry < 1_152 - 300, "without rain the fire takes a crown ({dry} left)");
    // (Measured 1033: the hottest leaves boil the first drops off.)
    assert!(wet > 1_152 * 85 / 100, "rain saved the canopy ({wet} of 1152 left)");
    assert!(puddles > 0, "and left water on the ground ({puddles})");
}


#[test]
fn rain_checks_the_real_drop_position_even_at_a_thin_roof() {
    let mut w = boxed_world(3, 2, 95);
    w.set_weather(platypus_sim::Weather::new(95, 192, 600, 28));
    // Drops enter at 127 with up to 24 cells of vertical scatter.
    fill(&mut w, "stone", 1, 191, 116, 117);
    for _ in 0..40 {
        for x in (4..188).step_by(4) {
            w.weather_mut().unwrap().feed(x, 0.4);
        }
        w.step();
        assert!(!w.particles().iter().any(|p| matches!(p.landing, Landing::Rain | Landing::Snow) && p.pos[1] < 116.0));
    }
    assert!(w.weather().unwrap().rain_at(90) > 0.0);
}

#[test]
fn high_roofs_shelter_creatures_and_still_work_when_unloaded() {
    let mut w = boxed_world(3, 2, 95);
    w.set_weather(platypus_sim::Weather::new(95, 192, 80, 28).rain_from(600));
    let at = CellPos::new(90, 100);
    let roof = ChunkPos::new(1, 5);
    w.insert_chunk(Chunk::filled(roof, Cell::AIR));
    fill(&mut w, "stone", 64, 128, 330, 331);
    w.set_view(80, 0);
    for _ in 0..40 {
        w.weather_mut().unwrap().feed(at.x, 0.4);
        w.step();
    }
    assert!(w.weather().unwrap().rain_at(at.x) > 0.0);
    assert!(!w.rained_on(at), "the roof is above the cloud band");
    let mut c = w.remove_chunk(roof).unwrap();
    assert!(!w.rained_on(at), "the roof went off screen");
    for _ in 0..40 {
        w.weather_mut().unwrap().feed(at.x, 0.4);
        w.step();
        assert!(!w.particles().iter().any(|p| matches!(p.landing, Landing::Rain | Landing::Snow) && p.pos[1] > 110.0));
    }
    c.set(26, 10, Cell::AIR);
    w.insert_chunk(*c);
    assert!(w.rained_on(at), "mining an opening lets rain in");
    assert!(!w.rained_on(at.offset(1, 0)), "the adjacent cell stays covered");
    w.remove_chunk(roof);
    assert!(w.rained_on(at), "the opening survives unloading");
}

/// Water fallen or falling in a cavern after 10 s of rain overhead: its
/// clouds far over what's loaded, the world's ground at `ground` (or not
/// known).
fn rain_in_a_cavern(ground: Option<i32>) -> usize {
    let mut w = boxed_world(3, 2, 95);
    w.set_weather(platypus_sim::Weather::new(95, 192, 600, 28).over_ground(|_| ground));
    for _ in 0..600 {
        for x in (4..188).step_by(4) {
            w.weather_mut().unwrap().feed(x, 0.4);
        }
        w.step();
    }
    let water = w.materials().expect_id("water");
    count(&w, water) + w.particles().iter().filter(|p| p.cell.material == water).count()
}

/// Rain comes in through what's not loaded overhead where that's sky, not
/// where it's under the ground: deep in a cavern whose roof is out of
/// sight, it stays dry.
#[test]
fn it_does_not_rain_in_a_cavern_deep_under_the_ground() {
    let (open, unknown, deep) = (rain_in_a_cavern(Some(0)), rain_in_a_cavern(None), rain_in_a_cavern(Some(500)));
    assert!(open > 50, "under an open sky it rains in ({open})");
    assert_eq!(open, unknown, "as it does where the ground's not known");
    assert_eq!(deep, 0, "under 370 cells of ground not loaded, none");
}

#[test]
fn lightning_strikes_the_first_thing_in_its_way_and_sets_it_alight() {
    let mut w = boxed_world(3, 2, 91);
    w.set_weather(platypus_sim::Weather::new(91, 192, 100, 24));
    plant_tree(&mut w, 100);
    // Straight down onto the tree (its trunk tops out at 59), not the ground under it.
    w.apply_edit(&WorldEdit::Lightning { x: 100, from_y: 120 });
    let s = w.step().lightning;
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].hit, CellPos::new(100, 59), "hit the top of the tree");
    assert!(s[0].top >= 100, "from the cloud base");
    assert_eq!(s[0].earth, CellPos::new(100, 0), "and ran down the trunk to the ground");
    let burning = |w: &World| w.chunks().flat_map(|c| c.background()).filter(|b| b.flags & platypus_sim::cell::flags::BURNING != 0).count();
    // The whole length of the trunk went up at once, not a spot in the
    // crown; the top of it was blown off.
    let alight = |y: i32| w.get_bg(CellPos::new(100, y)).is_some_and(|b| b.flags & platypus_sim::cell::flags::BURNING != 0);
    let trunk_alight = (1..60).filter(|&y| alight(y)).count();
    assert!(trunk_alight >= 50, "the trunk flashed alight top to bottom ({trunk_alight} of 59)");
    assert!(w.get_bg(CellPos::new(100, 59)).unwrap().is_air(), "the top of the trunk was blown off");
    assert!(burning(&w) > 150, "and the crown round the strike ({})", burning(&w));
}

/// Wood left (anywhere: standing, fallen, flying) `ticks` after a tree is
/// struck by lightning (or lit at its foot).
fn wood_left_after(strike: bool, ticks: usize) -> usize {
    let mut w = boxed_world(3, 2, 94);
    w.set_weather(platypus_sim::Weather::new(94, 192, 100, 24));
    fill(&mut w, "stone", 1, 191, 1, 4);
    plant_tree(&mut w, 100);
    if strike {
        w.apply_edit(&WorldEdit::Lightning { x: 100, from_y: 120 });
    } else {
        w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(100, 10), radius: 5 });
    }
    for _ in 0..ticks {
        w.step();
    }
    let wood = w.materials().expect_id("wood");
    count_bg(&w, wood) + count(&w, wood) + w.bodies().iter().map(|b| b.world_cells().filter(|(_, c)| c.material == wood).count()).sum::<usize>()
}

/// Struck by lightning, a tree burns up far faster than one lit at its foot.
#[test]
fn a_lightning_struck_tree_burns_up_faster_than_a_lit_one() {
    // Measured: after 20 s, 47 of 240 left struck, 146 lit at the foot.
    let (struck, lit) = (wood_left_after(true, 1_200), wood_left_after(false, 1_200));
    assert!(struck * 2 < lit, "struck {struck} vs lit {lit} of the wood left");
}

#[test]
fn a_thunderstorm_throws_lightning() {
    let mut w = boxed_world(5, 3, 92);
    // The real band's height (thin clouds can't rain that hard).
    w.set_weather(platypus_sim::Weather::new(92, 288, 150, 264));
    w.apply_edit(&WorldEdit::Weather { x: 144, radius: 135, storm: true });
    let mut strikes = 0;
    let mut most_drops = 0;
    for _ in 0..6_000 {
        strikes += w.step().lightning.len();
        most_drops = most_drops.max(w.particles().len());
    }
    // The clouds are mostly above the loaded world (like zoomed in): rain and
    // lightning still come down into it.
    assert!(most_drops > 1_000, "it poured ({most_drops} drops)");
    assert!(strikes >= 1, "a storm over the world for 100 s struck at least once");
}

#[test]
fn a_body_trades_places_with_water_and_a_fast_one_splashes() {
    let mut w = boxed_world(1, 1, 93);
    let water = w.materials().expect_id("water");
    fill(&mut w, "water", 1, 63, 1, 20);
    let before = count(&w, water);
    let wet = |w: &World, x: i32, y: i32| w.get(CellPos::new(x, y)).unwrap().material == water;
    // Still: nothing moves.
    w.apply_edit(&WorldEdit::Displace { min: CellPos::new(20, 5), max: CellPos::new(27, 14), vel: [0, 0] });
    assert!((20..28).all(|x| wet(&w, x, 5)), "left alone");
    // Sinking through the surface a cell a tick: the water it moves into goes
    // where it just was (on top of it, like sand sinking), none is lost.
    w.apply_edit(&WorldEdit::Displace { min: CellPos::new(20, 14), max: CellPos::new(27, 23), vel: [0, -16] });
    assert!((20..28).all(|x| !wet(&w, x, 14)), "the row it moved into is clear");
    assert!((20..28).all(|x| wet(&w, x, 24)), "the water is where it was");
    assert_eq!(count(&w, water), before, "traded, not lost");
    // Deep under water, it's liquid all round: nothing to trade, nothing moves.
    let snapshot: Vec<bool> = (30..38).flat_map(|x| (2..12).map(move |y| (x, y))).map(|(x, y)| wet(&w, x, y)).collect();
    w.apply_edit(&WorldEdit::Displace { min: CellPos::new(30, 2), max: CellPos::new(37, 11), vel: [16, 0] });
    assert_eq!(snapshot, (30..38).flat_map(|x| (2..12).map(move |y| (x, y))).map(|(x, y)| wet(&w, x, y)).collect::<Vec<_>>(), "no wall of water pumped up");
    // Diving in fast: a splash flies.
    w.apply_edit(&WorldEdit::Displace { min: CellPos::new(40, 12), max: CellPos::new(47, 21), vel: [0, -110] });
    assert!(w.particles().len() > 10, "splash ({} drops)", w.particles().len());
}

#[test]
fn scorch_lights_what_burns_without_putting_flames_in_the_air() {
    let mut w = boxed_world(1, 1, 94);
    fill(&mut w, "tall_grass", 10, 20, 1, 4);
    w.apply_edit(&WorldEdit::Scorch { center: CellPos::new(15, 4), radius: 4 });
    assert!(burning(&w) > 0, "the grass caught");
    assert_eq!(count(&w, w.materials().expect_id("fire")), 0, "no flames in the air");
}

#[test]
fn a_scorched_trunk_can_still_be_set_alight() {
    let mut w = boxed_world(2, 2, 95);
    plant_tree(&mut w, 64);
    let wood = w.materials().expect_id("wood");
    // Burn a bit of it, put it out with water (charred by then), clear the
    // water away; then light it again.
    let water = w.materials().expect_id("water");
    w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(64, 20), radius: 2 });
    for _ in 0..90 {
        w.step();
    }
    // Over the flames too (they fill the cells in front of the trunk).
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(64, 30), radius: 28, material: water, overwrite: true });
    w.step();
    w.apply_edit(&WorldEdit::Dig { center: CellPos::new(64, 30), radius: 30, max_hardness: 1 });
    for _ in 0..600 {
        w.step();
    }
    let charcoal = w.materials().expect_id("charcoal");
    assert_eq!(count_bg(&w, charcoal), 0, "no charcoal in the background: it couldn't be relit");
    let left = count_bg(&w, wood);
    assert_eq!(w.get_bg(CellPos::new(64, 40)).unwrap().material, wood, "the tree still stands after the first fire");
    // Hold the igniter on it for two seconds.
    for _ in 0..120 {
        w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(64, 25), radius: 4 });
        w.step();
    }
    // It chars through and what's above comes down.
    let mut fell = false;
    for _ in 0..1_800 {
        w.step();
        fell |= !w.bodies().is_empty();
    }
    let top = w.get_bg(CellPos::new(64, 40)).unwrap();
    assert!(fell || top.is_air(), "the trunk burned through and fell ({} of {left} wood left)", count_bg(&w, wood));
}

#[test]
fn a_heat_gun_on_a_tree_sets_it_alight() {
    let mut w = boxed_world(2, 2, 96);
    plant_tree(&mut w, 64);
    // The heat tool: 60 °C a tick at the centre, held for a second.
    for _ in 0..60 {
        w.apply_edit(&WorldEdit::Heat { center: CellPos::new(64, 30), radius: 5, amount: 60 });
        w.step();
    }
    let burning_bg = w.chunks().flat_map(|c| c.background()).filter(|b| b.flags & platypus_sim::cell::flags::BURNING != 0).count();
    assert!(burning_bg > 0, "the trunk caught");
}

/// Background fire is heat-driven (SPEC §3.8): a lone flame can't keep itself
/// hot and goes out; a fire big enough to heat itself and what's above it
/// climbs and takes the tree.
#[test]
fn a_spark_on_a_trunk_dies_a_real_fire_takes_the_tree() {
    let outcome = |seed: u64, radius: i32| {
        let mut w = boxed_world(2, 2, seed);
        fill(&mut w, "stone", 1, 127, 1, 4);
        fill_bg(&mut w, "wood", 58, 70, 1, 70);
        let wood = w.materials().expect_id("wood");
        let before = count_bg(&w, wood);
        w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(64, 20), radius });
        for _ in 0..3_000 {
            w.step();
        }
        count_bg(&w, wood) as f32 / before as f32
    };
    let sparks: Vec<f32> = (0..10).map(|s| outcome(200 + s, 0)).collect();
    let fires: Vec<f32> = (0..6).map(|s| outcome(300 + s, 5)).collect();
    assert!(sparks.iter().filter(|&&k| k > 0.95).count() >= 7, "sparks mostly die: {sparks:?} of the wood left");
    assert!(fires.iter().filter(|&&k| k < 0.6).count() >= 4, "a real fire takes most of it: {fires:?}");
}

#[test]
fn ice_melts_slowly_in_a_warm_room_and_water_freezes_slowly_in_the_cold() {
    let mut w = boxed_world(1, 1, 97);
    let m = w.materials().clone();
    let (ice, water) = (m.expect_id("ice"), m.expect_id("water"));
    fill(&mut w, "ice", 10, 30, 1, 6);
    for _ in 0..120 {
        w.step();
    }
    let left = count(&w, ice);
    assert!(left > 80, "two seconds in, most of the ice is still there ({left} of 100)");
    for _ in 0..6_000 {
        w.step();
    }
    assert!(count(&w, ice) < 10, "after 100 s it's mostly water ({} ice)", count(&w, ice));
    // And water in a -5 °C world takes a while to freeze.
    let mut cold = World::new(98, m.clone());
    cold.insert_chunk(Chunk::filled(ChunkPos::new(0, 0), Cell::AIR));
    cold.set_climate(platypus_sim::Climate { surface_temp: -5, ..Default::default() });
    fill(&mut cold, "stone", 0, 64, 0, 1);
    fill(&mut cold, "water", 10, 30, 1, 6);
    for _ in 0..60 {
        cold.step();
    }
    assert!(count(&cold, water) > 80, "a second in, still water ({})", count(&cold, water));
    for _ in 0..12_000 {
        cold.step();
    }
    assert!(count(&cold, ice) > 60, "it froze in the end ({} ice)", count(&cold, ice));
}


#[test]
fn a_warm_wall_behind_a_pond_cools_and_sleeps() {
    let mut w = boxed_world(1, 1, 99);
    fill(&mut w, "stone", 1, 63, 1, 5);
    fill_bg(&mut w, "stone", 1, 63, 5, 30);
    fill(&mut w, "water", 1, 63, 5, 15);
    // Warm the wall behind the pond (a fire there earlier).
    w.apply_edit(&WorldEdit::Heat { center: CellPos::new(30, 10), radius: 3, amount: 0 });
    for x in 20..40 {
        let mut b = w.get_bg(CellPos::new(x, 10)).unwrap();
        b.heat = 19;
        w.set_bg(CellPos::new(x, 10), b);
    }
    run_until_asleep(&mut w, 3_000);
    assert!((20..40).all(|x| w.get_bg(CellPos::new(x, 10)).unwrap().heat == 0), "cooled to ambient");
}

/// Viscous liquids settle slower and heap; water settles flat (SPEC §3.4).
#[test]
fn liquids_settle_by_viscosity() {
    let (water, lava) = (settle_probe("water", 500), settle_probe("lava", 500));
    assert!(water.0 < 400 && water.1 <= 3, "water settles fast and flat: {water:?}");
    assert!(lava.0 > water.0 * 3 && lava.1 > water.1 + 4, "lava is slow and heaps: {lava:?}");
}

/// (ticks until asleep or the cap, highest minus lowest surface column)
fn settle_probe(liquid: &str, seed: u64) -> (usize, i32) {
    let mut w = boxed_world(2, 1, seed);
    let m = w.materials().clone();
    let id = m.expect_id(liquid);
    fill(&mut w, liquid, 40, 70, 20, 50);
    let mut t = 0;
    while t < 6_000 {
        w.step();
        t += 1;
        if w.chunks().all(|c| !c.is_awake()) {
            break;
        }
    }
    let heights: Vec<i32> = (1..127)
        .map(|x| (1..64).rev().find(|&y| w.get(CellPos::new(x, y)).unwrap().material == id).unwrap_or(0))
        .filter(|&h| h > 0)
        .collect();
    let spread = heights.iter().max().unwrap_or(&0) - heights.iter().min().unwrap_or(&0);
    (t, spread)
}



#[test]
fn water_on_lava_makes_a_hot_obsidian_crust_and_boils_off() {
    let mut w = boxed_world(1, 1, 101);
    let m = w.materials().clone();
    let (lava, water, steam, obsidian) = (m.expect_id("lava"), m.expect_id("water"), m.expect_id("steam"), m.expect_id("obsidian"));
    fill(&mut w, "lava", 1, 63, 1, 10);
    fill(&mut w, "water", 20, 44, 20, 30);
    let poured = count(&w, water);
    let (mut most_steam, mut crust_hot) = (0, false);
    for _ in 0..600 {
        w.step();
        most_steam = most_steam.max(count(&w, steam));
        crust_hot |= w.chunks().flat_map(|c| c.cells()).any(|c| c.material == obsidian && c.heat > 400);
    }
    assert!(count(&w, obsidian) > 10, "a crust of obsidian");
    assert!(crust_hot, "fresh obsidian is hot");
    assert!(most_steam > poured / 3, "much of the water boiled off ({most_steam} steam from {poured})");
    assert!(count(&w, lava) > 0, "lava under the crust");
}

/// A dam break: a block of water 50 wide, 60 high at the left of an empty
/// basin. Returns (tick, flood front x, height at x=10) samples.
fn dam_break(liquid: &str) -> Vec<(usize, i32, i32)> {
    let mut w = boxed_world(4, 2, 7);
    let id = w.materials().expect_id(liquid);
    fill(&mut w, liquid, 1, 51, 1, 61);
    let mut out = Vec::new();
    for t in 1..=240 {
        w.step();
        if [15, 30, 60, 120, 240].contains(&t) {
            let front = (1..255).rev().find(|&x| (1..8).any(|y| w.get(CellPos::new(x, y)).unwrap().material == id)).unwrap_or(0);
            let h = (1..127).filter(|&y| w.get(CellPos::new(10, y)).unwrap().material == id).count() as i32;
            out.push((t, front, h));
        }
    }
    out
}

/// Water released in a block collapses like a dam break (pressure pushes it
/// out through itself), not a wall eroding from its face (SPEC §3.2).
#[test]
fn a_block_of_water_collapses_like_a_dam_break() {
    let samples = dam_break("water");
    let height_at = |t: usize| samples.iter().find(|s| s.0 == t).unwrap().2;
    let front_at = |t: usize| samples.iter().find(|s| s.0 == t).unwrap().1;
    assert!(front_at(15) > 150, "the flood races along the floor: {samples:?}");
    assert!(height_at(30) <= 40, "half a second in, the block has slumped: {samples:?}");
    assert!(height_at(120) <= 24, "two seconds in, it's mostly spread out: {samples:?}");
}


#[test]
fn a_pickaxe_mines_the_playfield_an_axe_the_background() {
    let mut w = boxed_world(2, 2, 102);
    plant_tree(&mut w, 64);
    let wood = w.materials().expect_id("wood");
    let before = count_bg(&w, wood);
    let at = CellPos::new(64, 20);
    for _ in 0..200 {
        w.apply_edit(&WorldEdit::Mine { center: at, radius: 4, power: 4, max_hardness: 150, back: false });
    }
    assert_eq!(count_bg(&w, wood), before, "the pickaxe leaves the tree alone");
    for _ in 0..40 {
        w.apply_edit(&WorldEdit::Mine { center: at, radius: 4, power: 4, max_hardness: 150, back: true });
    }
    assert!(count_bg(&w, wood) < before - 20, "the axe cuts into the trunk");
    // Behind solid ground the axe can't reach.
    fill(&mut w, "stone", 90, 110, 1, 30);
    fill_bg(&mut w, "stone", 90, 110, 1, 30);
    let walls = count_bg(&w, w.materials().expect_id("stone"));
    for _ in 0..200 {
        w.apply_edit(&WorldEdit::Mine { center: CellPos::new(100, 15), radius: 4, power: 4, max_hardness: 150, back: true });
    }
    assert_eq!(count_bg(&w, w.materials().expect_id("stone")), walls);
}


/// A thunderstorm over a row of trees: the struck one burns through, the
/// rain keeps it from spreading and puts it out.
#[test]
fn in_a_storm_a_struck_tree_burns_alone_and_the_rain_puts_it_out() {
    let mut w = boxed_world(4, 2, 94);
    w.set_weather(platypus_sim::Weather::new(94, 256, 100, 176));
    fill(&mut w, "stone", 1, 255, 1, 4);
    let trees = [50, 110, 170, 230];
    for x in trees {
        plant_tree(&mut w, x);
    }
    w.apply_edit(&WorldEdit::Weather { x: 128, radius: 120, storm: true });
    for _ in 0..1_200 {
        w.step();
    }
    let wood = w.materials().expect_id("wood");
    let standing = |w: &World| trees.map(|t| (t - 20..t + 20).flat_map(|x| (0..60).map(move |y| CellPos::new(x, y))).filter(|&p| w.get_bg(p).is_some_and(|b| b.material == wood)).count());
    let before = standing(&w);
    w.apply_edit(&WorldEdit::Lightning { x: 110, from_y: 120 });
    for _ in 0..1_800 {
        w.step();
    }
    let after = standing(&w);
    let alight = |w: &World| w.chunks().flat_map(|c| c.background()).filter(|b| b.flags & platypus_sim::cell::flags::BURNING != 0).count();
    // The last few smoulder on a little longer.
    let mut out_by = None;
    for t in 1_800..3_600 {
        if alight(&w) == 0 {
            out_by = Some(t);
            break;
        }
        w.step();
    }
    let burning = alight(&w);
    // Measured: [240, 232, 232, 240] -> [240, 5, 226, 240], all out at ~31 s.
    assert!(out_by.is_some(), "out within a minute");
    assert!(after[1] < before[1] / 4, "the struck tree burned through ({} of {} standing)", after[1], before[1]);
    for i in [0, 2, 3] {
        assert!(after[i] + 10 >= before[i], "tree {i} didn't catch ({} of {})", after[i], before[i]);
    }
    assert_eq!(burning, 0, "and the rain put it out");
}

/// A crown fire throws embers, but each touches one leaf and lights it only
/// by chance, cooling as it flies, and some go out: the next tree over
/// sometimes catches, one beyond it hardly ever.
#[test]
fn embers_seldom_carry_a_fire_across_a_gap() {
    let mut near = 0;
    let mut far = 0;
    for seed in 0..8 {
        let mut w = boxed_world(6, 2, 500 + seed);
        fill(&mut w, "stone", 1, 383, 1, 4);
        // (Embers fly 1.5× as far as they did at the old scale: so do the gaps.)
        for x in [60, 150, 315] {
            plant_tree(&mut w, x);
        }
        w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(60, 52), radius: 14 });
        for _ in 0..3_600 {
            w.step();
        }
        let leaves = w.materials().expect_id("leaves");
        let crown = |w: &World, t: i32| (t - 16..=t + 16).flat_map(|x| (46..=58).map(move |y| CellPos::new(x, y))).filter(|&p| w.get_bg(p).is_some_and(|b| b.material == leaves)).count();
        let (a, b, c) = (crown(&w, 60), crown(&w, 150), crown(&w, 315));
        assert!(a < 50, "the lit crown burned ({a} left)");
        near += (b < 350) as u32;
        far += (c < 350) as u32;
    }
    // Measured: 2/8 and 0/8 (before, when an ember lit the first leaf it
    // brushed: 4/8 and 2/8).
    assert!(near <= 3, "a tree 58 cells off caught {near}/8 times");
    assert!(far <= 1, "a tree 223 cells off caught {far}/8 times");
}

// ---- blocks (hands) -----------------------------------------------------------

#[test]
fn a_block_breaks_all_at_once_after_enough_hits() {
    use platypus_sim::{BLOCK, block_cells};
    let mut w = boxed_world(1, 1, 60);
    fill(&mut w, "stone", 1, 63, 1, 30);
    let stone = w.materials().expect_id("stone");
    let block = CellPos::new(5, 2); // inside the stone, clear of its edges
    let before = count(&w, stone);
    // Stone is 60 hard: a power-35 pick takes two hits, and the first
    // removes nothing.
    let hit = WorldEdit::MineBlock { block, power: 35, max_hardness: 100, back: false };
    assert!(w.apply_edit(&hit).removed.is_empty(), "one hit only cracks it");
    assert_eq!(count(&w, stone), before);
    let r = w.apply_edit(&hit);
    assert_eq!(r.removed, vec![(stone, (BLOCK * BLOCK) as u32)], "the second takes all its cells");
    assert!(block_cells(block).all(|p| w.get(p).unwrap().is_air()));
    // Just the block: its neighbours are whole.
    assert_eq!(count(&w, stone), before - (BLOCK * BLOCK) as usize);
    assert_ne!(w.get(CellPos::new(5 * BLOCK - 1, 2 * BLOCK + 1)).unwrap().material, MaterialId::AIR);
}

#[test]
fn an_area_swing_bites_the_near_face_not_what_is_behind_it() {
    let mut w = boxed_world(1, 1, 62);
    anchor(&mut w);
    // A dirt wall (x 30..40), a gap of air, then more dirt (x 44..60); the
    // pick swings from the left, at the wall's face.
    fill(&mut w, "dirt", 30, 40, 1, 40);
    fill(&mut w, "dirt", 44, 60, 1, 40);
    let dirt = w.materials().expect_id("dirt");
    let (from, center) = (CellPos::new(18, 20), CellPos::new(30, 20));
    let reach = w.within_reach(center, 4, from, 4, 100);
    assert!(reach.contains(&CellPos::new(30, 20)) && reach.contains(&CellPos::new(33, 20)), "the face and a few cells in");
    // Past the bite: not even in the disc's reach through the rock.
    let behind = w.within_reach(CellPos::new(40, 20), 6, from, 4, 100);
    assert!(behind.iter().all(|p| p.x < 40), "nothing on the far side of a 10-cell wall: {:?}", behind.iter().filter(|p| p.x >= 40).collect::<Vec<_>>());
    // A swing (dirt 20 hard, power 30): the face goes, the far dirt stays.
    let before = count(&w, dirt);
    let r = w.apply_edit(&WorldEdit::MineReach { center, radius: 4, from, bite: 4, power: 30, max_hardness: 100 });
    let gone = r.removed.iter().map(|(_, n)| n).sum::<u32>();
    assert!(gone >= 10, "a bite out of the face: {gone} cells");
    assert!(w.get(CellPos::new(30, 20)).unwrap().is_air(), "the face at the centre is gone");
    assert!((44..60).all(|x| w.get(CellPos::new(x, 20)).unwrap().material == dirt), "the far side is whole");
    assert!(count(&w, dirt) < before);
    // Too hard for the tier: untouched.
    fill(&mut w, "obsidian", 30, 40, 5, 40);
    assert!(w.within_reach(center, 4, from, 4, 100).is_empty(), "obsidian is past this pick");
}

#[test]
fn ore_beyond_a_tools_tier_stays_in_the_block() {
    let mut w = boxed_world(1, 1, 61);
    fill(&mut w, "stone", 1, 63, 1, 30);
    let (stone, obsidian) = (w.materials().expect_id("stone"), w.materials().expect_id("obsidian"));
    // Two cells of the block are too hard for this pick.
    use platypus_sim::BLOCK;
    let (a, b) = (CellPos::new(5 * BLOCK + 1, 2 * BLOCK + 1), CellPos::new(5 * BLOCK + 2, 2 * BLOCK + 1));
    w.set(a, Cell::new(obsidian, 0));
    w.set(b, Cell::new(obsidian, 0));
    let hit = WorldEdit::MineBlock { block: CellPos::new(5, 2), power: 35, max_hardness: 100, back: false };
    w.apply_edit(&hit);
    let r = w.apply_edit(&hit);
    assert_eq!(r.removed, vec![(stone, (BLOCK * BLOCK) as u32 - 2)]);
    assert_eq!(w.get(a).unwrap().material, obsidian, "the hard bit stays");
}

#[test]
fn placing_a_block_draws_it_by_what_is_round_it() {
    use platypus_sim::look::{self, Around};
    use platypus_sim::{BLOCK, block_cells};
    let mut w = boxed_world(1, 1, 62);
    fill(&mut w, "stone", 1, 63, 1, 2 * BLOCK);
    let brick = w.materials().expect_id("brick");
    let tile = w.materials().tile(brick).expect("brick is a building material").clone();
    let block = CellPos::new(5, 2); // on the floor, open above and both sides
    let taken = CellPos::new(5 * BLOCK + 3, 2 * BLOCK + 3);
    w.set(taken, Cell::new(w.materials().expect_id("dirt"), 0));
    let r = w.apply_edit(&WorldEdit::PlaceBlock { block, material: brick, back: false, most: u32::MAX });
    let laid = block_cells(block).filter(|&p| w.get(p).unwrap().material == brick).count() as u32;
    assert_eq!(r.placed, laid, "what's placed is what's there (its rounding not spent)");
    // Its top corners rounded off; its bottom ones whole (it stands on the
    // floor).
    let (x0, y0) = (5 * BLOCK, 2 * BLOCK);
    assert!(w.get(CellPos::new(x0, y0 + BLOCK - 1)).unwrap().is_air(), "the top-left corner's rounded off");
    assert!(w.get(CellPos::new(x0 + BLOCK - 1, y0 + BLOCK - 1)).unwrap().is_air(), "and the top-right");
    assert_eq!(w.get(CellPos::new(x0, y0)).unwrap().material, brick, "the bottom corners stay");
    // Drawn as the look says: open on top and the sides, the stone floor
    // another material under it.
    let around = Around { n: true, s: false, w: true, e: true, nw: true, ne: true, sw: false, se: false, other: [false, true, false, false], below: 0, above: 0 };
    for p in block_cells(block).filter(|&p| p != taken && w.get(p).unwrap().material == brick) {
        assert_eq!(Some(w.get(p).unwrap().shade), look::shade(&tile, p.x, p.y, around), "shaded by the look at {p:?}");
    }
    // Another beside it: the edge between them goes, the corners fill.
    w.apply_edit(&WorldEdit::PlaceBlock { block: CellPos::new(6, 2), material: brick, back: false, most: u32::MAX });
    assert_eq!(w.get(CellPos::new(x0 + BLOCK - 1, y0 + BLOCK - 1)).unwrap().material, brick, "its top-right corner's back");
    let edge = look::shade(&tile, x0 + BLOCK - 1, y0 + BLOCK / 2, around).unwrap();
    assert_ne!(w.get(CellPos::new(x0 + BLOCK - 1, y0 + BLOCK / 2)).unwrap().shade, edge, "no outline toward its neighbour now");
}

#[test]
fn an_axe_block_takes_the_background_only_where_the_front_is_open() {
    use platypus_sim::BLOCK;
    let mut w = boxed_world(1, 1, 63);
    anchor(&mut w);
    fill_bg(&mut w, "wood", 5 * BLOCK, 7 * BLOCK, 2 * BLOCK, 3 * BLOCK);
    // Something standing in front of half of it.
    fill(&mut w, "stone", 6 * BLOCK, 7 * BLOCK, 1, 3 * BLOCK);
    let wood = w.materials().expect_id("wood");
    let r = w.apply_edit(&WorldEdit::MineBlock { block: CellPos::new(5, 2), power: 50, max_hardness: 100, back: true });
    assert_eq!(r.removed, vec![(wood, (BLOCK * BLOCK) as u32)]);
    let r = w.apply_edit(&WorldEdit::MineBlock { block: CellPos::new(6, 2), power: 50, max_hardness: 100, back: true });
    assert!(r.removed.is_empty(), "behind the stone it can't reach");
}

#[test]
fn an_axe_takes_a_felled_log_lying_in_front_and_a_tree_behind_tall_grass() {
    use platypus_sim::BLOCK;
    let n = (BLOCK * BLOCK) as u32;
    let rows = (2 * BLOCK, 3 * BLOCK);
    let mut w = boxed_world(1, 1, 63);
    // A log lying in the playfield (as a felled tree settles).
    fill(&mut w, "wood", 2 * BLOCK, 3 * BLOCK, rows.0, rows.1);
    let wood = w.materials().expect_id("wood");
    let r = w.apply_edit(&WorldEdit::MineBlock { block: CellPos::new(2, 2), power: 50, max_hardness: 100, back: true });
    assert_eq!(r.removed, vec![(wood, n)], "the axe bucks the log");
    // A stump behind tall grass.
    fill_bg(&mut w, "wood", 4 * BLOCK, 5 * BLOCK, rows.0, rows.1);
    fill(&mut w, "tall_grass", 4 * BLOCK, 5 * BLOCK, rows.0, rows.1);
    let r = w.apply_edit(&WorldEdit::MineBlock { block: CellPos::new(4, 2), power: 50, max_hardness: 100, back: true });
    assert_eq!(r.removed, vec![(wood, n)], "through the grass to the stump");
    // Not other things in front: stone stays stone to an axe.
    fill(&mut w, "stone", 6 * BLOCK, 7 * BLOCK, rows.0, rows.1);
    let r = w.apply_edit(&WorldEdit::MineBlock { block: CellPos::new(6, 2), power: 50, max_hardness: 100, back: true });
    assert!(r.removed.is_empty());
}

#[test]
fn part_of_a_block_fills_from_the_bottom_and_the_next_fills_the_rest() {
    use platypus_sim::BLOCK;
    let mut w = boxed_world(1, 1, 62);
    fill(&mut w, "stone", 1, 63, 1, 2 * BLOCK);
    let planks = w.materials().expect_id("planks");
    let block = CellPos::new(5, 2); // on the floor
    let r = w.apply_edit(&WorldEdit::PlaceBlock { block, material: planks, back: false, most: 14 });
    assert_eq!(r.placed, 14);
    assert_eq!(w.get(CellPos::new(5 * BLOCK, 2 * BLOCK)).unwrap().material, planks, "the bottom row first");
    assert!(w.get(CellPos::new(5 * BLOCK, 3 * BLOCK - 1)).unwrap().is_air(), "the top still open");
    let r = w.apply_edit(&WorldEdit::PlaceBlock { block, material: planks, back: false, most: 100 });
    // (The rest of it, less what its rounding cuts off its open top corners.)
    let laid = platypus_sim::block_cells(block).filter(|&p| w.get(p).unwrap().material == planks).count() as u32;
    assert_eq!(r.placed + 14, laid, "the rest of it");
    assert!(laid < (BLOCK * BLOCK) as u32 && laid >= (BLOCK * BLOCK) as u32 - 8, "whole but for its rounded corners: {laid}");
}

/// A slung web's silk: a thread from rock to rock stays, whichever way it
/// runs; cut, it runs back both ways to what else holds it; lit, it burns
/// from end to end.
#[test]
fn a_thread_of_silk_holds_till_its_cut_and_burns_like_a_fuse() {
    let mut w = boxed_world(2, 2, 29);
    fill(&mut w, "stone", 10, 14, 40, 90);
    fill(&mut w, "stone", 90, 94, 40, 90);
    let silk = w.materials().expect_id("web_silk");
    let line = |w: &mut World, y0: i32, y1: i32| {
        for x in 14..90 {
            let y = y0 + (y1 - y0) * (x - 14) / 75;
            w.set(CellPos::new(x, y), Cell::new(silk, 100));
        }
    };
    let left = |w: &World| (14..90).flat_map(|x| (30..95).map(move |y| (x, y))).filter(|&(x, y)| w.get(CellPos::new(x, y)).is_some_and(|c| c.material == silk)).count();
    // Level, and slanting; a cross thread joins them.
    line(&mut w, 60, 60);
    line(&mut w, 50, 80);
    for _ in 0..200 {
        w.step();
    }
    let whole = left(&w);
    assert!(whole >= 145, "both hold: {whole}");
    // One cut: it runs back from the cut to where the other crosses it.
    w.cut_plant(CellPos::new(70, 60), [0.0; 2], 2);
    for _ in 0..200 {
        w.step();
    }
    let after = left(&w);
    assert!(after < whole - 40 && after >= 76, "the cut one's end is gone, the other's whole: {after} of {whole}");
    // Lit at one end, it's all gone.
    fill(&mut w, "fire", 16, 20, 50, 54);
    for _ in 0..1200 {
        w.step();
    }
    // (A cell flat against the rock may stay.)
    assert!(left(&w) <= 3, "burnt from end to end: {} left", left(&w));
}

#[test]
fn cobwebs_hang_from_a_ceiling_and_nothing_else() {
    let mut w = boxed_world(2, 2, 29);
    fill(&mut w, "stone", 20, 40, 80, 84);
    fill(&mut w, "cobweb", 20, 30, 74, 80); // under the ceiling
    fill(&mut w, "cobweb", 60, 64, 70, 74); // in the air
    fill(&mut w, "moss", 60, 64, 72, 73); // (a plant that doesn't hang: gone too)
    let web = w.materials().expect_id("cobweb");
    for _ in 0..30 {
        w.step();
    }
    let at = |x0: i32, x1: i32, y0: i32, y1: i32| (x0..x1).flat_map(|x| (y0..y1).map(move |y| CellPos::new(x, y))).filter(|&p| w.get(p).is_some_and(|c| c.material == web)).count();
    assert_eq!(at(20, 30, 74, 80), 60, "the web under the ceiling stays");
    assert_eq!(at(60, 64, 70, 74), 0, "a web in the air falls apart");
}

// ---- wand lightning ---------------------------------------------------------

/// A zap reaches what it's aimed at through open air, lighting the
/// background it passes; a wall stops it; the step reports it, with the
/// burst where it ended.
#[test]
fn a_zap_reaches_its_target_and_a_wall_stops_it() {
    let mut w = boxed_world(3, 1, 11);
    fill_bg(&mut w, "wood", 20, 60, 16, 26);
    let end = w.zap(CellPos::new(10, 20), CellPos::new(150, 20));
    assert!((end.x - 150).abs() <= 1 && (end.y - 20).abs() <= 1, "open air all the way: ended at {end:?}");
    let stats = w.step();
    assert_eq!(stats.zaps.len(), 1);
    assert_eq!(stats.zaps[0].to, end);
    assert!(stats.detonated.iter().any(|&(at, ..)| at == end), "it bursts where it ends");
    let caught = (20..60).any(|x| w.get_bg(CellPos::new(x, 20)).is_some_and(|c| c.flags & platypus_sim::cell::flags::BURNING != 0));
    assert!(caught, "the wood it passed caught");

    let mut w = boxed_world(3, 1, 12);
    fill(&mut w, "stone", 80, 84, 1, 60);
    let end = w.zap(CellPos::new(10, 20), CellPos::new(150, 20));
    assert!((79..=84).contains(&end.x), "the wall stops it: ended at {end:?}");
}

/// Acid lasts: each cell eats several before it's spent, so a little acid
/// digs a pit bigger than itself; glass (inert) holds it.
#[test]
fn acid_eats_more_than_itself_and_not_glass() {
    let m = mats();
    let (dirt, glass, acid) = (m.expect_id("dirt"), m.expect_id("glass"), m.expect_id("acid"));
    let mut w = boxed_world(2, 1, 21);
    fill(&mut w, "dirt", 10, 50, 1, 30);
    fill(&mut w, "glass", 70, 110, 1, 30);
    fill(&mut w, "acid", 25, 35, 30, 33);
    fill(&mut w, "acid", 85, 95, 30, 33);
    let (dirt0, glass0) = (count(&w, dirt), count(&w, glass));
    for _ in 0..3000 {
        w.step();
    }
    let eaten = dirt0 - count(&w, dirt);
    assert!(eaten > 60, "30 cells of acid ate {eaten} dirt");
    assert_eq!(count(&w, glass), glass0, "glass is inert");
    assert!(count(&w, acid) >= 25, "the acid on glass is still there");
}

/// Lightning into water charges the whole pool it's connected to, and no
/// more: not a separate puddle, not dry ground.
#[test]
fn a_zap_into_water_charges_the_whole_pool() {
    let mut w = boxed_world(3, 1, 13);
    fill(&mut w, "stone", 20, 140, 1, 12);
    fill(&mut w, "water", 30, 90, 12, 20);
    fill(&mut w, "stone", 90, 94, 12, 22);
    fill(&mut w, "water", 94, 130, 12, 20);
    let end = w.zap(CellPos::new(60, 50), CellPos::new(60, 15));
    let stats = w.step();
    let z = &stats.zaps[0];
    assert_eq!(z.to, end);
    assert!(z.charged.len() >= 60 * 8 - 20, "the whole first pool: {}", z.charged.len());
    assert!(z.charged.iter().all(|p| p.x < 90), "not the pool across the wall");
}

/// A splash landing under water (an acid bolt into a pool) isn't lost: each
/// cell takes a place in the water and the water it displaced goes up to the
/// surface, so there's as much of both after (acid diluting into water
/// meanwhile still counts: it becomes water).
#[test]
fn a_splash_under_water_lands_in_it() {
    let m = mats();
    let (acid, water) = (m.expect_id("acid"), m.expect_id("water"));
    let mut w = boxed_world(2, 1, 31);
    fill(&mut w, "glass", 20, 90, 1, 3);
    fill(&mut w, "glass", 18, 20, 1, 40);
    fill(&mut w, "glass", 90, 92, 1, 40);
    fill(&mut w, "water", 20, 90, 3, 30);
    let water0 = count(&w, water);
    w.splash([55.0, 12.0], acid, 100, 1.0);
    run_until_landed(&mut w, 400);
    assert!(count(&w, acid) > 50, "the acid landed in the water ({})", count(&w, acid));
    assert_eq!(count(&w, acid) + count(&w, water), water0 + 100, "and nothing was lost");
}

/// Acid in water dilutes: given time, it's all water.
#[test]
fn water_dilutes_acid() {
    let m = mats();
    let (acid, water) = (m.expect_id("acid"), m.expect_id("water"));
    let mut w = boxed_world(2, 1, 43);
    fill(&mut w, "glass", 20, 60, 1, 3);
    fill(&mut w, "water", 20, 60, 3, 20);
    fill(&mut w, "acid", 36, 44, 20, 24);
    let total = count(&w, acid) + count(&w, water);
    for _ in 0..6000 {
        w.step();
    }
    assert_eq!(count(&w, acid), 0, "diluted away");
    assert_eq!(count(&w, water), total, "into water");
}

/// The sky's lightning striking a pool charges all of it, like a wand's.
#[test]
fn lightning_into_water_charges_the_pool() {
    let mut w = boxed_world(3, 2, 61);
    fill(&mut w, "stone", 20, 140, 1, 12);
    fill(&mut w, "water", 30, 90, 12, 20);
    w.apply_edit(&WorldEdit::Lightning { x: 60, from_y: 120 });
    let stats = w.step();
    let strike = stats.lightning.first().expect("it struck");
    assert!(strike.charged.len() >= 60 * 8 - 40, "the whole pool: {}", strike.charged.len());
}

/// A blast in a pool throws the water up (a geyser) and flashes some to
/// steam; none of it just vanishes.
#[test]
fn a_blast_in_water_throws_it_up() {
    let m = mats();
    let (water, steam) = (m.expect_id("water"), m.expect_id("steam"));
    let mut w = boxed_world(3, 2, 71);
    fill(&mut w, "stone", 20, 170, 1, 10);
    fill(&mut w, "water", 40, 150, 10, 40);
    let before = count(&w, water);
    w.apply_edit(&WorldEdit::Explode { center: CellPos::new(95, 36), radius: 12, power: 110 });
    let flying = w.particles().iter().filter(|p| p.cell.material == water).count();
    let after = count(&w, water) + flying + count(&w, steam);
    assert_eq!(after, before, "water: in the pool, in the air or steam");
    assert!(flying > 200, "a geyser ({flying} thrown)");
    assert!(w.particles().iter().filter(|p| p.cell.material == water).all(|p| p.vel[1] > 0.0), "thrown up");
    assert!(count(&w, steam) > 10, "some flashed to steam");
}

/// Water deeper than a chunk is tall: its pressure looks up the column no
/// further than the step can see (a 72-cell look read past the chunks it
/// held, and panicked).
#[test]
fn a_pool_deeper_than_a_chunk_settles() {
    let mut w = boxed_world(2, 5, 71);
    fill(&mut w, "stone", 1, 127, 1, 4);
    fill(&mut w, "water", 20, 60, 4, 280);
    for _ in 0..300 {
        w.step();
    }
    assert!(count(&w, w.materials().expect_id("water")) > 5_000, "the water's still there");
}




/// The time a pool of molten iron (40 × 8, in a stone mould) takes to set,
/// in ticks, with a bucket of water poured over it a second in or not.
fn molten_iron_sets(water: bool) -> usize {
    let mut w = boxed_world(2, 1, 40);
    let m = w.materials().clone();
    fill(&mut w, "stone", 1, 127, 1, 20);
    for x in 44..84 {
        for y in 10..20 {
            w.set(CellPos::new(x, y), Cell::AIR);
        }
    }
    fill(&mut w, "molten_iron", 44, 84, 10, 18);
    let molten = m.expect_id("molten_iron");
    for t in 0..20_000 {
        if water && (30..90).contains(&t) {
            w.apply_edit(&WorldEdit::Paint { center: CellPos::new(64, 26), radius: 3, material: m.expect_id("water"), overwrite: false });
        }
        w.step();
        if count(&w, molten) == 0 {
            return t;
        }
    }
    panic!("it never set (water: {water})");
}

/// Water on molten metal quenches it: nothing says so but heat. The water
/// takes the metal's heat, held at 100 °C while it boils, and carries it
/// off as steam; the metal sets far sooner than it would in the air.
#[test]
fn water_quenches_molten_metal() {
    let (air, quenched) = (molten_iron_sets(false), molten_iron_sets(true));
    assert!(quenched * 10 < air * 7, "quenched it set in {quenched} ticks, in the air {air}");
}

/// Boiling takes heat: water on a hot plate stays at 100 °C, soaking it up,
/// until it's boiled away, and the plate under it is held cool the while.
#[test]
fn boiling_water_holds_at_its_point_and_cools_what_it_is_on() {
    let mut w = boxed_world(1, 1, 41);
    let m = w.materials().clone();
    fill(&mut w, "iron", 10, 50, 1, 4);
    fill(&mut w, "water", 10, 50, 4, 8);
    let plate = CellPos::new(30, 2);
    for _ in 0..240 {
        w.apply_edit(&WorldEdit::Heat { center: CellPos::new(30, 1), radius: 4, amount: 40 });
        w.step();
    }
    let held = w.temperature(plate).unwrap();
    // The same plate, dry.
    let mut dry = boxed_world(1, 1, 41);
    fill(&mut dry, "iron", 10, 50, 1, 4);
    for _ in 0..240 {
        dry.apply_edit(&WorldEdit::Heat { center: CellPos::new(30, 1), radius: 4, amount: 40 });
        dry.step();
    }
    let bare = dry.temperature(plate).unwrap();
    assert!(count(&w, m.expect_id("steam")) > 0, "it boiled");
    assert!(held + 150 < bare, "under the water the plate stayed cooler: {held} °C, dry {bare} °C");
}

/// A gas that drifts (a bloat toad's swamp gas) hangs where it was let out,
/// spreading and thinning, till it's gone; methane rises to the ceiling.
#[test]
fn drifting_gas_hangs_where_it_was_let_out() {
    let mean_height = |gas: &str| {
        let mut w = boxed_world(2, 2, 50);
        let id = w.materials().expect_id(gas);
        w.apply_edit(&WorldEdit::Paint { center: CellPos::new(64, 30), radius: 10, material: id, overwrite: false });
        for _ in 0..240 {
            w.step();
        }
        let ys: Vec<i32> = (1..127).flat_map(|x| (1..127).map(move |y| CellPos::new(x, y))).filter(|p| w.get(*p).is_some_and(|c| c.material == id)).map(|p| p.y).collect();
        (ys.iter().sum::<i32>() / ys.len().max(1) as i32, ys.len())
    };
    let (drifts, left) = mean_height("swamp_gas");
    let (rises, _) = mean_height("methane");
    assert!((20..=40).contains(&drifts) && left > 200, "swamp gas hung about where it was let out (mean height {drifts}, {left} cells)");
    assert!(rises > 100, "methane rose ({rises})");
}

/// Blight (a watcher's spit) withers the grass it lies on and, a liquid that
/// doesn't last, gives itself up as a toxic mist that hangs about.
#[test]
fn blight_withers_grass_and_gives_off_mist() {
    let mut w = boxed_world(1, 1, 60);
    let m = w.materials().clone();
    fill(&mut w, "dirt", 1, 63, 1, 8);
    fill(&mut w, "grass", 1, 63, 8, 9);
    fill(&mut w, "blight", 20, 40, 9, 12);
    let (grass, blight, mist) = (m.expect_id("grass"), m.expect_id("blight"), m.expect_id("blight_mist"));
    let grass0 = count(&w, grass);
    let blight0 = count(&w, blight);
    let mut most_mist = 0;
    for _ in 0..6_000 {
        w.step();
        most_mist = most_mist.max(count(&w, mist));
    }
    assert!(count(&w, grass) < grass0, "it withered the grass under it ({} of {grass0} left)", count(&w, grass));
    assert!(count(&w, blight) < blight0 / 2, "most of it went ({} of {blight0} left)", count(&w, blight));
    assert!(most_mist > 10, "as a mist ({most_mist} at most)");
}


/// A blade through tall grass: the stalk above the cut flies off as
/// clippings (that vanish), the stubble below stays, its neighbour's whole.
#[test]
fn a_cut_plant_loses_what_was_above_the_blade() {
    let mut w = boxed_world(1, 1, 3);
    let (grass, tall) = (w.materials().expect_id("grass"), w.materials().expect_id("tall_grass"));
    for x in 20..24 {
        w.set(CellPos::new(x, 1), Cell::new(grass, 0));
        for y in 2..14 {
            w.set(CellPos::new(x, y), Cell::new(tall, 0));
        }
    }
    let cut = w.cut_plant(CellPos::new(21, 6), [1.0, 0.0], 2);
    assert_eq!(cut, 8, "6..14 cut");
    assert!((2..6).all(|y| w.get(CellPos::new(21, y)).unwrap().material == tall), "stubble stays");
    assert!((6..14).all(|y| w.get(CellPos::new(21, y)).unwrap().is_air()));
    assert_eq!(count(&w, tall), 4 * 12 - 8, "its neighbours untouched");
    assert_eq!(w.particles().iter().filter(|p| p.landing == Landing::Vanish).count(), 8);
    // (Not stone: nothing to cut.)
    assert_eq!(w.cut_plant(CellPos::new(0, 5), [1.0, 0.0], 2), 0);
}

/// A blow into a pool throws its surface up; it all comes back down,
/// nothing made or lost.
#[test]
fn a_slosh_throws_the_surface_and_loses_nothing() {
    let mut w = boxed_world(1, 1, 4);
    let water = w.materials().expect_id("water");
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(32, 6), radius: 5, material: water, overwrite: false });
    run_until_asleep(&mut w, 2_000);
    let before = count(&w, water);
    let top = (1..CHUNK).rev().find(|&y| w.get(CellPos::new(32, y)).unwrap().material == water).unwrap();
    let flew = w.slosh([32.5, top as f32 - 0.5], [0.3, 1.0], 10, 2.5, 0.5);
    assert_eq!(flew, 10);
    assert_eq!(count(&w, water) + w.particles().len(), before, "in the air or in the pool");
    run_until_asleep(&mut w, 3_000);
    assert_eq!(count(&w, water), before, "all of it back");
    // (Deep under nothing: no surface near, nothing flies.)
    assert_eq!(w.slosh([32.5, 50.0], [0.0, 1.0], 10, 2.5, 0.5), 0);
}

/// A door, three blocks on a floor: opened, a body passes (its edge at its
/// hinge and its leaf swung back are drawn, of `door_open`: passable; past
/// the leaf it's clear); shut again, it's whole and solid.
#[test]
fn a_door_opens_and_shuts() {
    use platypus_sim::BLOCK;
    let mut w = boxed_world(1, 1, 64);
    fill(&mut w, "stone", 1, 63, 1, 2 * BLOCK);
    let (door, open) = (w.materials().expect_id("door"), w.materials().expect_id("door_open"));
    for dy in 0..3 {
        w.apply_edit(&WorldEdit::PlaceBlock { block: CellPos::new(4, 2 + dy), material: door, back: false, most: u32::MAX });
    }
    let mid = CellPos::new(4 * BLOCK + 4, 3 * BLOCK + 4);
    let (blocks, shut) = w.door_at(mid).expect("a door there");
    assert_eq!(blocks.len(), 3, "its three blocks");
    assert!(shut);
    w.apply_edit(&WorldEdit::ToggleDoor { cell: mid });
    assert_eq!(w.get(mid).unwrap().material, open, "open: its leaf swung back, drawn");
    assert!(w.get(CellPos::new(4 * BLOCK + 7, 3 * BLOCK + 4)).unwrap().is_air(), "past the leaf it's clear");
    assert_eq!(w.get(CellPos::new(4 * BLOCK, 3 * BLOCK + 4)).unwrap().material, open, "its edge along the hinge stays");
    let solid = (2 * BLOCK..5 * BLOCK).flat_map(|y| (4 * BLOCK..5 * BLOCK).map(move |x| CellPos::new(x, y))).filter(|&p| w.is_solid(p)).count();
    assert_eq!(solid, 0, "nothing of an open door is in a body's way");
    assert!(!w.door_at(mid).unwrap().1, "it's open");
    w.apply_edit(&WorldEdit::ToggleDoor { cell: CellPos::new(4 * BLOCK, 3 * BLOCK + 4) });
    assert_eq!(w.get(mid).unwrap().material, door, "shut again");
    let n = (2 * BLOCK..5 * BLOCK).flat_map(|y| (4 * BLOCK..5 * BLOCK).map(move |x| (x, y))).filter(|&(x, y)| w.get(CellPos::new(x, y)).unwrap().material == door).count();
    assert_eq!(n as i32, 3 * BLOCK * BLOCK, "whole");
}

/// Blood dries away from the top of a puddle while the sweep passes; what a
/// living thing holds (a slime's goo, HELD) stays; water stays.
#[test]
fn blood_dries_from_the_top_and_held_goo_stays() {
    let mut w = boxed_world(2, 2, 3);
    let m = w.materials().clone();
    let (blood, goo, water) = (m.expect_id("blood"), m.expect_id("green_goo"), m.expect_id("water"));
    for x in 10..20 {
        for y in 1..4 {
            w.set(CellPos::new(x, y), Cell::new(blood, 0));
        }
    }
    for x in 30..40 {
        let mut c = Cell::new(goo, 0);
        c.flags |= platypus_sim::cell::flags::HELD;
        c.life = 10;
        w.set(CellPos::new(x, 1), c);
        w.set(CellPos::new(x + 20, 1), Cell::new(water, 0));
    }
    let before = count(&w, blood);
    for _ in 0..4000 {
        w.step();
        w.sweep_specks(CellPos::new(64, 64), (64, 64));
        // (A slime holds its goo again every tick: so it stays held.)
        for x in 30..40 {
            if let Some(mut c) = w.get(CellPos::new(x, 1)).filter(|c| c.material == goo) {
                c.flags |= platypus_sim::cell::flags::HELD;
                c.life = 10;
                w.set(CellPos::new(x, 1), c);
            }
        }
    }
    let left = count(&w, blood);
    assert!(left < before / 2, "blood {before} -> {left}");
    assert_eq!(count(&w, goo), 10, "held goo stays");
    assert_eq!(count(&w, water), 10, "water stays");
}

/// Rain on earth soaks in: on a floor half soil, half stone, the same
/// light rain leaves far less water standing on the soil (`soaks`), and
/// what stands is marked as rain. (A downpour still pools: once water
/// covers the earth, drops land on water; that dries where no one is.)
#[test]
fn rain_soaks_into_earth_and_stands_on_stone() {
    let mut w = boxed_world(2, 1, 9);
    let m = w.materials().clone();
    let (soil, water) = (m.expect_id("soil"), m.expect_id("water"));
    let stone = m.expect_id("stone");
    for x in 1..CHUNK {
        w.set(CellPos::new(x, 1), Cell::new(soil, 0));
    }
    // (A wall between the halves: what stands on the stone doesn't run
    // onto the soil.)
    for y in 1..30 {
        w.set(CellPos::new(CHUNK, y), Cell::new(stone, 0));
    }
    let drop = Cell::new(water, 0);
    for i in 0..15_000u32 {
        let x = 2.0 + (i % 6000) as f32 * (2.0 * CHUNK as f32 - 4.0) / 6000.0;
        let y = 20.0 + (i / 6000) as f32 * 3.0;
        w.emit(Particle::new([x, y], [0.0, -1.0], drop, 400, Landing::Rain));
    }
    for _ in 0..600 {
        w.step();
    }
    let side = |from: i32, to: i32| (from..to).flat_map(|x| (1..CHUNK).map(move |y| CellPos::new(x, y))).filter(|&p| w.get(p).is_some_and(|c| c.material == water)).count();
    let (on_soil, on_stone) = (side(1, CHUNK), side(CHUNK + 1, 2 * CHUNK - 1));
    assert!(on_stone > 40, "rain stood on the stone: {on_stone}");
    assert!((on_soil as f32) < on_stone as f32 * 0.5, "far less stood on the soil: {on_soil} against {on_stone}");
    let marked = w.chunks().flat_map(|c| c.cells()).filter(|c| c.material == water).all(|c| c.marks & platypus_sim::cell::marks::RAIN != 0);
    assert!(marked && count(&w, water) > 0, "what stands is marked as rain");
}

/// A deep tank of water with a hole in its floor drains into the cave under
/// it: all of it gets there, its surface sinks level as it goes (the gap a
/// cell leaves at the bottom is filled from the top, not climbing up through
/// the body), and nothing's left hanging over air.
#[test]
fn a_deep_tank_drains_from_its_surface() {
    let mut w = boxed_world(2, 4, 72);
    let water = w.materials().expect_id("water");
    // Rock to y 84, a cave in it, a tank on it with a two-cell hole down.
    fill(&mut w, "stone", 1, 127, 1, 84);
    for x in 10..118 {
        for y in 10..60 {
            w.set(CellPos::new(x, y), Cell::AIR);
        }
    }
    fill(&mut w, "stone", 36, 40, 84, 210);
    fill(&mut w, "stone", 80, 84, 84, 210);
    fill(&mut w, "water", 40, 80, 84, 200);
    let before = count(&w, water);
    for x in 59..61 {
        for y in 60..84 {
            w.set(CellPos::new(x, y), Cell::AIR);
        }
    }
    // Part way: the surface level across the tank (a few cells of ripple).
    for _ in 0..400 {
        w.step();
    }
    let top = |w: &World, x: i32| (84..210).rev().find(|&y| w.get(CellPos::new(x, y)).is_some_and(|c| c.material == water)).unwrap_or(83);
    let tops: Vec<i32> = (40..80).map(|x| top(&w, x)).collect();
    let (lo, hi) = (*tops.iter().min().unwrap(), *tops.iter().max().unwrap());
    assert!(hi < 199, "it's draining (surface at {hi})");
    assert!(hi - lo <= 4, "its surface sinks level: {lo}..{hi}");
    // No gap hangs in the body: under its surface, every cell of it is water.
    for x in 41..79 {
        for y in 85..top(&w, x) {
            assert!(w.get(CellPos::new(x, y)).is_some_and(|c| c.material == water), "a gap in the body at ({x}, {y}) under its surface {}", top(&w, x));
        }
    }
    run_until_asleep(&mut w, 20_000);
    assert_eq!(count(&w, water), before, "every drop's somewhere");
    assert!((40..80).all(|x| top(&w, x) <= 84), "the tank's empty");
}

/// Kelp under water stays: water neither crushes it nor flows into it, and
/// the pool round it settles and sleeps.
#[test]
fn kelp_stands_in_still_water() {
    let mut w = boxed_world(1, 1, 73);
    let kelp = w.materials().expect_id("glowkelp");
    fill(&mut w, "stone", 1, 63, 1, 6);
    fill(&mut w, "water", 1, 63, 6, 40);
    for x in (6..60).step_by(6) {
        fill(&mut w, "glowkelp", x, x + 1, 6, 6 + (x % 20) + 6);
    }
    let before = count(&w, kelp);
    run_until_asleep(&mut w, 3_000);
    assert_eq!(count(&w, kelp), before, "the kelp's all there");
}

/// A world wrapping `w` chunks round (one tall): a stone floor, no walls.
fn ring_world(w: i32, seed: u64) -> World {
    let m = mats();
    let stone = Cell::new(m.expect_id("stone"), 0);
    let mut world = World::new(seed, m);
    world.set_wrap(Some(w * CHUNK));
    for cx in 0..w {
        world.insert_chunk(Chunk::filled(ChunkPos::new(cx, 0), Cell::AIR));
    }
    for x in 0..w * CHUNK {
        world.set(CellPos::new(x, 0), stone);
    }
    world
}

#[test]
fn a_wrapping_world_is_one_world_round_its_seam() {
    let mut w = ring_world(4, 1);
    let width = 4 * CHUNK;
    let sand = w.materials().expect_id("sand");
    // x and x + width are one column, either way round.
    w.set(CellPos::new(width + 3, 10), Cell::new(sand, 0));
    assert_eq!(w.get(CellPos::new(3, 10)).unwrap().material, sand);
    assert_eq!(w.get(CellPos::new(3 - 2 * width, 10)).unwrap().material, sand);
    assert!(w.is_loaded(ChunkPos::new(-1, 0)) && w.is_loaded(ChunkPos::new(4, 0)));
    w.set(CellPos::new(3, 10), Cell::AIR);
    // Water poured just before the seam runs on over it and levels out
    // either side, all of it kept.
    let water = w.materials().expect_id("water");
    w.apply_edit(&WorldEdit::Paint { center: CellPos::new(width - 6, 30), radius: 12, material: water, overwrite: false });
    let before = count(&w, water);
    run_until_asleep(&mut w, 6_000);
    assert_eq!(count(&w, water), before, "water is conserved");
    let wet = |x: i32| w.get(CellPos::new(x, 1)).unwrap().material == water;
    let past = (0..CHUNK).take_while(|&x| wet(x)).count();
    let before_seam = (1..CHUNK).take_while(|&d| wet(width - d)).count();
    assert!(past > 20 && before_seam > 20, "the water spread {before_seam} before the seam and {past} past it");
}

#[test]
fn a_wrapping_world_reports_near_its_focus() {
    let mut w = ring_world(4, 2);
    let width = 4 * CHUNK;
    w.set_focus(width - 10);
    assert_eq!(w.near(5), width + 5);
    assert_eq!(w.near(width - 30), width - 30);
    assert_eq!(w.near(5 - width), width + 5);
    // Debris thrown past the seam is drawn where the focus is, not a
    // world away.
    let stone = w.materials().expect_id("stone");
    w.emit(Particle::new([3.0, 40.0], [0.5, 0.0], Cell::new(stone, 0), 60, Landing::Settle));
    w.step();
    let x = w.particles()[0].pos[0];
    assert!((x - (width as f32 + 3.0)).abs() < 3.0, "a particle at {x}");
}

#[test]
fn a_piece_with_aerolite_in_it_floats_free() {
    let mut w = boxed_world(2, 2, 3);
    let (stone, aero) = (w.materials().expect_id("stone"), w.materials().expect_id("aerolite_ore"));
    // Two rocks hanging in the air: one with aerolite in it, one without.
    for (x0, with) in [(20, true), (80, false)] {
        for y in 60..70 {
            for x in x0..x0 + 12 {
                let m = if with && y < 62 { aero } else { stone };
                w.set(CellPos::new(x, y), Cell::new(m, 0));
            }
        }
    }
    w.loosen_fragments(CellPos::new(26, 65), 10);
    w.loosen_fragments(CellPos::new(86, 65), 10);
    let freed = w.take_freed();
    assert_eq!(freed.len(), 1, "the one with aerolite freed");
    assert_eq!(freed[0].len(), 120, "all of it");
    let loose = |x: i32| w.get(CellPos::new(x, 65)).unwrap().flags & platypus_sim::cell::flags::LOOSE != 0;
    assert!(!loose(26), "it holds itself up");
    assert!(!loose(86) && w.get(CellPos::new(86, 65)).unwrap().is_air() && w.bodies().len() == 1, "the other falls, whole");
}

/// A spring (a sky island's waterfall) pours its spray out of a rock face
/// for ever, falling as a sheet, gone to mist on the way down; it never
/// sleeps.
#[test]
fn a_spring_pours_a_waterfall_for_ever() {
    let mut w = boxed_world(3, 6, 5);
    let (stone, spring, spray, mist) = {
        let m = w.materials();
        (m.expect_id("stone"), m.expect_id("spring"), m.expect_id("spray"), m.expect_id("spray_mist"))
    };
    // A rock hanging high up, its right face a spring six cells tall.
    for y in 330..350 {
        for x in 40..70 {
            w.set(CellPos::new(x, y), Cell::new(stone, 0));
        }
    }
    for y in 336..342 {
        w.set(CellPos::new(70, y), Cell::new(spring, 0));
    }
    // (Falling: what's in the air under it, not what's landed.)
    let falling = |w: &World| (71..80).flat_map(|x| (60..336).map(move |y| CellPos::new(x, y))).filter(|&p| w.get(p).is_some_and(|c| c.material == spray)).count();
    for tick in 0..300 {
        w.step();
        if tick % 50 == 49 {
            eprintln!("tick {tick}: {} spray falling, {} mist", falling(&w), count(&w, mist));
        }
        if tick >= 100 {
            assert!(falling(&w) > 300, "a sheet of spray falling at tick {tick}: {}", falling(&w));
        }
    }
    assert!(count(&w, mist) > 0, "and mist under it");
    // (Its columns: out to the spout's reach.)
    let cols = (71..80).filter(|&x| (200..330).any(|y| w.get(CellPos::new(x, y)).is_some_and(|c| c.material == spray))).count();
    assert!(cols >= 3, "falling {cols} wide");
}

/// In the void (no gravity, no air, bitterly cold: `Climate::weightless`):
/// sand and water hang where they're put, a lone speck of sand drifts,
/// fire goes out, and the water freezes where it hangs.
/// In the void, a lump cut free drifts off as a body, away from the cut
/// (not hanging there as rubble); a crumb drifts off as dust; a lump
/// left alone (or water that freezes into one) stays where it is.
#[test]
fn in_the_void_what_is_cut_free_drifts_off() {
    let mut w = boxed_world(2, 2, 8);
    w.set_climate(platypus_sim::Climate { weightless: (-200, -100), ..Default::default() });
    let stone = w.materials().expect_id("stone");
    fill(&mut w, "stone", 40, 52, 60, 72);
    fill(&mut w, "stone", 90, 92, 60, 62);
    for _ in 0..30 {
        w.step();
    }
    assert!(w.bodies().is_empty(), "left alone, nothing drifts");
    // A bite out of the lump's left side.
    w.apply_edit(&WorldEdit::Dig { center: CellPos::new(39, 66), radius: 2, max_hardness: 255 });
    assert_eq!(w.bodies().len(), 1, "the lump came away");
    let v = w.bodies()[0].vel;
    assert!(v[0] > 0.05, "away from the bite ({v:?})");
    // A crumb cut off: dust, gone from where it was.
    w.apply_edit(&WorldEdit::Dig { center: CellPos::new(90, 60), radius: 1, max_hardness: 255 });
    for _ in 0..30 {
        w.step();
    }
    let hanging = (88..96).flat_map(|x| (58..66).map(move |y| CellPos::new(x, y))).filter(|&p| w.get(p).is_some_and(|c| c.material == stone)).count();
    assert_eq!(hanging, 0, "the crumb drifted off");
    assert_eq!(w.bodies().len(), 1, "the lump drifts on (no settling in the middle of nothing)");
}

#[test]
fn in_the_void_nothing_falls_and_nothing_burns() {
    let mut w = boxed_world(2, 2, 7);
    w.set_climate(platypus_sim::Climate { weightless: (-200, -100), ..Default::default() });
    let id = |w: &World, n: &str| w.materials().expect_id(n);
    let (sand, water, ice, fire) = (id(&w, "sand"), id(&w, "water"), id(&w, "ice"), id(&w, "fire"));
    fill(&mut w, "sand", 20, 30, 60, 70);
    fill(&mut w, "water", 60, 70, 60, 70);
    fill(&mut w, "fire", 40, 44, 100, 104);
    let speck = CellPos::new(100, 90);
    w.set(speck, Cell::new(sand, 0));
    for _ in 0..120 {
        w.step();
    }
    let within = |w: &World, m: MaterialId, x0: i32, x1: i32| (x0..x1).flat_map(|x| (60..70).map(move |y| CellPos::new(x, y))).filter(|&p| w.get(p).is_some_and(|c| c.material == m)).count();
    assert_eq!(within(&w, sand, 20, 30), 100, "the sand hangs as it was put");
    assert_eq!(within(&w, water, 60, 70) + within(&w, ice, 60, 70), 100, "the water hangs as a blob (freezing), not spreading");
    assert_eq!(count(&w, fire), 0, "no air: the fire's out");
    assert!(w.get(speck).is_some_and(|c| c.is_air()), "the lone speck drifted off");
    let near = (-12..=12).flat_map(|dy| (-12..=12).map(move |dx| speck.offset(dx, dy))).any(|p| w.get(p).is_some_and(|c| c.material == sand));
    assert!(near, "but not far: it drifts, not falls");
    for _ in 0..600 {
        w.step();
    }
    assert!(count(&w, ice) > 50, "the cold froze the blob ({} ice, {} water)", count(&w, ice), count(&w, water));
    assert_eq!(within(&w, ice, 60, 70) + within(&w, water, 60, 70), 100, "where it hung");
}

/// Spilt blood doesn't lie for ever: a pool of it on earth drains into the
/// ground and dries from its top, gone in a minute or two; on rock it only
/// dries, slower; water, not spilt goo, stays as it was.
#[test]
fn spilt_blood_drains_into_earth_and_dries_off_rock() {
    let pool = |ground: &str, liquid: &str, ticks: usize| {
        let mut w = boxed_world(64, 64, 5);
        let (g, l, stone) = (w.materials().expect_id(ground), w.materials().expect_id(liquid), w.materials().expect_id("stone"));
        // A bed of the ground, stone walls, a pool 20 across and 4 deep.
        for x in 10..40 {
            for y in 1..10 {
                w.set(CellPos::new(x, y), platypus_sim::Cell::new(if (15..35).contains(&x) && y >= 6 { l } else if y < 6 { g } else { stone }, 0));
            }
        }
        let count = |w: &World| (1..63).flat_map(|y| (1..63).map(move |x| CellPos::new(x, y))).filter(|&p| w.get(p).is_some_and(|c| c.material == l)).count();
        let before = count(&w);
        for _ in 0..ticks {
            w.sweep_specks(CellPos::new(32, 32), (720, 420));
            w.step();
        }
        (before, count(&w))
    };
    // (A minute and a half, the sweep as wide as the game's.)
    let (before, left) = pool("dirt", "blood", 5_400);
    assert_eq!(before, 80);
    assert_eq!(left, 0, "on earth: gone in a minute and a half");
    let (_, on_rock_soon) = pool("stone", "blood", 5_400);
    assert!(on_rock_soon > 0, "on rock it's slower: only its top dries");
    let (_, on_rock) = pool("stone", "blood", 18_000);
    assert_eq!(on_rock, 0, "on rock: dried in five minutes");
    let (_, water) = pool("dirt", "water", 5_400);
    assert_eq!(water, 80, "water isn't spilt blood: it stays");
}

/// A slime's goo flung at a stone floor bounces (`bouncy`): it comes back
/// up off it, lower each time, then lands; water lands where it strikes.
#[test]
fn flung_goo_bounces_before_it_lands() {
    let drop = |liquid: &str| {
        let mut w = boxed_world(64, 64, 5);
        let (l, stone) = (w.materials().expect_id(liquid), w.materials().expect_id("stone"));
        for x in 1..63 {
            for y in 1..4 {
                w.set(CellPos::new(x, y), platypus_sim::Cell::new(stone, 0));
            }
        }
        // (One drop, thrown straight down from 30 cells up.)
        w.spill([32.5, 34.5], [0.0, -1.0], l, 1, 2.0, 0.0);
        let (mut bounces, mut rising, mut ticks) = (0, false, 0);
        while !w.particles().is_empty() && ticks < 600 {
            w.step();
            ticks += 1;
            let up = w.particles().first().is_some_and(|p| p.vel[1] > 0.0);
            if up && !rising {
                bounces += 1;
            }
            rising = up;
        }
        let landed = (1..63).flat_map(|y| (1..63).map(move |x| CellPos::new(x, y))).filter(|&p| w.get(p).is_some_and(|c| c.material == l)).count();
        (bounces, landed, ticks)
    };
    let (bounces, landed, ticks) = drop("green_goo");
    assert!(bounces >= 2, "goo bounced {bounces} times");
    assert_eq!(landed, 1, "and landed, as itself");
    assert!(ticks < 400, "in a few seconds ({ticks} ticks)");
    let (bounces, landed, _) = drop("water");
    assert_eq!((bounces, landed), (0, 1), "water lands where it strikes");
}

#[test]
fn cold_quenches_flames_and_burning_background_wood() {
    let mut w = boxed_world(1, 1, 7);
    let wood = w.materials().expect_id("wood");
    let fire = w.materials().expect_id("fire");
    let p = CellPos::new(32, 32);
    // Burning background wooden wall with an active foreground flame right in front of it.
    let mut bg = Cell::new(wood, 120);
    bg.flags |= platypus_sim::cell::flags::BURNING;
    bg.heat = 520;
    w.set_bg(p, bg);
    w.set(p, Cell::new(fire, 120));

    // A cold pulse (like Rimebreath's frost_breath) snuffs both the flame and the burning wall behind it.
    w.apply_edit(&WorldEdit::Heat { center: p, radius: 5, amount: -85 });
    w.apply_edit(&WorldEdit::Heat { center: p, radius: 5, amount: -85 });

    let fg_now = w.get(p).unwrap();
    let bg_now = w.get_bg(p).unwrap();
    assert_ne!(fg_now.material, fire, "foreground flame should be extinguished");
    assert_eq!(bg_now.flags & platypus_sim::cell::flags::BURNING, 0, "burning background wood should be quenched even with flame in front");
}
