//! Great hollows: here and there in the underground, where caves are small,
//! a chamber opened out into a chasm (`WIDE` × `TALL`), its back wall whole
//! (the caverns' great spaces, further down, have none), rock ledges out
//! from its sides to climb by.
//!
//! Each is one of the planned chambers grown, once its tunnels are laid:
//! they came to its middle, and now open into it wherever its walls are.
//! Nothing else of the world moves: the same seed has the same caves round
//! them. Only a chamber with room for it: dry rock all round, well under
//! the ground and over the caverns, no pool or start cavern in reach.
//! Some are spiders' (`lairs.ron`: `great`).

use platypus_sim::rng::hash;

use crate::caves::{Chamber, Ground, Shelf};

/// Half their width and height (cells).
const WIDE: (f32, f32) = (175.0, 300.0);
const TALL: (f32, f32) = (125.0, 225.0);
/// How many, in the reference world (`large`: four times it, one to every
/// 1 500 cells across), and how far apart at least (middle to middle).
const HOLLOWS: f64 = 33.0;
const APART: f32 = 1_100.0;
/// Rock over one, at least, and between it and the caverns; and between it
/// and a pool.
const COVER: f32 = 260.0;
const UNDER: f32 = 60.0;
const DRY: f32 = 40.0;
/// Its edge can be this much further out than its radii (`Caves::rim_at`).
const RAGGED: f32 = 1.35;
/// Ledges: a place for one every so far up each side, how often there is
/// one, how far out from the wall (a share of the way to the middle), how
/// thick at the wall.
const LEDGE_EVERY: (f32, f32) = (38.0, 62.0);
const LEDGE_CHANCE: f32 = 0.72;
const LEDGE_OUT: (f32, f32) = (0.22, 0.58);
pub(crate) const LEDGE_THICK: f32 = 15.0;

