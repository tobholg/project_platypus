//! The bottom of the world has a single horizon. The smoke, foundries
//! and near shore move independently. Keep the falls and their reflections
//! on one plane so they meet even while the camera climbs.
use super::{Rgb, hash, mix, noise1, noise2, rgb, scale};

pub(super) fn pixel(layer: usize, x: i64, y: i64, seed: u64) -> Option<Rgb> {
    let (u, v) = (x as f32, y as f32);
    match layer {
        0 => Some(basin(u, v, seed)),
        1 => foundry(u, v, seed),
        _ => shore(u, v, seed),
    }
}

fn basin(x: f32, y: f32, s: u64) -> Rgb {
    // Smoke in long, wind-sheared banks above overlapping crater rims.
    let smoke = noise2((x + y * 0.85) / 54.0, y / 26.0, s);
    let billow = noise2(x / 22.0, (y + smoke * 23.0) / 9.0, s ^ 1);
    let rise = (1.0 - ((y + 35.0) / 111.0).abs()).max(0.0);
    let heat = rise * (0.73 + 0.24 * smoke + 0.14 * billow);
    let mut c = mix(rgb(37, 25, 39), rgb(192, 76, 42), heat.min(1.0));
    c = mix(c, rgb(252, 155, 72), heat.powi(4).min(1.0) * 0.78);
    for (i, size, lift) in [(0, 42.0, 59.0), (1, 69.0, 43.0), (2, 107.0, 26.0)] {
        let k = s ^ (i + 73);
        let q = (x + 16.0 * noise1(x / 47.0, k ^ 1)) / size;
        let tilt = 0.18 + 0.64 * noise1(q.floor(), k ^ 93);
        let flank = (q.rem_euclid(1.0) - tilt).abs();
        let width = if q.rem_euclid(1.0) < tilt {
            tilt
        } else {
            1.0 - tilt
        };
        let peak = (1.0 - flank / width).min(0.79) * noise1(q.floor(), k);
        let crest = -lift
            - peak * 41.0
            - noise1(x / 12.0, k ^ 7) * 13.0
            - noise1(x / 2.5, k ^ 17) * 4.0
            - noise1(x / 90.0, k ^ 71) * 14.0;
        if y >= crest {
            let shadow = rgb(47, 26, 39);
            let ash = ((y - crest) / 54.0).clamp(0.0, 1.0);
            c = mix(c, shadow, 0.36 + i as f32 * 0.17);
            c = mix(c, rgb(224, 89, 38), ash * 0.58);
        }
    }
    c
}

fn foundry(x: f32, y: f32, s: u64) -> Option<Rgb> {
    // Every headland has its own silhouette. Some carry a derelict
    // furnace with a pair of tapered stacks and arched discharge ports.
    let bay = (x / 416.0).floor() as i64;
    let roll = |id| hash(bay, id, s);
    let dx = x.rem_euclid(416.0) - 176.0 - 64.0 * roll(1);
    let u = if roll(2) < 0.5 { -dx } else { dx };
    let h = -y - 21.0;
    let lip = 27.0 + 17.0 * roll(3);
    let stone = rgb(46, 26, 34);
    let fire = rgb(255, 133, 48);
    let broken = noise1(x / 5.0, s ^ 55);
    let d = u - 28.0;
    let reflection = (1.0 - d.abs() / 62.0).max(0.0);
    if h < 0.0 {
        let ripple = noise2(x / 18.0, y, s);
        let shine = (0.52 + 0.42 * reflection + 0.52 * ripple + h * 0.027).clamp(0.0, 1.0);
        let hot = if h > -2.0 || ripple > 0.81 {
            rgb(255, 165, 64)
        } else {
            rgb(210, 68, 24)
        };
        return Some(mix(stone, hot, shine * shine));
    }

    let edge = lip - ((u.abs() - 50.0).max(0.0) / 11.0).floor() * 6.0;
    let crest = edge + broken * 5.0 + noise1((x / 13.0).floor(), s) * 9.0;
    let mut c = None;
    if h <= crest {
        let joint = noise1(((x + y * 0.13) / 6.0).floor(), s ^ 13);
        let hot = (1.0 - h / 23.0).max(0.0).powi(2);
        c = Some(mix(
            stone,
            fire,
            0.07 * joint + 0.46 * hot + 0.17 * reflection.powi(3),
        ));
    }
    if roll(8) > 0.32 {
        let z = h - lip;
        let wall = (u + 7.0).abs();
        let port = (u + 7.0).rem_euclid(14.0) - 7.0;
        if wall < 52.0 && z > 0.0 && z < 22.0 + (wall / 6.0).floor() % 2.0 * 3.0 {
            let arch = port.abs() < 3.3 && z < 16.0 - port.powi(2) * 0.35;
            c = Some(if arch {
                mix(fire, stone, 0.12 + 0.64 * (z / 16.0) + 0.15 * broken)
            } else if (19.0..21.0).contains(&z) {
                scale(stone, 1.6)
            } else {
                stone
            });
        }
        for (at, height) in [
            (-33.0, 43.0 + roll(6) * 21.0),
            (-6.0, 39.0 + roll(5) * 15.0),
        ] {
            let dist = (u - at).abs();
            let rim = (height - z).floor();
            let radius = 6.0 + rim * 0.13 + if rim < 4.0 || rim == 12.0 { 3.0 } else { 0.0 };
            if rim < 0.0 && rim > -40.0 {
                let drift = u - at + rim * 0.43 + 5.0 * noise1(z / 8.0, s);
                let plume = (1.0 - drift.abs() / (10.0 - rim * 0.37)).max(0.0);
                let haze = plume * (1.0 + rim / 40.0) * noise2(x / 8.0, y / 6.0, s);
                if haze > 0.06 {
                    c = Some(mix(rgb(61, 31, 39), fire, haze * (1.0 + rim / 40.0)));
                }
            }
            if z >= 21.0 && z < height && dist < radius {
                c = Some(if rim < 1.0 {
                    rgb(177, 60, 29)
                } else {
                    scale(stone, 0.8 + 0.45 * dist / radius)
                });
            }
        }
    }
    if h < lip {
        for (at, width) in [(0.0, 5.0), (-11.0, 1.5), (7.0, 0.9)] {
            let a = (d - at + noise1(y / 10.0, s)).abs();
            if a < width + 0.06 * h {
                let seam = noise2(x / 2.2, y / 14.0, s ^ 91);
                c = Some(mix(rgb(173, 44, 21), rgb(255, 182, 64), 0.38 + 0.61 * seam));
            }
        }
    }
    c
}

fn shore(x: f32, y: f32, s: u64) -> Option<Rgb> {
    // Slanted basalt plates in silhouette, with a broken, hot upper lip.
    let u = x + y * 0.54 + 184.0;
    let slab = (u / 13.0).floor();
    let rise = noise1(u / 126.0, s).powi(3);
    let crest = 23.0
        - 108.0 * rise
        - 21.0 * noise1(slab, s ^ 39)
        - u.rem_euclid(13.0) * 0.32
        - noise1(x / 2.0, s) * 3.0;
    let depth = y - crest;
    if depth < 0.0 {
        return None;
    }
    let facet = noise1(slab, s ^ 12);
    let edge = if depth < 1.5 {
        0.57
    } else {
        0.18 * (1.0 - depth / 21.0).max(0.0)
    };
    Some(mix(
        rgb(32, 23, 32),
        rgb(206, 69, 32),
        edge * facet + 0.055 * facet,
    ))
}
