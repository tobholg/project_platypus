//! Wind-shaped banks. Bake the relief in strip coordinates, so the light
//! can move across the folds without rebuilding a tile or swimming noise.
use super::{Look, smoothstep};
use crate::{fbm1, hash, noise2};

struct Billow {
    x: f32,
    y: f32,
    rx: f32,
    ry: f32,
    front: f32,
}

fn banks(look: &Look, s: u64, left: f32, right: f32, height: f32) -> Vec<Billow> {
    let mut out = Vec::new();
    if look.clouds.many <= 0.0 || look.clouds.big <= 0.0 {
        return out;
    }
    let step = 188.0 / look.clouds.many;
    let scale = look.clouds.big.min(height / 126.0);
    let pad = 230.0 * scale + 12.0;
    for k in ((left - pad) / step).floor() as i64..=((right + pad) / step).floor() as i64 {
        let rand = |i| hash(k, i, s);
        let x = (k as f32 + 0.2 + 0.6 * rand(1)) * step;
        let size = scale * (0.66 + 0.56 * rand(2));
        let base = height - (0.12 + 0.28 * rand(3)) * height;
        let width = size * (116.0 + 76.0 * rand(4));
        let rise = (size * (17.0 + 50.0 * rand(5))).min(base * 0.76);
        let peak = 0.24 + 0.47 * rand(6);
        // A long shelf, with a cluster rising off centre. Small rolls
        // sit in front, breaking the shadow below the sunlit crown.
        for (row, count) in [(0_i64, 10_i64), (1, 6), (2, 13)] {
            for j in 0..count {
                let r = |i: i64| rand(100 + row * 100 + j * 8 + i);
                let u = (j as f32 + 0.1 + 0.8 * r(0)) / count as f32;
                let t = if row == 1 { peak + (u - 0.5) * 0.55 } else { u };
                let taper = (1.0 - (t - peak).abs() * 1.65).max(0.0);
                let r0 = size * (0.65 + 0.65 * r(1));
                let (rx, ry, lift, front) = match row {
                    0 => (r0 * 30.0, r0 * (3.5 + 7.0 * taper), size * (2.0 + 5.0 * r(2)), 0.0),
                    1 => {
                        let summit = rise * taper * (0.7 + 0.36 * r(2));
                        (r0 * (13.0 + 11.0 * r(3)), summit * 0.58, summit * 0.53, 0.0)
                    }
                    _ => (r0 * (7.0 + 10.0 * r(4)), r0 * (3.5 + 8.0 * taper), rise * taper * r(2) * 0.63, (5.0 + 10.0 * r(3)) * size),
                };
                out.push(Billow { x: x + (t - 0.5) * width, y: base - lift, rx, ry, front });
            }
        }
        // Strips pulling away from the underside.
        for j in 0_i64..4 {
            let r = |i: i64| rand(400 + j * 8 + i);
            out.push(Billow {
                x: x + (r(0) - 0.36) * width,
                y: base + (2.0 + 10.0 * r(1)) * size,
                rx: (10.0 + 37.0 * r(2)) * size,
                ry: (0.9 + 2.1 * r(3)) * size,
                front: 0.0,
            });
        }
    }
    out
}

// Loose shreds and cirrus can reach the vertical limits of the strip.
// Feather there only. The horizontal edges always meet another tile.
fn feather(y: usize, h: usize, detail: f32) -> f32 {
    smoothstep(0.0, 7.0 * detail, y.min(h - 1 - y) as f32)
}

fn encode(nx: f32, ny: f32, depth: f32, edge: bool, alpha: f32) -> [u8; 4] {
    let unit = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let d = (depth.clamp(0.0, 1.0) * 63.0).round() as u8;
    [unit(nx * 0.5 + 0.5), unit(ny * 0.5 + 0.5), d | (edge as u8) << 6, unit(alpha)]
}

