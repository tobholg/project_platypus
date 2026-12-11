//! The lie of the land: the ground's height over the sea, column by column,
//! before its mountains and lakes (`plan`).
//!
//! It's built of landforms, not of noise: each biome's region is cut into
//! stretches hundreds to thousands of cells long, each one thing (a flat, a
//! roll of downs, a lone hill, a plateau between scarps, a broad valley, a
//! flight of benches, dunes) standing at its own level; where two stretches
//! of different levels meet there's a long ramp or a short steep bank with
//! its apron. Noise is only the last few cells of the ground's texture. So
//! a plain is flat for a long way and a hill on it is a hill, and nothing
//! rolls up and down every few steps.

use noise::{NoiseFn, Perlin};
use platypus_sim::rng::{Rng, hash};

use crate::biome::Biome;

fn unit(rng: &mut Rng) -> f64 {
    rng.next_u32() as f64 / u32::MAX as f64
}

fn range(rng: &mut Rng, (lo, hi): (f64, f64)) -> f64 {
    lo + unit(rng) * (hi - lo)
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A bank's profile, from its foot (0) to its brow (1): a long apron of
/// what's come down it, steepening to the face, a rounded brow.
fn bank(t: f64) -> f64 {
    smooth(t.clamp(0.0, 1.0).powf(1.6))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Flat,
    Downs,
    Hill,
    Plateau,
    Valley,
    Benches,
    Dunes,
    /// A bluff: a steep face one side, a long back slope the other.
    Bluff,
}

/// How a biome's land lies (cells, the reference world's).
struct Look {
    /// How long one stretch of it runs.
    len: (f64, f64),
    /// How far a stretch's level may stand off its region's.
    step: f64,
    /// What a stretch may be, and how likely.
    forms: &'static [(Form, f64)],
    /// Its downs' swell, a hill's height, a plateau's, a valley's depth.
    downs: (f64, f64),
    hill: (f64, f64),
    plateau: (f64, f64),
    valley: (f64, f64),
    /// The ground's texture (a few cells of it).
    rough: f64,
    /// Chance its region is a highland, well over the land about.
    highland: f64,
    /// Chance a change of level is a bank, not a ramp.
    banks: f64,
}

fn look(b: Biome) -> Look {
    use Form::*;
    match b {
        Biome::Plains => Look {
            len: (2_600.0, 6_500.0),
            step: 22.0,
            forms: &[(Flat, 5.5), (Downs, 1.5), (Hill, 1.5), (Valley, 0.8), (Benches, 0.4), (Bluff, 1.0)],
            downs: (18.0, 40.0),
            hill: (60.0, 150.0),
            plateau: (90.0, 160.0),
            valley: (40.0, 80.0),
            rough: 0.5,
            highland: 0.15,
            banks: 0.3,
        },
        Biome::Forest => Look {
            len: (1_900.0, 4_800.0),
            step: 45.0,
            forms: &[(Flat, 2.0), (Downs, 3.0), (Hill, 2.0), (Valley, 1.5), (Plateau, 1.0), (Benches, 1.0), (Bluff, 2.0)],
            downs: (45.0, 95.0),
            hill: (90.0, 220.0),
            plateau: (110.0, 210.0),
            valley: (70.0, 150.0),
            rough: 1.0,
            highland: 0.2,
            banks: 0.4,
        },
        Biome::DeepForest => Look {
            len: (2_000.0, 5_000.0),
            step: 60.0,
            forms: &[(Flat, 1.0), (Downs, 3.0), (Hill, 2.0), (Valley, 2.0), (Plateau, 1.5), (Benches, 1.0), (Bluff, 2.0)],
            downs: (60.0, 125.0),
            hill: (120.0, 260.0),
            plateau: (130.0, 240.0),
            valley: (90.0, 190.0),
            rough: 1.2,
            highland: 0.0,
            banks: 0.45,
        },
        Biome::Desert => Look {
            len: (2_000.0, 5_200.0),
            step: 40.0,
            forms: &[(Flat, 2.0), (Dunes, 3.0), (Plateau, 3.0), (Valley, 1.0), (Benches, 1.0), (Bluff, 2.0)],
            downs: (20.0, 45.0),
            hill: (70.0, 160.0),
            plateau: (140.0, 280.0),
            valley: (60.0, 130.0),
            rough: 0.5,
            highland: 0.2,
            banks: 0.7,
        },
        Biome::Tundra => Look {
            len: (2_200.0, 5_500.0),
            step: 35.0,
            forms: &[(Flat, 3.5), (Downs, 2.0), (Hill, 1.2), (Plateau, 1.0), (Valley, 0.8), (Bluff, 1.5)],
            downs: (30.0, 70.0),
            hill: (80.0, 190.0),
            plateau: (100.0, 200.0),
            valley: (50.0, 110.0),
            rough: 0.9,
            highland: 0.2,
            banks: 0.4,
        },
        Biome::Jungle => Look {
            len: (1_800.0, 4_400.0),
            step: 65.0,
            forms: &[(Flat, 1.0), (Downs, 3.0), (Hill, 1.5), (Valley, 2.0), (Plateau, 1.5), (Benches, 2.0), (Bluff, 2.0)],
            downs: (70.0, 140.0),
            hill: (120.0, 250.0),
            plateau: (130.0, 250.0),
            valley: (90.0, 180.0),
            rough: 1.3,
            highland: 0.15,
            banks: 0.5,
        },
        Biome::Swamp => Look {
            len: (2_500.0, 6_000.0),
            step: 0.0,
            forms: &[(Flat, 1.0)],
            downs: (0.0, 0.0),
            hill: (0.0, 0.0),
            plateau: (0.0, 0.0),
            valley: (0.0, 0.0),
            rough: 0.6,
            highland: 0.0,
            banks: 0.0,
        },
        // (Its peaks are the plan's: under them, foothills.)
        Biome::Mountains => Look {
            len: (1_800.0, 4_000.0),
            step: 50.0,
            forms: &[(Downs, 3.0), (Benches, 1.0), (Valley, 1.0)],
            downs: (60.0, 120.0),
            hill: (0.0, 0.0),
            plateau: (0.0, 0.0),
            valley: (80.0, 160.0),
            rough: 1.6,
            highland: 0.0,
            banks: 0.5,
        },
        Biome::Ocean => Look { len: (1e9, 1e9), step: 0.0, forms: &[(Flat, 1.0)], downs: (0.0, 0.0), hill: (0.0, 0.0), plateau: (0.0, 0.0), valley: (0.0, 0.0), rough: 0.0, highland: 0.0, banks: 0.0 },
    }
}

/// A bluff's face stands this high; on a flat or among downs, a lesser one
/// (this likely), this high.
const BLUFF: (f64, f64) = (75.0, 150.0);
const LESSER_BLUFF: (f64, f64) = (58.0, 95.0);
const LESSER_BLUFF_CHANCE: f64 = 0.7;

/// A bluff on the ground between `x0` and `x1`: its brow somewhere in the
/// middle of it, `high` over the ground, its face falling steeply one side
/// (an apron at its foot), its back sloping long and easy down the other.
fn bluff(h: &mut [f64], rng: &mut Rng, (x0, x1): (i32, i32), high: f64) {
    let len = (x1 - x0) as f64;
    let brow = x0 as f64 + len * range(rng, (0.3, 0.7));
    let faces_left = rng.coin();
    let face = (high * range(rng, (0.45, 0.8))).min(len * 0.2);
    let back = (high * range(rng, (7.0, 14.0))).min(len * 0.28);
    let (left, right) = if faces_left { (face, back) } else { (back, face) };
    for x in (brow - left) as i32..=(brow + right) as i32 {
        if x < x0 || x >= x1 {
            continue;
        }
        let d = x as f64 - brow;
        let (t, steep) = if d < 0.0 { (1.0 + d / left, faces_left) } else { (1.0 - d / right, !faces_left) };
        h[x as usize] += high * if steep { bank(t) } else { smooth(t) };
    }
}

/// The shore's height over the sea, where the land meets the ocean.
const SHORE: f64 = 3.0;
/// The lowest the dry land lies over the sea (a swamp may lie lower).
const LOW: f64 = 6.0;
/// A highland stands this far over its biome's level.
const HIGHLAND: (f64, f64) = (170.0, 320.0);

struct Stretch {
    x0: i32,
    x1: i32,
    level: f64,
    form: Form,
    biome: Biome,
}

/// The ground's height over the sea at each column, for the biome regions
/// `regions` (x0, x1, biome: left to right, the whole world). `start`: the
/// start valley's span (its regions stand at their biome's own level: no
/// highland). `sw`, `sh`: the world's sizes across and up against the
/// reference's (`plan::Scale`).
pub fn shape(seed: u64, regions: &[(i32, i32, Biome)], start: (i32, i32), sw: f64, sh: f64) -> Vec<f64> {
    let width = regions.last().map_or(0, |r| r.1);
    let mut rng = Rng::seeded(&[seed, 0x1A4D]);
    // (Things keep more of their size in a small world than its width does.)
    let (across, up) = (sw.max(0.35), sh.max(0.5));

    // The stretches, each at its level.
    let mut stretches: Vec<Stretch> = Vec::new();
    for &(x0, x1, biome) in regions {
        let l = look(biome);
        if biome == Biome::Ocean {
            stretches.push(Stretch { x0, x1, level: SHORE, form: Form::Flat, biome });
            continue;
        }
        let in_start = x0 < start.1 && x1 > start.0;
        let high = if !in_start && unit(&mut rng) < l.highland { range(&mut rng, HIGHLAND) * up } else { 0.0 };
        let level = biome.lift() * if in_start { 1.0 } else { range(&mut rng, (0.7, 1.4)) } * up.min(1.0) + high;
        let mut x = x0;
        while x < x1 {
            let mut end = x + (range(&mut rng, l.len) * across) as i32;
            if x1 - end < (l.len.0 * across * 0.6) as i32 {
                end = x1;
            }
            let total: f64 = l.forms.iter().map(|f| f.1).sum();
            let mut pick = unit(&mut rng) * total;
            let mut form = l.forms[0].0;
            for &(f, w) in l.forms {
                if pick < w {
                    form = f;
                    break;
                }
                pick -= w;
            }
            let own = level + range(&mut rng, (-1.0, 1.0)) * l.step * up;
            stretches.push(Stretch { x0: x, x1: end, level: if biome == Biome::Swamp { own } else { own.max(LOW + 6.0) }, form, biome });
            x = end;
        }
    }

    // Their levels, and where two meet, a ramp or a bank.
    let mut h = vec![0.0f64; width as usize];
    for s in &stretches {
        h[s.x0 as usize..s.x1 as usize].fill(s.level);
    }
    for pair in stretches.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let d = (b.level - a.level).abs();
        if d < 0.5 {
            continue;
        }
        let room = ((a.x1 - a.x0).min(b.x1 - b.x0) as f64 * 0.45).max(8.0);
        let ocean = a.biome == Biome::Ocean || b.biome == Biome::Ocean;
        let banks = look(a.biome).banks.max(look(b.biome).banks);
        let steep = !ocean && d > 24.0 * up && unit(&mut rng) < banks;
        let half = if steep { d * range(&mut rng, (0.45, 0.95)) } else { (d * range(&mut rng, (7.0, 16.0))).max(160.0 * across) };
        // (The shore: all of the slope on the land's side, down to the beach.)
        let (from, to) = if a.biome == Biome::Ocean {
            let reach = (half * 2.0).min((b.x1 - b.x0) as f64 * 0.6);
            (a.x1 as f64, a.x1 as f64 + reach)
        } else if b.biome == Biome::Ocean {
            let reach = (half * 2.0).min((a.x1 - a.x0) as f64 * 0.6);
            (a.x1 as f64 - reach, a.x1 as f64)
        } else {
            let half = half.min(room);
            (a.x1 as f64 - half, a.x1 as f64 + half)
        };
        let up_right = b.level > a.level;
        for x in from.floor() as i32..=to.ceil() as i32 {
            if x < 0 || x >= width {
                continue;
            }
            let t = ((x as f64 - from) / (to - from)).clamp(0.0, 1.0);
            // (From its foot to its brow, whichever side that's on.)
            let rise = if steep { if up_right { bank(t) } else { 1.0 - bank(1.0 - t) } } else { smooth(t) };
            h[x as usize] = a.level + (b.level - a.level) * rise;
        }
    }

    // What each stretch is.
    for (k, s) in stretches.iter().enumerate() {
        let l = look(s.biome);
        let len = (s.x1 - s.x0) as f64;
        let noise = Perlin::new((hash(&[seed, 0x1A4E, k as u64]) & 0xFFFF_FFFF) as u32);
        let at = |x: i32| (x - s.x0) as f64 / len;
        // (Nothing at its ends: its neighbours' ground meets it there.)
        let ends = |u: f64| smooth(u.min(1.0 - u) / 0.18);
        // (No lower than the dry land lies.)
        let floor = (s.level - LOW).max(0.0);
        match s.form {
            Form::Flat => {
                let swamp = s.biome == Biome::Swamp;
                for x in s.x0..s.x1 {
                    let xf = x as f64;
                    // A swamp: hummocks and hollows about the water's level.
                    let v = if swamp {
                        noise.get([xf / (260.0 * across), 0.3]) * 14.0 + noise.get([xf / (90.0 * across), 7.1]) * 5.0
                    } else {
                        noise.get([xf / (3_200.0 * across), 0.3]) * 5.0 * up
                    };
                    h[x as usize] += v * ends(at(x));
                }
            }
            Form::Downs => {
                let swell = range(&mut rng, l.downs) * up;
                let long = range(&mut rng, (1_700.0, 3_000.0)) * across;
                for x in s.x0..s.x1 {
                    let xf = x as f64;
                    // (Broad backs and narrower hollows: not a wave.)
                    let v = noise.get([xf / long, 0.3]) + 0.22 * noise.get([xf / (long / 3.3), 5.9]);
                    let v = if v > 0.0 { v.powf(0.8) } else { -(-v).powf(1.25) };
                    h[x as usize] += (swell * v * ends(at(x))).max(-floor);
                }
            }
            Form::Hill => {
                for _ in 0..if len > 3_000.0 * across && rng.coin() { 2 } else { 1 } {
                    let cx = s.x0 as f64 + len * range(&mut rng, (0.3, 0.7));
                    let high = range(&mut rng, l.hill) * up;
                    let most = len * 0.28;
                    let (left, right) = (range(&mut rng, (3.2, 7.5)) * high, range(&mut rng, (3.2, 7.5)) * high);
                    let (left, right) = (left.min(most), right.min(most));
                    // (Some round-topped, some with a shoulder.)
                    let top = range(&mut rng, (0.0, 0.25));
                    for x in (cx - left) as i32..=(cx + right) as i32 {
                        if x < s.x0 || x >= s.x1 {
                            continue;
                        }
                        let d = x as f64 - cx;
                        let t = (d.abs() / if d < 0.0 { left } else { right } - top).max(0.0) / (1.0 - top);
                        let p = (1.0 - t * t).max(0.0);
                        h[x as usize] += high * p * p;
                    }
                }
            }
            Form::Plateau => {
                let high = range(&mut rng, l.plateau) * up;
                let (u0, u1) = (range(&mut rng, (0.12, 0.3)), range(&mut rng, (0.7, 0.88)));
                // Each side a scarp, or (one of them, at most) a long ramp.
                let scarp = |rng: &mut Rng| high * range(rng, (0.5, 0.95));
                let ramp = rng.coin();
                let left_ramp = ramp && rng.coin();
                let (wl, wr) = (
                    if ramp && left_ramp { u0 * len * 0.9 } else { scarp(&mut rng).min(u0 * len * 0.9) },
                    if ramp && !left_ramp { (1.0 - u1) * len * 0.9 } else { scarp(&mut rng).min((1.0 - u1) * len * 0.9) },
                );
                let tilt = range(&mut rng, (-0.12, 0.12)) * high;
                let (a, b) = (s.x0 as f64 + u0 * len, s.x0 as f64 + u1 * len);
                for x in (a - wl) as i32..=(b + wr) as i32 {
                    if x < s.x0 || x >= s.x1 {
                        continue;
                    }
                    let xf = x as f64;
                    let side = if xf < a {
                        let t = 1.0 - (a - xf) / wl;
                        if ramp && left_ramp { smooth(t) } else { bank(t) }
                    } else if xf > b {
                        let t = 1.0 - (xf - b) / wr;
                        if ramp && !left_ramp { smooth(t) } else { bank(t) }
                    } else {
                        1.0
                    };
                    let over = ((xf - a) / (b - a)).clamp(0.0, 1.0) - 0.5;
                    h[x as usize] += (high + tilt * over + noise.get([xf / (600.0 * across), 2.2]) * 5.0 * up) * side;
                }
            }
            Form::Valley => {
                let deep = (range(&mut rng, l.valley) * up).min(floor);
                let mid = range(&mut rng, (0.38, 0.62));
                let bed = (range(&mut rng, (180.0, 650.0)) * across).min(len * 0.2);
                let (a, b) = (s.x0 as f64 + mid * len - bed / 2.0, s.x0 as f64 + mid * len + bed / 2.0);
                let (mut wl, mut wr) = ((a - s.x0 as f64) * range(&mut rng, (0.6, 0.95)), (s.x1 as f64 - b) * range(&mut rng, (0.6, 0.95)));
                // (Half of them with one side a wall: the river's cut bank.)
                let wall = if deep > 50.0 * up && rng.coin() { if rng.coin() { -1 } else { 1 } } else { 0 };
                let steep = deep * range(&mut rng, (0.55, 0.9));
                if wall < 0 {
                    wl = wl.min(steep);
                } else if wall > 0 {
                    wr = wr.min(steep);
                }
                for x in (a - wl) as i32..=(b + wr) as i32 {
                    if x < s.x0 || x >= s.x1 {
                        continue;
                    }
                    let xf = x as f64;
                    // (Its sides steepest low down, easing out to the land
                    // above: a valley water cut.)
                    let t = if xf < a { (a - xf) / wl } else if xf > b { (xf - b) / wr } else { 0.0 };
                    let walled = xf < a && wall < 0 || xf > b && wall > 0;
                    h[x as usize] -= deep * (1.0 - if walled { bank(t) } else { smooth(t.powf(0.75)) });
                }
            }
            Form::Benches => {
                // A flight of benches up to a top and down again: treads
                // with a little fall to them, short banks between.
                let steps = 2 + (rng.next_u32() % 3) as usize;
                let top = range(&mut rng, (0.35, 0.65));
                let mut edges: Vec<(f64, f64, bool)> = Vec::new(); // where, how high, rising
                // (Down by as much as it went up: the same steps.)
                let rises: Vec<f64> = (0..steps).map(|_| range(&mut rng, (24.0, 58.0)) * up).collect();
                for (side, share) in [(false, top), (true, 1.0 - top)] {
                    for (i, &rise) in rises.iter().enumerate() {
                        let u = (i as f64 + range(&mut rng, (0.25, 0.75))) / steps as f64 * (share - 0.12) + 0.06;
                        edges.push((if side { 1.0 - u } else { u }, rise, !side));
                    }
                }
                for &(u, rise, rising) in &edges {
                    let c = s.x0 as f64 + u * len;
                    let w = (rise * range(&mut rng, (0.5, 1.1))).min(len * 0.03);
                    for x in s.x0..s.x1 {
                        let t = ((x as f64 - (c - w)) / (2.0 * w)).clamp(0.0, 1.0);
                        if t <= 0.0 {
                            continue;
                        }
                        h[x as usize] += rise * if rising { bank(t) } else { bank(1.0 - t) - 1.0 };
                    }
                }
            }
            Form::Bluff => {
                let high = range(&mut rng, BLUFF) * up;
                bluff(&mut h, &mut rng, (s.x0, s.x1), high);
            }
            Form::Dunes => {
                let mut x = s.x0 as f64 + 60.0;
                while x < s.x1 as f64 - 60.0 {
                    let wide = range(&mut rng, (190.0, 460.0)) * across;
                    let high = range(&mut rng, (10.0, 30.0)) * up * ends((x + wide / 2.0 - s.x0 as f64) / len);
                    // (The long windward back, the short slip face.)
                    let crest = range(&mut rng, (0.62, 0.78));
                    for i in 0..wide as i32 {
                        let xi = x as i32 + i;
                        if xi >= s.x1 {
                            break;
                        }
                        let u = i as f64 / wide;
                        let p = if u < crest { smooth(u / crest) } else { 1.0 - smooth((u - crest) / (1.0 - crest)) };
                        h[xi as usize] += high * p;
                    }
                    x += wide * range(&mut rng, (0.85, 1.3));
                }
            }
        }
    }

    // Here and there on the flats and the downs, a lesser bluff: a face of
    // rock to break the open ground (and to hold a cave).
    for s in &stretches {
        if matches!(s.form, Form::Flat | Form::Downs) && !matches!(s.biome, Biome::Ocean | Biome::Swamp | Biome::Mountains) && !(s.x0 < start.1 && s.x1 > start.0) && unit(&mut rng) < LESSER_BLUFF_CHANCE {
            let high = range(&mut rng, LESSER_BLUFF) * up;
            bluff(&mut h, &mut rng, (s.x0, s.x1), high);
        }
    }

    // The ground's texture: a few cells of it, no more.
    let fine = Perlin::new((hash(&[seed, 0x1A4F]) & 0xFFFF_FFFF) as u32);
    for s in &stretches {
        let rough = look(s.biome).rough;
        if rough == 0.0 {
            continue;
        }
        for x in s.x0..s.x1 {
            let xf = x as f64;
            h[x as usize] += (fine.get([xf / 190.0, 0.7]) * 2.4 + fine.get([xf / 53.0, 4.4]) * 0.9) * rough;
            if s.biome != Biome::Swamp {
                h[x as usize] = h[x as usize].max(LOW);
            }
        }
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> (Vec<(i32, i32, Biome)>, Vec<f64>) {
        let regions = vec![
            (0, 4_000, Biome::Ocean),
            (4_000, 24_000, Biome::Plains),
            (24_000, 44_000, Biome::Forest),
            (44_000, 60_000, Biome::Desert),
            (60_000, 80_000, Biome::Jungle),
            (80_000, 84_000, Biome::Ocean),
        ];
        let h = shape(7, &regions, (30_000, 31_000), 1.0, 1.0);
        (regions, h)
    }

    /// A plain is flat for a long way: most of it rises or falls next to
    /// nothing over a screen's width, and it doesn't turn up and down every
    /// few steps (as noise for ground did).
    #[test]
    fn a_plain_is_flat_for_a_long_way_and_the_land_doesnt_ripple() {
        let (regions, h) = world();
        let (x0, x1, _) = regions[1];
        let spans: Vec<f64> = (x0 + 2_000..x1 - 600).step_by(100).map(|x| {
            let w = &h[x as usize..x as usize + 500];
            w.iter().cloned().fold(f64::MIN, f64::max) - w.iter().cloned().fold(f64::MAX, f64::min)
        }).collect();
        let flat = spans.iter().filter(|&&s| s < 14.0).count();
        assert!(flat * 2 > spans.len(), "{flat} of {} screens of the plain are flat", spans.len());
        // Turns of more than a few cells (a rise that becomes a fall), over
        // all the land: one every several hundred cells at most.
        let (lx0, lx1) = (regions[1].0, regions[4].1);
        let (mut turns, mut dir, mut last) = (0, 0i32, h[lx0 as usize]);
        for x in lx0..lx1 {
            let v = h[x as usize];
            if (v - last).abs() > 9.0 {
                let d = if v > last { 1 } else { -1 };
                if d != dir && dir != 0 {
                    turns += 1;
                }
                dir = d;
                last = v;
            }
        }
        let each = (lx1 - lx0) / turns.max(1);
        println!("{flat} of {} screens of the plain flat; the land turns every {each} cells", spans.len());
        assert!(each > 450, "the land turns up or down every {each} cells");
    }

    /// The land has big things on it: somewhere it stands well over its
    /// lowest, and nowhere is it under the sea (but the ocean's shore).
    #[test]
    fn the_land_has_relief_and_stays_out_of_the_sea() {
        let (regions, h) = world();
        let land = &h[regions[1].0 as usize..regions[4].1 as usize];
        let (lo, hi) = land.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        assert!(lo >= LOW - 0.01, "the lowest land is {lo:.1} over the sea");
        assert!(hi - lo > 200.0, "its relief is {:.0}", hi - lo);
        assert!(h[100] < 6.0 && h[83_900] < 6.0, "the shore's at the sea: {:.1}, {:.1}", h[100], h[83_900]);
    }
}
