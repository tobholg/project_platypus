//! `platypus-worldview`: the world as a picture (DESIGN §3.4), for tuning
//! generation by looking at it (a person or the model reading the PNG).
//!
//! ```text
//! cargo run -p platypus_worldview --release -- [options]
//!   --seed N              world seed (default 1)
//!   --preset small|medium|large  world size (default large)
//!   --scale N             world cells per pixel (default: the whole world ~2048 px wide)
//!   --region X,Y,W,H      only this rectangle (world cells; y up), rasterised
//!                         exactly as the game generates it (trees, shades)
//!   --out FILE            PNG to write (default worldview.png)
//!   --clearance           (with --region) open cells under ground coloured
//!                         by what fits through them: green a big cave
//!                         spider (a disc 22 across), yellow only the player
//!                         (a disc 11 across), red nothing (a crack); prints
//!                         each one's share of the open space, and how much
//!                         of the spider's room is one connected piece
//! ```
//!
//! The overview samples one cell per pixel. A strip down the left edge and
//! faint lines mark the vertical bands; the dashed cyan line is sea level; a
//! strip along the top shows the biomes (ocean blue, plains lime, forest
//! green, desert sand, tundra white, jungle dark green, swamp olive).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use platypus_sim::{CHUNK, Cell, CellPos, Chunk, ChunkPos, Kind, MaterialId, MaterialTable};
use platypus_worldgen::{Band, Biome, ChunkGenerator, Preset, TerrainGen};
use rayon::prelude::*;

