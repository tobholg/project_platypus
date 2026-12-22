//! Unworked rock. Keep the long axes different: erosion cuts broad
//! chambers in the upper beds, faults split the Deep into leaning slabs.
use super::{Rgb, hash, mix, noise1, noise2, rgb, scale};
use crate::smooth;

fn ramp(x: f32) -> f32 {
    smooth(x.clamp(0.0, 1.0))
}

/// Eroded limestone. The two lips of each vault lose their roots in
/// mist before the next one begins, even on a very long descent.
pub(super) fn limestone(earth: bool, layer: usize, x: f32, y: f32, s: u64) -> Option<(Rgb, f32)> {
    let dark = if earth {
        rgb(22, 19, 18)
    } else {
        rgb(15, 19, 25)
    };
    let light = if earth {
        rgb(80, 77, 71)
    } else {
        rgb(80, 95, 108)
    };
    if layer == 0 {
        let mist = noise2(x / 98.0, y / 62.0, s ^ 42);
        let beam = noise1((x + y * 0.37) / 41.0, s ^ 109);
        let smoke = noise2(x / 80.0, y / 14.0, s ^ 900);
        let pool = ramp((mist + beam * 0.22 - 0.23) * 1.67);
        let mut c = mix(dark, light, 0.14 + pool * (0.64 + smoke * 0.22));
        // A distant bank and a second, nearer one behind it. Stagger
        // their elevations so the haze can disappear down a side passage.
        for (salt, lift, shadow) in [(41, 0.0, 0.39), (63, 55.0, 0.68)] {
            let k = s ^ salt;
            let u = x + 0.12 * y + 3.0 * noise1(y / 8.0, k);
            let rise = 77.0 * noise1(u / 72.0, k)
                + 26.0 * noise1(u / 19.0, k ^ 30)
                + 9.0 * noise1(u / 4.0, k)
                + 2.0 * noise1(u, k);
            let h = (y + rise - lift).rem_euclid(232.0);
            let veil = ramp((134.0 - h) / 100.0);
            let cut = noise1((u / 8.0).floor(), k ^ 5);
            c = mix(c, dark, shadow * veil * (0.77 + 0.23 * cut));
        }
        return Some((c, 1.0));
    }

    let bay = (x / 336.0).floor() as i64;
    let key = s ^ (bay as u64).wrapping_mul(718_291);
    let a = x.rem_euclid(336.0) / 336.0;
    let centre = 0.35 + 0.30 * hash(bay, 4, s);
    let r = if a < centre {
        a / centre
    } else {
        (1.0 - a) / (1.0 - centre)
    };
    let arch = (r * (2.0 - r)).sqrt();
    let row = (y + 420.0).div_euclid(288.0);
    let h = (y + 420.0).rem_euclid(288.0);
    let k = s ^ (row as i64 as u64).wrapping_mul(345_907);
    let bed = y + 0.14 * x + noise1(x / 53.0, k) * 9.0;
    let joint = noise1((bed / 9.0).floor(), k ^ 60);
    let nib = noise1(x / 4.0, k) * 5.0 + 2.0 * noise1(x, k) + joint * 6.0;
    let shelf = noise1(x / 24.0, k ^ 12) * 23.0;
    let roof = 185.0 - arch * (121.0 + 29.0 * hash(bay, 9, k)) + shelf + nib;
    let floor = 133.0 + arch * 108.0 - 38.0 * noise1(x / 44.0, k ^ 33) - nib;
    let fade = ramp(h / 44.0) * ramp((288.0 - h) / 80.0);
    if h < roof || h >= floor {
        let breakage = noise2(x / 32.0, bed / 10.0, k);
        let facet = if breakage < 0.47 {
            0.02
        } else if breakage < 0.66 {
            0.11
        } else {
            0.18
        };
        let lip = if h >= floor && h < floor + 1.5 && h > roof {
            0.31
        } else {
            0.0
        };
        let face = mix(scale(dark, 0.57), light, facet + 0.07 * joint + lip);
        return Some((face, fade));
    }
    // Seepage follows one broken edge, with a fine satellite stream
    // and a drifting veil of spray. No bright line down every bay.
    if !earth && hash(bay, 33, k) < 0.35 {
        let dx = a * 336.0 - 51.0 - 26.0 * hash(bay, 4, key) - noise1(y / 19.0, k);
        let flow = (1.0 - dx.abs() / 1.4).max(0.0) + 0.4 * (1.0 - (dx - 4.0).abs()).max(0.0);
        let spray = (1.0 - dx.abs() / 8.0).max(0.0) * 0.09;
        let weight = fade * (flow * 0.48 + spray) * ramp((202.0 - h) / 67.0);
        if weight > 0.0 {
            return Some((light, weight));
        }
    }
    None
}

