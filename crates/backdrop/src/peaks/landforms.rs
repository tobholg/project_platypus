//! Side-on silhouettes for the coast and desert. Work in absolute strip
//! coordinates so neighbours agree even when generated on different frames.
use super::{Profile, smoothstep};
use crate::terrain::{ROCK, SCRUB, SNOW, Shape, Texel, encode, normalize};
use crate::{fbm1, hash, noise1, noise2};

/// A shelf or spire, its broken shoulder and an apron of fallen rock.
/// The top can be narrow enough to leave just the sloping side.
fn bluff(u: f32, cap: f32, ledge: f32) -> f32 {
    let d = u.abs();
    let wall = 1.0 - d * 0.08 - (d - cap).max(0.0) * 5.7;
    let step = ledge - (d - cap - 0.23).max(0.0) * 3.6;
    wall.max(step).max(0.39 * (1.0 - d)).max(0.0)
}

// A broad table with a detached butte, or a pair of sea stacks. Vary
// the surviving shelf on each side so the skyline isn't symmetric.
fn outcrop(s: &Shape, x: f32, marine: bool) -> (f32, f32) {
    let q = x / s.scale;
    let cell = q.floor() as i64;
    let mut top = 0.0_f32;
    let mut face = 0.0;
    let chip = fbm1(x / 5.5, 4, s.seed ^ 42) - 0.5;
    for i in cell - 1..=cell + 1 {
        let r = |k| hash(i, k, s.seed);
        let dx = q - (i as f32 + 0.23 + 0.54 * r(1));
        let width = if marine { 0.068 + 0.109 * r(2) } else { 0.32 + 0.37 * r(2) };
        let height = s.amp * (s.low + (1.0 - s.low) * r(3));
        // Some stacks have eroded almost down to the waterline.
        let height = if marine && r(10) < 0.37 { height * 0.22 } else { height };
        let u = dx / width + chip * if marine { 0.26 } else { 0.07 };
        let cap = if marine { 0.024 + r(4) * 0.21 } else { 0.12 + r(4) * 0.36 };
        let side = if r(5) < 0.5 { -1.0 } else { 1.0 };
        let v = (u - side * (cap + 0.54 + 0.38 * r(6))) * 2.45;
        let a = bluff(u, cap, 0.32 + 0.29 * r(if u > 0.0 { 7 } else { 8 }));
        let b = bluff(v, cap * 0.6, 0.31) * (0.1 + 0.69 * r(9));
        let slope = if marine { 1.0 - 0.59 * (u * side).max(0.0) } else { 1.0 };
        let peak = height * (a * slope).max(b);
        if peak > top {
            top = peak;
            face = if a * slope > b { u } else { v };
        }
    }
    ((top + chip * s.rough * top.min(4.5)).max(0.0), face)
}

/// Dunes have a long windward slope and a steep slip face. Keep the
/// neighbouring ridge to taper each slip face into the saddle.
fn dune(s: &Shape, x: f32) -> (f32, f32) {
    let q = x / s.scale;
    let cell = q.floor() as i64;
    let mut top = 0.0;
    let mut second = 0.0_f32;
    let mut face = 0.0;
    for i in cell - 1..=cell + 1 {
        let u = q - (i as f32 + 0.3 + 0.4 * hash(i, 1, s.seed));
        let height = s.amp * (s.low + (1.0 - s.low) * hash(i, 2, s.seed));
        let run = if u < 0.0 { -u * 0.92 } else { u * (2.0 + hash(i, 3, s.seed)) };
        let ridge = height * (1.0 - run + run.min(1.0) * 0.22 * (u * 7.0).sin());
        if ridge > top {
            second = top;
            top = ridge;
            face = u;
        } else {
            second = second.max(ridge);
        }
    }
    // A little of the slip face curls back under the crest. End it
    // where the next dune intercepts the slope, even in a shallow dip.
    let slip = (top - second) * smoothstep(-0.055, 0.14, face);
    (top, slip)
}

fn surface(mat: u8, x: f32, y: f32, up: f32) -> Texel {
    Texel {
        n: normalize([x, y, -0.75]),
        mat,
        up,
        crest: false,
        stroke: false,
    }
}