/// Opens out as many as the world's width asks for.
pub(crate) fn open(seed: u64, g: &Ground, chambers: &mut [Chamber]) {
    let roll = |i: usize, salt: u64| (hash(&[seed, 0x6EA7, salt, i as u64]) % 10_000) as f32 / 10_000.0;
    let within = |r: f32, (lo, hi): (f32, f32)| lo + r * (hi - lo);
    let want = ((HOLLOWS * g.scale.count).round() as usize).max(1);
    let mut order: Vec<usize> = (0..chambers.len()).filter(|&i| chambers[i].y > g.caverns_top as f32).collect();
    order.sort_by_key(|&i| hash(&[seed, 0x6EA6, i as u64]));
    let mut made: Vec<usize> = Vec::new();
    for i in order {
        if made.len() >= want {
            break;
        }
        let (x, y) = (chambers[i].x, chambers[i].y);
        let (rx, ry) = (within(roll(i, 1), WIDE), within(roll(i, 2), TALL));
        let (ex, ey) = (rx * RAGGED, ry * RAGGED);
        if chambers[i].start || chambers[i].pool.is_some() || chambers[i].zone.is_some() || y - ey - UNDER < g.caverns_top as f32 {
            continue;
        }
        if x - ex < 200.0 || x + ex > g.width as f32 - 200.0 || made.iter().any(|&j| (chambers[j].x - x).hypot(chambers[j].y - y) < APART) {
            continue;
        }
        let roofed = ((x - ex) as i32..=(x + ex) as i32).step_by(12).all(|x| {
            let x = x.clamp(0, g.width - 1) as usize;
            g.water[x] <= 0 && g.surface[x] as f32 > y + ey + COVER
        });
        let basin = |bx: f32, by: f32, brx: f32, bry: f32| (bx - x).abs() < 1.4 * brx + ex + DRY && (by - y).abs() < 1.4 * bry + ey + DRY;
        let clear = roofed
            && !g.seas.iter().any(|s| basin(s.x, s.y, s.rx, s.ry))
            && !chambers.iter().enumerate().any(|(j, c)| j != i && (c.start || c.pool.is_some() || c.zone.is_some()) && {
                let (dx, dy) = ((c.x - x).abs() - c.rx * RAGGED - DRY, (c.y - y).abs() - c.ry * RAGGED - DRY);
                dx < ex && dy < ey
            });
        if !clear {
            continue;
        }
        // (What's swallowed whole or in part keeps no loose roof or
        // firedamp: they'd hang in the open.)
        for (j, c) in chambers.iter_mut().enumerate() {
            if j == i || (c.x - x).abs() < c.rx * RAGGED + ex + DRY && (c.y - y).abs() < c.ry * RAGGED + ey + DRY {
                (c.roof, c.gas) = (None, None);
            }
        }
        let c = &mut chambers[i];
        (c.rx, c.ry, c.great) = (rx, ry, true);
        // (Placed against its real walls after: `Caves::settle`.)
        for (s, dir) in [1.0f32, -1.0].into_iter().enumerate() {
            let mut up = y - ry * 0.72;
            let mut n = 0;
            while up < y + ry * 0.68 {
                let k = i * 512 + s * 256 + n;
                let h = (1.0 - ((up - y) / ry).powi(2)).max(0.0).sqrt();
                if roll(k, 3) < LEDGE_CHANCE {
                    c.ledges.push(Shelf { x: x - dir * rx * h, y: up.round(), dir, len: rx * h * within(roll(k, 4), LEDGE_OUT) });
                }
                up += within(roll(k, 5), LEDGE_EVERY);
                n += 1;
            }
        }
        made.push(i);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use platypus_sim::MaterialTable;

    use crate::caves::Open;
    use crate::{TerrainGen, lairs};
    use crate::plan::{Band, Preset, WorldPlan};

    #[test]
    fn hollows_are_great_dry_and_deep_in_the_underground_and_apart() {
        for (seed, preset, least) in [(1, Preset::Large, 100), (7, Preset::Large, 100), (3, Preset::Small, 2)] {
            let p = WorldPlan::new(seed, preset);
            let great: Vec<_> = p.caves.chambers.iter().filter(|c| c.great).collect();
            assert!(great.len() >= least, "seed {seed} {preset:?}: {} hollows", great.len());
            for (i, c) in great.iter().enumerate() {
                assert!((350.0..=600.0).contains(&(2.0 * c.rx)) && (250.0..=450.0).contains(&(2.0 * c.ry)), "{}×{}", 2.0 * c.rx, 2.0 * c.ry);
                assert!(!c.start && c.pool.is_none());
                for (dx, dy) in [(0.0, 0.0), (0.0, 1.3), (0.0, -1.3), (1.3, 0.0), (-1.3, 0.0)] {
                    let (x, y) = ((c.x + c.rx * dx) as i32, (c.y + c.ry * dy) as i32);
                    // (Or in a hill, over the underground's top.)
                    assert!(matches!(p.band_at(y), Band::Underground | Band::Surface | Band::Peaks), "over the caverns at {x},{y}");
                    assert!(p.surface_at(x) - y > 100, "under the ground at {x},{y}");
                }
                assert!(great[i + 1..].iter().all(|o| (o.x - c.x).hypot(o.y - c.y) > 1_000.0), "apart");
            }
        }
    }

    #[test]
    fn a_hollow_is_open_has_ledges_and_a_tunnel_in() {
        let p = WorldPlan::new(1, Preset::Large);
        let mut ledges = 0;
        let great: Vec<_> = p.caves.chambers.iter().enumerate().filter(|(_, c)| c.great).take(30).collect();
        for &(i, c) in &great {
            // Open right through its middle, but for its ledges.
            let open = (-20..=20).filter(|k| matches!(p.caves.at((c.x + c.rx * 0.03 * *k as f32) as i32, c.y as i32), Some(Open::Air))).count();
            assert!(open >= 25, "{open} of 41 open across the middle");
            ledges += c.ledges.len();
            assert!(p.caves.tunnels.iter().any(|t| t.joins.is_some_and(|(a, b)| a as usize == i || b as usize == i)), "a way in");
        }
        assert!(ledges >= great.len() * 4, "{ledges} ledges in {} hollows", great.len());
    }

    #[test]
    fn hollows_have_their_back_wall_and_a_third_are_spiders_none_near_the_top() {
        let read = |n: &str| std::fs::read_to_string(format!("{}/../../assets/data/{n}", env!("CARGO_MANIFEST_DIR"))).expect(n);
        let mats = Arc::new(MaterialTable::from_ron(&read("materials.ron")).expect("materials parse"));
        let defs = lairs::parse(&read("lairs.ron")).expect("lairs parse");
        let g = TerrainGen::new(1, Preset::Large, &mats).with_lairs(&defs, &mats);
        let p = g.plan();
        let (mut nests, mut all) = (0, 0);
        for (i, c) in p.caves.chambers.iter().enumerate() {
            let lair = g.lair_of[i].map(|k| &defs[k as usize]);
            assert!(lair.is_none_or(|l| l.great == c.great), "a hollow's lair in a hollow, and only there");
            if !c.great {
                continue;
            }
            all += 1;
            for k in 0..12 {
                let a = k as f32 * 0.52;
                let (x, y) = ((c.x + a.cos() * c.rx * 0.5) as i32, (c.y + a.sin() * c.ry * 0.5) as i32);
                let (_, back) = g.sample(x, y);
                assert_ne!(back, platypus_sim::MaterialId::AIR, "no wall behind {x},{y}");
            }
            if lair.is_some_and(|l| l.name == "spider hollow") {
                nests += 1;
                assert!(p.surface_at(c.x as i32) as f32 - c.y >= 900.0, "a nest near the top");
                // All of them there, each put down once.
                if nests <= 3 {
                    let k = |v: f32| (v as i32).div_euclid(platypus_sim::CHUNK);
                    let of: usize = lair.unwrap().keepers.iter().map(|(_, n)| *n as usize).sum();
                    let mut keepers = 0;
                    for cy in k(c.y - c.ry * 1.4)..=k(c.y + c.ry * 1.4) {
                        for cx in k(c.x - c.rx * 1.4)..=k(c.x + c.rx * 1.4) {
                            let here = g.lair_spawns(platypus_sim::ChunkPos::new(cx, cy));
                            keepers += here.iter().filter(|(at, s)| matches!(s, crate::Spawn::Keeper(who) if lair.unwrap().keepers.iter().any(|(k, _)| k == who)) && (at.x as f32 - c.x).abs() < c.rx && (at.y as f32 - c.y).abs() < c.ry * 1.4).count();
                        }
                    }
                    assert!((of - 1..=of).contains(&keepers), "{keepers} of {of} keepers");
                }
            }
        }
        assert!(nests * 5 >= all && nests * 2 <= all, "{nests} of {all} hollows are spiders'");
    }

    /// `cargo test --release -p platypus_worldgen hollow_chunks_timed --
    /// --ignored --nocapture`: against the same chunks' worth of the
    /// ordinary caves; and where the ones by the start are.
    #[test]
    #[ignore]
    fn hollow_chunks_timed() {
        let read = |n: &str| std::fs::read_to_string(format!("{}/../../assets/data/{n}", env!("CARGO_MANIFEST_DIR"))).expect(n);
        let mats = Arc::new(MaterialTable::from_ron(&read("materials.ron")).expect("materials parse"));
        let defs = lairs::parse(&read("lairs.ron")).expect("lairs parse");
        let g = TerrainGen::new(1, Preset::Large, &mats).with_lairs(&defs, &mats);
        let chunk = |v: f32| (v as i32).div_euclid(platypus_sim::CHUNK);
        let timed = |great: bool| {
            let picked: Vec<_> = g.plan().caves.chambers.iter().filter(|c| c.great == great && c.y > g.plan().caves.chambers.iter().filter(|c| c.great).map(|c| c.y).fold(f32::MAX, f32::min)).take(12).collect();
            let (mut worst, mut all, mut n) = (0.0f64, 0.0, 0);
            for c in &picked {
                for dx in -3..=3 {
                    for dy in -3..=3 {
                        let at = platypus_sim::ChunkPos::new(chunk(c.x) + dx, chunk(c.y) + dy);
                        let ms = (0..3).map(|_| { let t = std::time::Instant::now(); std::hint::black_box(g.generate(at)); t.elapsed().as_secs_f64() * 1000.0 }).fold(f64::MAX, f64::min);
                        (worst, all, n) = (worst.max(ms), all + ms, n + 1);
                    }
                }
            }
            eprintln!("great {great}: {:.3} ms a chunk, {worst:.3} the worst of {n}", all / n as f64);
        };
        // (A nest's first chunk finds its webs, its keepers' places and its
        // chest too.)
        let mut first: Vec<f64> = Vec::new();
        for (i, c) in g.plan().caves.chambers.iter().enumerate().filter(|(i, _)| g.lair_of[*i].is_some_and(|k| defs[k as usize].webs > 0)).step_by(9) {
            let at = platypus_sim::ChunkPos::new(chunk(c.x), chunk(c.y));
            let t = std::time::Instant::now();
            std::hint::black_box(g.generate_with_spawns(at));
            let a = t.elapsed().as_secs_f64() * 1000.0;
            let t = std::time::Instant::now();
            std::hint::black_box(g.generate_with_spawns(at));
            first.push(a - t.elapsed().as_secs_f64() * 1000.0);
            std::hint::black_box(i);
        }
        first.sort_by(f64::total_cmp);
        eprintln!("great nests' first chunk: {:.3} ms more, {:.3} at the 95th, {:.3} the worst of {}", first[first.len() / 2], first[first.len() * 95 / 100], first[first.len() - 1], first.len());
        timed(false);
        timed(true);
        use crate::ChunkGenerator;
        let s = g.spawn_point();
        let mut near: Vec<_> = g.plan().caves.chambers.iter().enumerate().filter(|(_, c)| c.great).collect();
        eprintln!("{} hollows; the start {},{}", near.len(), s.x, s.y);
        near.sort_by_key(|(_, c)| (c.x as i32 - s.x).abs() + (c.y as i32 - s.y).abs());
        for (i, c) in near.iter().take(8) {
            eprintln!("  {:.0},{:.0} ({:.0} × {:.0}), {:+.0} across, {:.0} down: {}", c.x, c.y, 2.0 * c.rx, 2.0 * c.ry, c.x - s.x as f32, s.y as f32 - c.y, g.lair_of[*i].map_or("empty", |k| &defs[k as usize].name));
        }
        let count = |n: &str| near.iter().filter(|(i, _)| g.lair_of[*i].is_some_and(|k| defs[k as usize].name == n)).count();
        eprintln!("spiders' {}, bats' {}", count("spider hollow"), count("bat hollow"));
    }
}
