//! Shoreline coordinates, y down. Keep the distant banks and their
//! broken reflections on the same plane. Foreground water still waves
//! and catches local light independently.
use super::{Rgb, hash, mix, noise1, noise2, rgb, scale};
use crate::smooth;

fn ramp(x: f32) -> f32 {
    smooth(x.clamp(0.0, 1.0))
}

pub(super) fn pixel(sea: bool, layer: usize, x: i64, y: i64, s: u64) -> Option<(Rgb, f32)> {
    let (u, v) = (x as f32, y as f32);
    let ink = rgb(8, 13, 18);
    let mist = if sea {
        rgb(62, 91, 97)
    } else {
        rgb(94, 117, 129)
    };
    let petrol = if sea {
        rgb(25, 74, 79)
    } else {
        rgb(42, 92, 109)
    };
    let ripple = noise2(u / 17.0, v, s ^ 43);
    let depth = v.max(0.0);
    if layer == 0 {
        if v >= 0.0 {
            // Below the shafts, leave only broad, very dark folds of cold
            // water. These remain behind terrain and the visibility mask.
            let flow = noise2(u / 106.0, v / 83.0, s ^ 78);
            let veil = noise2((u + flow * 82.0) / 68.0, (v + u * 0.16) / 118.0, s ^ 84);
            let deep = mix(rgb(10, 23, 34), rgb(15, 38, 48), 0.34 * flow + 0.66 * veil);
            let light = 1.0 / (1.0 + (v / 83.0).powi(2));
            let slant = u + v * 0.29 + 3.0 * noise1(v / 15.0, s);
            let shaft = noise1(slant / 43.0, s) * 0.71 + noise1(slant / 8.0, s) * 0.29;
            let gloss = (ripple - 0.35).max(0.0) * ramp(1.0 - v / 23.0);
            let c = mix(deep, petrol, light * (0.21 + 0.69 * shaft));
            return Some((mix(c, mist, gloss), 1.0));
        }
        let cloud = noise2(u / 73.0, v / 19.0, s);
        let bank = noise1(u / 94.0, s ^ 12);
        let glow = ramp(1.0 + v / if sea { 113.0 } else { 195.0 });
        let broad = noise2(u / 162.0, v / 110.0, s ^ 3);
        let mut c = mix(
            ink,
            mist,
            0.09 + 0.42 * broad + glow * (0.34 + 0.28 * cloud),
        );
        // The ocean's far shore almost disappears. In the hall, a second
        // vaulted bank steps back into haze at the foot of the cliff.
        let h = (if sea { 24.0 } else { 106.0 }) * bank.powi(2)
            + noise1(u / 17.0, s ^ 3) * 9.0
            + noise1(u / 4.0, s) * 4.0;
        if v > -h {
            c = mix(c, ink, 0.54 * ramp(-v / 43.0));
        }
        let streak = noise2(u / 65.0, (v + cloud * 11.0) / 4.0, s ^ 33);
        let vapour = ramp(1.0 + v / (7.0 + 21.0 * cloud)) * (0.42 + 0.88 * streak);
        return Some((
            mix(c, rgb(126, 146, 153), vapour * (0.23 + 0.29 * bank)),
            1.0,
        ));
    }

    if layer == 1 {
        let t = if v < 0.0 {
            u
        } else {
            u + (ripple - 0.5) * (4.0 + 0.58 * v) * ramp(1.0 - v / 42.0)
        };
        let bank = noise1(t / 85.0, s ^ 51);
        let rock = noise1(t / 15.0, s ^ 72);
        let chip = noise1(t / 3.0, s);
        let crest = if sea {
            (bank - 0.73) * 84.0
        } else {
            (bank - 0.39) * 110.0
        };
        let height = crest + 12.0 * rock + 4.0 * chip + 3.0 * noise1((t / 8.0).floor(), s ^ 51);
        if v.abs() < height {
            let facet = noise1((t / 7.0).floor(), s);
            let c = mix(ink, mist, 0.05 + 0.13 * facet + 0.08 * rock);

            if v >= 0.0 {
                let reflection = ramp(1.0 - v / 31.0) * (0.34 + 0.62 * ripple);
                return Some((c, reflection * ramp((height - v) / 5.0)));
            }
            return Some((mix(c, mist, ramp(1.0 + v / 14.0) * 0.34), 1.0));
        }
        if v > 0.0 {
            // A sunken shelf beyond the drop-off.
            let ledge = 96.0 + if sea { 29.0 } else { 0.0 }
                - bank * 67.0
                - (rock * 4.0).floor() * 4.0
                - chip * 3.0;
            if v < ledge {
                return None;
            }
            let relief = ramp((v - ledge) / 21.0) * ramp((208.0 - v) / 104.0);
            return Some((ink, relief * 0.64));
        }
        // Long broken pendants and stepped galleries over lake halls.
        // The sea has hundreds of cells of empty air instead.
        if sea {
            return None;
        }
        let point = noise1(u / 11.0, s ^ 15);
        let roof = 85.0 + 124.0 * bank - 30.0 * point.powi(5) - 9.0 * chip;

        if -v < roof {
            return None;
        }
        let thickness = -v - roof;
        let drip = hash((x as f32 / 25.0).floor() as i64, 0, s);
        let c = if thickness < 8.0 && drip > 0.49 && hash(x, y, s) < 0.045 {
            rgb(128, 171, 166)
        } else {
            let bed = noise2(t / 39.0, (v - t * 0.22) / 23.0, s);
            mix(ink, mist, 0.03 + 0.09 * point + 0.06 * rock + 0.13 * bed)
        };
        return Some((c, 1.0));
    }

    // Low headlands and their footings. Long gaps leave open water.
    let span = if sea { 753.0 } else { 381.0 };
    let id = (u / span).floor() as i64;
    let mid = span * (0.34 + 0.32 * hash(id, 8, s));
    let dx = u.rem_euclid(span) - mid + 0.32 * v.min(180.0);
    let reach = if sea { 45.0 } else { 70.0 };
    let course = ((v + 0.19 * dx) / 7.0).floor();
    let shelf = noise1(course, s ^ 53) * 0.14 + noise1(u / 5.0, s) * 0.08;
    let slope = dx.abs() / reach - v.max(0.0) * 0.004 + shelf;
    let crest = 0.8 * noise1(u / 23.0, s) + 0.2 * noise1(u / 5.0, s);
    let height = (0.81 - slope) * reach * (0.25 + crest) * if sea { 0.54 } else { 1.0 };
    if slope > 0.81 || -v > height || v > 174.0 {
        return None;
    }
    let face = noise1((u / 14.0).floor(), s ^ 12);
    let rim = if -v > height - 1.0 && v < 0.0 {
        0.36
    } else {
        0.0
    };
    let c = mix(scale(ink, 0.6), mist, face * 0.12 + rim);
    // Only the exposed island has a crisp silhouette. Lose its contour
    // in the water over the first few dozen cells.
    let edge = ramp((0.81 - slope) / 0.24);
    let submerged = ramp(depth / 41.0);
    let opacity = 1.0 - submerged * (1.0 - 0.7 * edge);
    Some((c, opacity * ramp((174.0 - depth) / 115.0)))
}