pub(super) fn strip(profile: Profile, s: &Shape, x0: i64, w: usize, h: usize, foot: f32, detail: f32) -> Vec<u8> {
    let mut out = vec![0; w * h * 4];
    let seed = s.seed;
    for col in 0..w {
        let x = ((x0 + col as i64) as f32 + 0.5) / detail;
        let (top, face) = match profile {
            Profile::Terrain => unreachable!(),
            Profile::Sea => (0.0, 0.0),
            Profile::Headland => (s.amp * (fbm1(x / s.scale, 6, seed) - 0.46).max(0.0) * 1.8, 0.0),
            Profile::Stack | Profile::Mesa => outcrop(s, x, profile == Profile::Stack),
            Profile::Dune => dune(s, x),
        };
        let start = ((foot - top) * detail).floor() as usize;
        let end = match profile {
            Profile::Stack if top < 0.3 => continue,
            Profile::Stack => ((foot + top.min(13.0)) * detail).ceil() as usize,
            Profile::Headland => ((foot + 5.0) * detail).ceil() as usize,
            _ => h,
        };
        let tilt = 4.0 * noise1(x / 87.0, seed ^ 17);
        for j in start..end.min(h) {
            let z = foot - (j as f32 + 0.5) / detail;
            let depth = top - z;
            let up = (0.55 + 0.55 * z / s.amp).clamp(0.0, 1.0);
            let t = match profile {
                Profile::Terrain => unreachable!(),
                Profile::Headland => surface(ROCK, face, 0.3, up),
                Profile::Sea => {
                    // Thin, broken horizontal highlights. The last rows are
                    // uniform so they can stretch below the view underwater.
                    let y = -z;
                    let light = 1.0 - smoothstep(0.0, s.amp, y);
                    let wave = noise1(x / (3.5 + 0.12 * y), seed ^ (j as u64 * 137));
                    let swell = noise2(x / 38.0, y / 3.0, seed);
                    let sparkle = wave * 0.75 + swell * 0.25;
                    let foam = (sparkle > 0.83 && light > 0.2) || y < 1.0;
                    let mat = if foam {
                        SNOW
                    } else if light > 0.02 && sparkle + light * 0.6 > 0.82 {
                        ROCK
                    } else {
                        SCRUB
                    };
                    surface(mat, 0.0, 1.0, light * (0.5 + sparkle * 0.65))
                }
                Profile::Stack if z < 0.0 => {
                    let wave = noise1(x / 6.0, seed ^ j as u64);
                    if wave < -z / 14.0 + 0.21 {
                        continue;
                    }
                    if z > -1.8 {
                        surface(SNOW, 0.0, 1.0, 1.0)
                    } else {
                        surface(ROCK, 0.0, 0.35, 0.5)
                    }
                }
                Profile::Stack | Profile::Mesa => {
                    // Vertical fluting breaks across gently tilted beds.
                    let bed = z + tilt + 0.6 * noise1(x / 9.0, seed ^ 44);
                    let seam = noise1(bed / 3.4, seed ^ 77);
                    let flute = noise1((x + 0.09 * z + 0.65 * seam) / 4.0, seed ^ 83);
                    let slab = noise1((x + 0.18 * z) / 14.0, seed ^ 13);
                    let nx = (face * 2.7).clamp(-0.8, 0.8) + (slab - 0.5) * 1.35 + (flute - 0.5) * 0.65;
                    let cap = depth < 1.3 + seam * 1.3;
                    let ledge = seam > 0.77 && flute > 0.32;
                    let mat = if profile == Profile::Stack {
                        if depth < 3.2 && top > 7.0 { SCRUB } else { ROCK }
                    } else if cap || ledge {
                        SNOW
                    } else if seam < 0.34 || slab > 0.77 {
                        SCRUB
                    } else {
                        ROCK
                    };
                    let ny = if cap {
                        0.84
                    } else if ledge {
                        0.48
                    } else {
                        0.09 + flute * 0.22
                    };
                    surface(mat, nx, ny, up)
                }
                Profile::Dune => {
                    let ripple = noise1((z + tilt + 0.09 * x) / 2.5, seed);
                    if depth < 0.78 {
                        surface(SNOW, -0.2, 1.0, up)
                    } else if depth < face {
                        surface(SCRUB, 0.12, 0.4 + 0.14 * ripple, up)
                    } else {
                        surface(ROCK, -0.35, 0.48 + 0.24 * ripple, up)
                    }
                }
            };
            let idx = 4 * (j * w + col);
            out[idx..idx + 4].copy_from_slice(&encode(&t));
        }
    }
    out
}