struct Args {
    seed: u64,
    preset: Preset,
    scale: Option<i32>,
    region: Option<(i32, i32, i32, i32)>,
    out: PathBuf,
    clearance: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args { seed: 1, preset: Preset::Large, scale: None, region: None, out: PathBuf::from("worldview.png"), clearance: false };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--seed" => a.seed = value()?.parse().map_err(|e| format!("--seed: {e}"))?,
            "--preset" => {
                let v = value()?;
                a.preset = Preset::from_name(&v).ok_or(format!("--preset: {v}? (small, medium, large)"))?;
            }
            "--scale" => a.scale = Some(value()?.parse().map_err(|e| format!("--scale: {e}"))?),
            "--clearance" => a.clearance = true,
            "--region" => {
                let v: Vec<i32> = value()?.split(',').map(|s| s.trim().parse()).collect::<Result<_, _>>().map_err(|e| format!("--region: {e}"))?;
                let [x, y, w, h] = v[..] else { return Err("--region X,Y,W,H".into()) };
                a.region = Some((x, y, w, h));
            }
            "--out" => a.out = PathBuf::from(value()?),
            "-h" | "--help" => return Err(String::new()),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(a)
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("{e}");
            }
            eprintln!("usage: platypus-worldview [--seed N] [--preset small|medium|large] [--scale N] [--region X,Y,W,H [--clearance]] [--out FILE]");
            std::process::exit(2);
        }
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/data/materials.ron");
    let src = std::fs::read_to_string(&root).unwrap_or_else(|e| panic!("cannot read {}: {e}", root.display()));
    let mats = Arc::new(MaterialTable::from_ron(&src).unwrap_or_else(|e| panic!("{e}")));

    let t = Instant::now();
    // With the game's lairs, so the picture is the game's world.
    let lairs = std::fs::read_to_string(root.with_file_name("lairs.ron")).map_err(|e| e.to_string()).and_then(|t| platypus_worldgen::lairs::parse(&t)).unwrap_or_else(|e| {
        eprintln!("lairs.ron: {e}");
        Vec::new()
    });
    let generator = TerrainGen::new(args.seed, args.preset, &mats).with_lairs(&lairs, &mats);
    let plan = generator.plan();
    println!("plan: seed {} {} {}×{} cells, sea level {}, planned in {:.2?}", args.seed, args.preset.name(), plan.width, plan.height, plan.sea_level, t.elapsed());
    for band in Band::ALL {
        let (lo, hi) = plan.band_span(band);
        println!("  {:<12} y {lo:>6} … {hi:>6}  ({:+} … {:+} from sea level)", band.name(), lo - plan.sea_level, hi - plan.sea_level);
    }
    let regions: Vec<String> = plan.regions().iter().map(|(a, b, bi)| format!("{} {a}–{b}", bi.name())).collect();
    println!("biomes: {}", regions.join(", "));
    println!("landmarks: {}", plan.sites.list.iter().filter(|s| s.kind.is_landmark()).map(|s| format!("{} {},{},{},{}", s.kind.name(), s.x0, s.y0, s.w, s.h)).collect::<Vec<_>>().join("; "));
    let spires: Vec<String> = plan.spires.iter().filter(|s| std::env::var("SPIRES_NEAR").ok().and_then(|v| v.parse::<f32>().ok()).is_none_or(|n| (s.x - n).abs() < 12_000.0)).take(12).map(|s| format!("{:.0},{:.0} ({:.0} tall)", s.x, s.base, s.height)).collect();
    println!("{} crystal spires: {}{}", plan.spires.len(), spires.join("; "), if plan.spires.len() > 12 { "; …" } else { "" });
    println!("{} sky islands, {} trees (+{} on islands)", plan.islands.len(), plan.forest.len(), plan.island_forest.len());
    // Lakes: runs of water over land (not the oceans at the ends).
    let mut lakes = Vec::new();
    let mut x = 0;
    while x < plan.width {
        let Some(level) = plan.water_at(x) else {
            x += 1;
            continue;
        };
        let start = x;
        let mut deepest = 0;
        while x < plan.width && plan.water_at(x) == Some(level) {
            deepest = deepest.max(level - plan.surface_at(x));
            x += 1;
        }
        if plan.biome_at(start) != Biome::Ocean && plan.biome_at(x - 1) != Biome::Ocean {
            lakes.push(format!("x {start} ({} wide, {deepest} deep, {:+})", x - start, level - plan.sea_level));
        }
    }
    println!("{} lakes: {}", lakes.len(), lakes.join("; "));
    let seas: Vec<String> = plan.caves.seas.iter().map(|s| format!("x {:.0} ({:.0}×{:.0}, water to {})", s.x, 2.0 * s.rx, 2.0 * s.ry, s.table)).collect();
    println!("{} underground seas: {}", seas.len(), seas.join("; "));
    let halls: Vec<String> = plan.caves.halls.iter().map(|h| format!("x {:.0} ({:.0}×{:.0})", h.x, 2.0 * h.rx, 2.0 * h.ry)).collect();
    println!("{} great halls: {}", halls.len(), halls.join("; "));
    let isl: Vec<String> = plan.islands.iter().map(|i| format!("({},{} {}×{})", i.x0, i.y0, i.w, i.h)).collect();
    println!("sky islands (x,y w×h): {}", isl.join(" "));
    let st: Vec<String> = plan
        .structures
        .list
        .iter()
        .map(|s| {
            let (x0, y0, x1, y1) = s.bbox();
            format!("{} at x {} ({}×{} slots, {} rooms, cells {x0},{y0}–{x1},{y1})", s.kind.name(), s.site.0, s.grid.0, s.grid.1, s.rooms)
        })
        .collect();
    println!("{} structures:\n  {}", st.len(), st.join("\n  "));
    let si: Vec<String> = plan
        .sites
        .list
        .iter()
        .map(|s| {
            let (x0, y0, x1, y1) = s.bbox();
            format!("{} at {},{} ({}×{}, cells {x0},{y0}–{x1},{y1}, {} spawns)", s.kind.name(), s.anchor.0, s.anchor.1, s.w, s.h, s.spawns.len())
        })
        .collect();
    println!("{} sites:\n  {}", si.len(), si.join("\n  "));
    let zones: Vec<String> = plan.caves.areas.iter().map(|a| format!("{} at {:.0},{:.0} ({:.0} × {:.0})", a.zone.name(), a.x, a.y, a.rx * 2.0, a.ry * 2.0)).collect();
    println!("{} chambers, {} tunnels; underground biomes:\n  {}", plan.caves.chambers.len(), plan.caves.tunnels.len(), zones.join("\n  "));

    let t = Instant::now();
    let (x0, y0, w, h) = args.region.unwrap_or((0, 0, plan.width, plan.height));
    let scale = args.scale.unwrap_or(if args.region.is_some() { 1 } else { (plan.width / 2048).max(1) }).max(1);
    let (pw, ph) = ((w / scale).max(1) as usize, (h / scale).max(1) as usize);
    let sky = |y: i32| {
        let k = ((y - plan.sea_level) as f32 / (plan.height - plan.sea_level) as f32).clamp(0.0, 1.0);
        mix([150, 195, 235], [40, 70, 130], k)
    };
    let mut rgb = vec![0u8; pw * ph * 3];
    if args.region.is_some() {
        // Exactly what the game generates: whole chunks, with shades.
        let (c0, c1) = (CellPos::new(x0, y0).chunk(), CellPos::new(x0 + w - 1, y0 + h - 1).chunk());
        let positions: Vec<ChunkPos> = (c0.y..=c1.y).flat_map(|cy| (c0.x..=c1.x).map(move |cx| ChunkPos::new(cx, cy))).filter(|&p| generator.in_bounds(p)).collect();
        type Made = (ChunkPos, Chunk, Vec<(CellPos, platypus_worldgen::Spawn)>);
        let made: Vec<Made> = positions.par_iter().map(|&p| {
            let (c, s) = generator.generate_with_spawns(p);
            (p, c, s)
        }).collect();
        // Chests and guards aren't cells: marked on top (chests gold, guards red).
        let marks: Vec<(CellPos, [u8; 3])> = made
            .iter()
            .flat_map(|(_, _, s)| s.iter().map(|&(p, what)| (p, if what == platypus_worldgen::Spawn::Chest { [240, 190, 60] } else { [220, 40, 40] })))
            .collect();
        let chunks: HashMap<ChunkPos, Chunk> = made.into_iter().map(|(p, c, _)| (p, c)).collect();
        let (cw, ch) = platypus_worldgen::CHEST_SIZE;
        let mark = |x: i32, y: i32| marks.iter().find(|(p, c)| {
            let (w, h) = if *c == [240, 190, 60] { (cw, ch) } else { (6, 15) };
            x >= p.x - w / 2 && x < p.x + w / 2 && y >= p.y && y < p.y + h
        }).map(|m| m.1);
        rgb.par_chunks_mut(pw * 3).enumerate().for_each(|(row, line)| {
            let y = y0 + h - 1 - (row as i32 * scale);
            for col in 0..pw {
                let x = x0 + col as i32 * scale;
                let p = CellPos::new(x, y);
                let (lx, ly) = p.local();
                let c = chunks.get(&p.chunk()).map(|c| (c.get(lx, ly), c.background()[ly * CHUNK as usize + lx]));
                let px = match (mark(x, y), c) {
                    (Some(m), _) => m,
                    (None, Some((front, back))) => shade(&mats, front, back).unwrap_or_else(|| sky(y)),
                    (None, None) => [0, 0, 0],
                };
                line[col * 3..col * 3 + 3].copy_from_slice(&px);
            }
        });
        if args.clearance && scale == 1 {
            clearance(&mut rgb, pw, ph, |x, y| {
                let p = CellPos::new(x, y);
                let (lx, ly) = p.local();
                let solid = chunks.get(&p.chunk()).is_none_or(|c| matches!(mats.phys(c.get(lx, ly).material).kind, Kind::Static | Kind::Powder));
                let under = y < plan.surface_at(x) - 30;
                (solid, under)
            }, x0, y0, h);
        }
    } else {
        rgb.par_chunks_mut(pw * 3).enumerate().for_each(|(row, line)| {
            let y = y0 + h - 1 - (row as i32 * scale + scale / 2);
            for col in 0..pw {
                let x = x0 + col as i32 * scale + scale / 2;
                // A pixel holding the ground line shows the ground's top
                // (snow, grass, sand), which is thinner than a pixel.
                let top = plan.water_at(x).unwrap_or(plan.surface_at(x));
                let y = if (y - scale / 2..y + scale - scale / 2).contains(&(top - 1)) {
                    // Rugged ground wanders around the planned line: find it.
                    (top - 48..top + 48).rev().find(|&yy| generator.sample(x, yy).0 != MaterialId::AIR).unwrap_or(top - 1)
                } else {
                    y
                };
                let (front, back) = generator.sample(x, y);
                let px = shade(&mats, Cell::new(front, 136), Cell::new(back, 136)).unwrap_or_else(|| sky(y));
                line[col * 3..col * 3 + 3].copy_from_slice(&px);
            }
        });
    }

    // Bands: a strip down the left, a faint line at each floor, sea level dashed.
    for row in 0..ph {
        let y = y0 + h - 1 - row as i32 * scale;
        let c = band_color(plan.band_at(y));
        for col in 0..pw.min(6) {
            rgb[(row * pw + col) * 3..(row * pw + col) * 3 + 3].copy_from_slice(&c);
        }
    }
    // Biomes: a strip along the top.
    for col in 0..pw {
        let c = biome_color(plan.biome_at(x0 + col as i32 * scale));
        for row in 0..ph.min(6) {
            rgb[(row * pw + col) * 3..(row * pw + col) * 3 + 3].copy_from_slice(&c);
        }
    }
    for band in Band::ALL {
        let floor = plan.band_span(band).0;
        if let Some(row) = row_of(floor, y0, h, scale, ph) {
            for col in 6..pw {
                let i = (row * pw + col) * 3;
                let blended = mix([rgb[i], rgb[i + 1], rgb[i + 2]], band_color(band), 0.45);
                rgb[i..i + 3].copy_from_slice(&blended);
            }
        }
    }
    if let Some(row) = row_of(plan.sea_level, y0, h, scale, ph) {
        for col in (6..pw).filter(|c| (c / 6) % 2 == 0) {
            rgb[(row * pw + col) * 3..(row * pw + col) * 3 + 3].copy_from_slice(&[0, 230, 230]);
        }
    }

    write_png(&args.out, pw as u32, ph as u32, &rgb);
    println!("wrote {} ({pw}×{ph}, {scale} cells per pixel) in {:.2?}", args.out.display(), t.elapsed());
}