/// R and G encode the facing. B stores the depth under the crown and a
/// bit for the silver lining. Alpha is also used by the sky occlusion pass.
pub fn cloud_data(look: &Look, x0: i64, w: usize, h: usize, detail: f32, seed: u64) -> Vec<u8> {
    let s = seed ^ 0xc10d5;
    let billows = banks(look, s, x0 as f32 / detail, (x0 + w as i64) as f32 / detail, h as f32 / detail);
    let mut out = vec![0; w * h * 4];
    if billows.is_empty() {
        return out;
    }
    let mut column = Vec::new();
    for i in 0..w {
        let x = ((x0 + i as i64) as f32 + 0.5) / detail;
        column.clear();
        let (mut top, mut bottom) = (h as f32, 0.0_f32);
        for b in &billows {
            if (x - b.x).abs() <= b.rx + 7.0 {
                column.push(b);
                top = top.min((b.y - b.ry - 6.0) * detail);
                bottom = bottom.max((b.y + b.ry + 6.0) * detail);
            }
        }
        for j in top as usize..(bottom.ceil() as usize).min(h) {
            let y = (j as f32 + 0.5) / detail;
            // Shear the lobes in a common wind, with finer eddies on the
            // contours. Stretch small details horizontally at the base.
            let roll = noise2(x / 19.0, y / 11.0, s ^ 3) - 0.5;
            let curl = noise2(x / 6.0, y / 4.2, s ^ 7) - 0.5;
            let grain = noise2(x / 2.5, y / 1.8, s ^ 9) - 0.5;
            let u = x + 8.0 * roll + 3.0 * curl;
            let v = y + 5.0 * roll + 2.6 * curl + 1.25 * grain;
            let mut margin = -10.0_f32;
            let mut face = (0.0, 0.0, 0.0);
            let mut crown = f32::MAX;
            for b in &column {
                let dx = (u - b.x) / b.rx;
                let dy = (v - b.y) / b.ry;
                let inside = 1.0 - dx * dx - dy * dy;
                margin = margin.max(inside * b.ry * 0.5);
                if inside <= 0.0 {
                    continue;
                }
                let z = inside.sqrt() * b.ry + b.front;
                crown = crown.min(b.y - b.ry * (1.0 - dx * dx).sqrt());
                if z > face.2 {
                    face = (dx, -dy, z);
                }
            }
            if margin <= 0.0 {
                continue;
            }
            let (dx, dy, z) = face;
            let depth = smoothstep(0.0, 33.0 * look.clouds.big, v - crown);
            let edge = margin < 1.7 + 1.2 * curl && dy > 0.0;
            let a = smoothstep(0.0, 1.1, margin) * (0.48 + 0.52 * smoothstep(0.0, 8.0, z));
            let ny = 0.22 + 0.59 * dy + 0.27 * curl + 0.16 * grain;
            let nx = 0.52 * dx + 0.34 * roll + 0.26 * curl;
            let at = (j * w + i) * 4;
            out[at..at + 4].copy_from_slice(&encode(nx, ny, depth + 0.10 * curl, edge, a * feather(j, h, detail)));
        }
    }
    out
}

/// Thin ice clouds farther away, broken into wind-combed threads.
pub fn wisps(look: &Look, x0: i64, w: usize, h: usize, detail: f32, seed: u64) -> Vec<u8> {
    let mut out = vec![0; w * h * 4];
    if look.clouds.many <= 0.0 {
        return out;
    }
    for i in 0..w {
        let x = ((x0 + i as i64) as f32 + 0.5) / detail;
        for k in 0..4 {
            let s = seed ^ (0xa125 + k * 73);
            let span = smoothstep(0.38, 0.72, fbm1(x / 130.0, 3, s));
            if span <= 0.0 {
                continue;
            }
            let wind = fbm1(x / 240.0, 2, s ^ 1) - 0.5;
            let y = (k as f32 + 0.5 + wind) * h as f32 / 4.0;
            let r = (3.0 + 13.0 * span) * detail;
            for j in (y - r) as usize..((y + r) as usize).min(h) {
                let t = (j as f32 - y) / r;
                let strand = noise2(x / 48.0, t * 4.0, s ^ 2) + 0.36 * noise2(x / 13.0, t * 12.0, s ^ 3);
                let a = smoothstep(0.38, 1.18, strand) * span * (1.0 - t * t) * 0.42;
                let at = (j * w + i) * 4;
                let sample = encode(0.0, 0.62 - t * 0.3, 0.1, false, a * feather(j, h, detail));
                if sample[3] > out[at + 3] {
                    out[at..at + 4].copy_from_slice(&sample);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peaks::looks;

    #[test]
    fn banks_and_wisps_join_across_negative_and_positive_tile_boundaries() {
        let look = &looks()[5];
        for generate in [cloud_data, wisps] {
            let (w, h) = (384, 255);
            let full = generate(look, -768, w * 4, h, 1.5, 1);
            assert!(full.chunks_exact(4).any(|p| p[3] > 25 && p[3] < 245));
            for row in [0, h - 1] {
                let stride = w * 4 * 4;
                assert!(full[row * stride..(row + 1) * stride].chunks_exact(4).all(|p| p[3] == 0));
            }
            for n in 0..4 {
                let part = generate(look, -768 + (n * w) as i64, w, h, 1.5, 1);
                for (row, strip) in part.chunks_exact(4 * w).zip(full.chunks_exact(16 * w)) {
                    assert!(row == &strip[n * 4 * w..(n + 1) * 4 * w]);
                }
            }
        }
    }

    #[test]
    fn cloudless_looks_leave_the_sky_clear() {
        let mut look = looks().remove(0);
        look.clouds.many = 0.0;
        for generate in [cloud_data, wisps] {
            assert!(generate(&look, 0, 384, 255, 1.5, 7).iter().all(|b| *b == 0));
        }
    }
}
