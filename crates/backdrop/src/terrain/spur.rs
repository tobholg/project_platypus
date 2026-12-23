//! Hills seen in profile below the snow line. A broken fir treeline,
//! exposed rock faces and mist in the hollows, all in strip coordinates.
use super::{ROCK, SCRUB, SNOW, Shape, Texel, encode, normalize, smoothstep};
use crate::{fbm1, hash, noise1, noise2};

pub fn spur(shape: &Shape, x0: i64, w: usize, h: usize, foot: f32, detail: f32, firs: f32) -> Vec<u8> {
    let mut out = vec![0; w * h * 4];
    let s = shape.seed;
    let ridge = |x: f32| {
        let t = fbm1(x / shape.scale, 5, s ^ 0xa8);
        let height = shape.low + (1.0 - shape.low) * smoothstep(0.13, 0.86, t);
        foot - shape.amp * height
    };
    let spacing = firs * 0.235;
    for i in 0..w {
        let x = ((x0 + i as i64) as f32 + 0.5) / detail;
        let crest = ridge(x);
        let slope = (ridge(x + 4.0) - ridge(x - 4.0)) / 8.0;
        let mut put = |y: usize, t: Texel| {
            let index = 4 * (y * w + i);
            out[index..index + 4].copy_from_slice(&encode(&t));
        };
        // Broken shelves in the rock run down the face. Fade the detail
        // out well before the last row, which the renderer stretches.
        let basin = 12.0 * noise1(x / 80.0, s ^ 0x91);
        for y in ((crest * detail) as usize).min(h)..h {
            let row = y as f32 / detail;
            let d = row - crest;
            let mask = 1.0 - smoothstep(45.0, 128.0, d);
            let mut t = Texel { n: [0.0, 0.0, -1.0], mat: SCRUB, crest: false, stroke: false, up: 0.0 };
            if mask > 0.0 {
                let cut = x + 0.42 * row;
                let slab = noise2(cut / 22.0, row / 17.0, s ^ 0xa6);
                let chip = noise2(cut / 4.5, row / 7.5, s ^ 0x73);
                let rock = 0.55 * slab + 0.45 * chip;
                let lit = smoothstep(0.58, 0.86, rock) * mask;
                let fog = 1.0 - smoothstep(0.0, 30.0, (d - 34.0 - basin).abs());
                t.n = normalize([mask * (slope * 0.6 + 0.4 * (slab - 0.5)), mask * (0.22 + 0.24 * lit + 0.18 * fog), -1.0]);
                t.mat = if rock * mask > 0.73 { ROCK } else { SCRUB };
                t.up = mask * (0.11 + 0.28 * rock + 0.46 * fog);
            }
            put(y, t);
        }
        let cell = (x / spacing).floor() as i64;
        for k in cell - 1..=cell + 1 {
            let r = |n| hash(k, n, s ^ 0x14a);
            let px = (k as f32 + 0.15 + r(0) * 0.7) * spacing;
            let grove = noise1(px / (firs * 3.1), s ^ 0x87);
            if r(1) > shape.trees * (0.4 + grove) {
                continue;
            }
            let height = firs * (0.4 + 0.63 * r(2)) * (0.56 + 0.6 * grove);
            let base = ridge(px) + 1.5;
            let dx = (x - px).abs();
            if dx > height * 0.31 {
                continue;
            }
            for y in ((base - height) * detail) as usize..((base * detail) as usize).min(h) {
                let t = ((base - y as f32 / detail) / height).clamp(0.0, 1.0);
                if t < 0.08 && dx > 0.47 {
                    continue;
                }
                let branch = ((1.0 - t) * 5.5 + r(3)).fract();
                let width = height * (1.0 - t) * (0.19 + 0.13 * branch);
                if dx <= width.max(0.39) {
                    let snow = t > 0.3 && branch > 0.68 && r(4) < shape.snow;
                    put(y, Texel {
                        n: normalize([(x - px) / height, if snow { 0.63 } else { 0.11 + 0.24 * t }, -1.0]),
                        mat: if snow { SNOW } else { SCRUB },
                        crest: false,
                        stroke: false,
                        up: 0.06 + 0.36 * t + 0.12 * r(5),
                    });
                }
            }
        }
    }
    out
}