/// What fits through the open space under ground: each open cell is room
/// for a disc of a size if some disc that size, all in the open, covers it.
/// Tints the picture and prints the shares.
#[allow(clippy::too_many_arguments)]
fn clearance(rgb: &mut [u8], pw: usize, ph: usize, at: impl Fn(i32, i32) -> (bool, bool) + Sync, x0: i32, y0: i32, h: i32) {
    // (Row 0 at the top, as the picture.)
    let cells: Vec<(bool, bool)> = (0..ph).into_par_iter().flat_map_iter(|row| {
        let y = y0 + h - 1 - row as i32;
        let at = &at;
        (0..pw).map(move |col| at(x0 + col as i32, y))
    }).collect();
    // Distance to the nearest solid (chamfer 3-4, in cells), from each cell;
    // then distance to the nearest disc centre of a size.
    let chamfer = |seed: &dyn Fn(usize) -> bool| -> Vec<f32> {
        let big = f32::MAX / 4.0;
        let mut d: Vec<f32> = (0..pw * ph).map(|i| if seed(i) { 0.0 } else { big }).collect();
        let at = |x: isize, y: isize| -> Option<usize> { (x >= 0 && y >= 0 && (x as usize) < pw && (y as usize) < ph).then(|| y as usize * pw + x as usize) };
        for y in 0..ph as isize {
            for x in 0..pw as isize {
                let i = y as usize * pw + x as usize;
                for (dx, dy, w) in [(-1, 0, 1.0), (0, -1, 1.0), (-1, -1, 1.414), (1, -1, 1.414)] {
                    if let Some(j) = at(x + dx, y + dy) {
                        d[i] = d[i].min(d[j] + w);
                    }
                }
            }
        }
        for y in (0..ph as isize).rev() {
            for x in (0..pw as isize).rev() {
                let i = y as usize * pw + x as usize;
                for (dx, dy, w) in [(1, 0, 1.0), (0, 1, 1.0), (1, 1, 1.414), (-1, 1, 1.414)] {
                    if let Some(j) = at(x + dx, y + dy) {
                        d[i] = d[i].min(d[j] + w);
                    }
                }
            }
        }
        d
    };
    let wall = chamfer(&|i| cells[i].0);
    let room = |r: f32| -> Vec<bool> {
        let to_centre = chamfer(&|i| !cells[i].0 && wall[i] >= r);
        (0..pw * ph).map(|i| !cells[i].0 && to_centre[i] <= r).collect()
    };
    let (spider, player) = (room(11.0), room(5.5));
    let (mut n, mut ns, mut np, mut nc) = (0usize, 0usize, 0usize, 0usize);
    for i in 0..pw * ph {
        let (solid, under) = cells[i];
        if solid || !under {
            continue;
        }
        n += 1;
        let tint = if spider[i] {
            ns += 1;
            [60, 200, 90]
        } else if player[i] {
            np += 1;
            [235, 205, 50]
        } else {
            nc += 1;
            [225, 50, 40]
        };
        let px = &mut rgb[i * 3..i * 3 + 3];
        for k in 0..3 {
            px[k] = (px[k] as f32 * 0.35 + tint[k] as f32 * 0.65) as u8;
        }
    }
    // The spider's room in connected pieces (4-neighbour flood).
    let mut seen = vec![false; pw * ph];
    let mut pieces: Vec<usize> = Vec::new();
    for start in 0..pw * ph {
        if !spider[start] || seen[start] || !cells[start].1 {
            continue;
        }
        let (mut stack, mut size) = (vec![start], 0usize);
        seen[start] = true;
        while let Some(i) = stack.pop() {
            size += 1;
            let (x, y) = (i % pw, i / pw);
            let mut push = |j: usize| {
                if spider[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 { push(i - 1); }
            if x + 1 < pw { push(i + 1); }
            if y > 0 { push(i - pw); }
            if y + 1 < ph { push(i + pw); }
        }
        pieces.push(size);
    }
    pieces.sort_unstable_by(|a, b| b.cmp(a));
    let pct = |k: usize| 100.0 * k as f32 / n.max(1) as f32;
    println!("clearance: {n} open cells under ground: a big spider fits {:.1}%, only the player {:.1}%, nothing (cracks) {:.1}%", pct(ns), pct(np), pct(nc));
    let total: usize = pieces.iter().sum();
    println!("clearance: the spider's room in {} pieces; the biggest {:.1}% of it, the five biggest {:.1}%", pieces.len(), 100.0 * pieces.first().copied().unwrap_or(0) as f32 / total.max(1) as f32, 100.0 * pieces.iter().take(5).sum::<usize>() as f32 / total.max(1) as f32);
}

/// Colour of a cell with the background behind it (dimmed as the game
/// draws it); `None` for open sky.
fn shade(mats: &MaterialTable, front: Cell, back: Cell) -> Option<[u8; 3]> {
    if front.material != MaterialId::AIR {
        let [r, g, b, _] = mats.color(front);
        return Some([r, g, b]);
    }
    if back.material != MaterialId::AIR {
        let ph = mats.phys(back.material);
        let dim = if ph.kind == Kind::Plant || ph.flammability > 0 { 0.8 } else { 0.55 };
        let [r, g, b, _] = mats.color(back);
        return Some([(r as f32 * dim) as u8, (g as f32 * dim) as u8, (b as f32 * dim) as u8]);
    }
    None
}

fn biome_color(b: Biome) -> [u8; 3] {
    match b {
        Biome::Ocean => [30, 80, 200],
        Biome::Plains => [190, 220, 90],
        Biome::Forest => [30, 130, 40],
        Biome::Desert => [235, 200, 110],
        Biome::Tundra => [230, 240, 255],
        Biome::Jungle => [0, 90, 50],
        Biome::Swamp => [90, 110, 60],
        Biome::DeepForest => [10, 60, 30],
        Biome::Mountains => [150, 150, 165],
    }
}

fn band_color(b: Band) -> [u8; 3] {
    match b {
        Band::Sky => [135, 206, 250],
        Band::Peaks => [245, 245, 245],
        Band::Surface => [80, 200, 80],
        Band::Underground => [200, 150, 80],
        Band::Caverns => [160, 100, 210],
        Band::Deep => [70, 70, 180],
        Band::Underworld => [230, 60, 30],
    }
}

fn row_of(y: i32, y0: i32, h: i32, scale: i32, ph: usize) -> Option<usize> {
    let row = (y0 + h - 1 - y) / scale;
    (0..ph as i32).contains(&row).then_some(row as usize)
}

fn mix(a: [u8; 3], b: [u8; 3], k: f32) -> [u8; 3] {
    [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * k) as u8)
}

fn write_png(path: &std::path::Path, w: u32, h: u32, rgb: &[u8]) {
    let file = std::fs::File::create(path).unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut wr| wr.write_image_data(rgb)).unwrap_or_else(|e| panic!("png: {e}"));
}