/// Slabs jut in from opposing sides of a rift. The silhouette is cut
/// in local bedding coordinates, so the fractures follow the slope.
pub(super) fn rift(layer: usize, x: f32, y: f32, s: u64) -> Option<(Rgb, f32)> {
    let black = rgb(9, 10, 17);
    let silver = rgb(74, 78, 99);
    let u = x + y * if layer == 1 { 0.46 } else { -0.29 };
    if layer == 0 {
        let fog = noise2((x + 0.26 * y) / 138.0, y / 87.0, s ^ 83);
        let rift = noise1((x + 0.21 * y) / 78.0, s ^ 410);
        let shaft = noise1((x + 0.21 * y) / 19.0, s ^ 20);
        let haze = ramp((fog * 0.43 + rift * 0.57 - 0.24) * 1.86);
        let mut c = mix(black, silver, 0.08 + haze * (0.78 + 0.14 * shaft));
        for (i, pitch, angle) in [(1, 33.0, 0.33), (2, 66.0, -0.36)] {
            let v = x + y * angle + 3.5 * noise1(y / 28.0, s ^ i as u64) + 1.5 * noise1(y / 3.0, s);
            let j = (v / pitch).floor();
            let cut = hash(j as i64, i, s);
            let d = y + (v.rem_euclid(pitch) - pitch * 0.5) * (0.8 - 1.6 * cut);
            let edge = (d + 180.0 * cut + 4.0 * noise1(v / 5.0, s)).rem_euclid(331.0);
            let tone = noise1((v / 9.0).floor(), s ^ 5);
            c = mix(
                c,
                black,
                (0.35 + 0.20 * tone) * ramp((179.0 - edge) / 133.0),
            );
        }
        return Some((c, 1.0));
    }

    let span = if layer == 1 { 285.0 } else { 421.0 };
    let id = (u / span).floor() as i64;
    let key = s ^ (id as u64).wrapping_mul(9_870_421);
    let side = if hash(id, 9, s) > 0.5 { 1.0 } else { -1.0 };
    let dx = (u.rem_euclid(span) - span * (0.32 + 0.36 * hash(id, 2, s))) * side;
    let bed = y + 0.31 * dx + 8.0 * noise1(dx / 32.0, key) + 2.0 * noise1(dx / 4.0, key);
    let plate = (bed / 31.0).floor();
    let ridge = noise1(plate, key) * 17.0 + 3.0 * noise1(bed / 5.0, key);
    let size = if layer == 1 { 89.0 } else { 55.0 };
    let reach = size * (0.36 + 0.56 * noise1(bed / 132.0, key ^ 7));
    let margin = reach - dx.abs() - ridge;
    if margin < 0.0 {
        return None;
    }
    let joint = (dx + noise1(plate, key) * 18.0 + 2.5 * noise1(y / 7.0, key)) / 16.0;
    let facet = noise1(joint.floor(), key ^ 25);
    let face = if dx > 0.0 { 0.04 } else { 0.15 };
    let split = if (bed.rem_euclid(31.0) < 1.0 || joint.rem_euclid(1.0) < 0.065)
        && noise2(dx / 17.0, y / 23.0, key) > 0.51
    {
        0.35
    } else {
        1.0
    };
    let rim = if margin < 1.5 && dx < 0.0 { 0.29 } else { 0.0 };
    let mut c = mix(black, silver, (face + 0.11 * facet) * split + rim);
    // Rare pale ribs, partly buried in the stone.
    if layer == 1 && hash(id, 17, s) < 0.16 {
        let v = (bed + 170.0 * hash(id, 16, s)).rem_euclid(490.0) - 90.0;
        let a = dx + 19.0 - 0.18 * v;
        let rib = v + 0.025 * a * a;
        if (-55.0..62.0).contains(&rib)
            && (0.0..43.0).contains(&a)
            && (a < 3.5 || rib.rem_euclid(14.0) < 3.8 - a * 0.072)
        {
            c = mix(c, silver, 0.24 * split);
        }
    }
    Some((c, 1.0))
}
