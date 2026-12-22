//! Silhouettes on the far side of the shaft. A span can cross several
//! texture tiles, so its piers, fog and lights all use absolute coordinates.
//! The game exposes this scenery separately, inside the visibility shroud.
use super::{Band, Rgb, hash, mix, noise1, rgb, scale};
use crate::noise2;

/// A distant wall of sheer buttresses separated by luminous mist.
/// Keep the biggest shapes quiet enough for a torch-sized view.
pub(super) fn vault(b: &Band, x: i64, y: i64, s: u64) -> Rgb {
    let (u, v) = (x as f32, y as f32);
    let mist = noise2(u / 135.0, v / 54.0, s ^ 531);
    // Backlight the silhouettes in broad pools. No camera-relative
    // gradient: the light belongs to this part of the distant cavern.
    let shaft = noise1((u + v * 0.31) / 53.0, s ^ 376);
    let bloom = crate::smooth(((mist - 0.22) / 0.62).clamp(0.0, 1.0));
    let cold = match b.name {
        "dirt" => mix(rgb(34, 30, 29), rgb(89, 106, 118), shaft.powi(4) * (0.4 + 0.6 * bloom)),
        "stone" => mix(rgb(44, 54, 69), rgb(101, 129, 147), 0.69 * bloom + 0.31 * shaft),
        "deep" => mix(rgb(36, 35, 51), rgb(88, 91, 122), 0.76 * bloom + 0.24 * shaft),
        "underworld" => {
            // Hot mist climbs from the low shelves and disperses upward.
            let height = (v + 33.0 * noise1(u / 88.0, s ^ 33)).rem_euclid(238.0);
            let heat = ((height / 208.0).min(1.0) * ((238.0 - height) / 30.0).min(1.0)).powi(2);
            mix(rgb(72, 30, 30), rgb(189, 73, 32), 0.38 * bloom + 0.62 * heat)
        }
        "fungal" => mix(rgb(25, 53, 56), rgb(65, 152, 130), bloom * bloom),
        "crystal" => mix(rgb(52, 46, 75), rgb(135, 145, 170), 0.52 * bloom + 0.48 * shaft.powi(3)),
        "ice" => mix(rgb(48, 70, 93), rgb(143, 181, 194), bloom),
        _ => mix(b.haze, b.light, 0.22 + 0.55 * bloom),
    };
    let rift = u
        + v * 0.06
        + 17.0 * noise2(u / 77.0, v / 93.0, s ^ 89)
        + 4.0 * noise2(u / 24.0, v / 32.0, s ^ 18);
    let ridge = noise1(rift / 44.0, s ^ 8) + 0.27 * noise1(rift / 11.0, s ^ 9);
    let face = if ridge < 0.42 {
        0.58
    } else if ridge < 0.73 {
        0.78
    } else {
        1.0
    };
    let base = scale(cold, face * (0.96 + 0.08 * noise1(rift / 5.0, s)));
    // Stagger the horizons. Fade the feet of every span into the haze
    // before the next one, and put stone abutments under its ends.
    let row = y.div_euclid(238);
    let across = x + (hash(row, 2, s) * 334.0) as i64;
    let bay = across.div_euclid(334);
    let roll = |k| hash(bay, row, s ^ k);
    let local = (across.rem_euclid(334) - 167) as f32;
    let dx = if roll(23) < 0.5 { local } else { -local };
    let dy = y.rem_euclid(238) as f32 - 95.0 - (roll(29) * 48.0).floor();
    let width = 99.0 + (roll(21) * 48.0).floor();
    let fade =
        ((width + 20.0 - dx.abs()) / 19.0).clamp(0.0, 1.0) * ((92.0 - dy) / 52.0).clamp(0.0, 1.0);
    if fade == 0.0 || dy < -78.0 {
        return base;
    }

    let stone = scale(mix(b.haze, b.dark, 0.45), 0.70);
    let edge = mix(stone, cold, 0.37);
    let chipped = noise1(u / 7.0, s ^ 50);
    let heel = width - dx.abs();
    let mut result = base;
    let choice = roll(11);
    // A thin waterfall drops from a broken ledge, vanishing into spray.
    if choice < 0.36 {
        let cut = dx + 14.0 + 0.5 * noise1(v / 9.0, s);
        let lip = -28.0 + (8.0 * chipped).floor();
        if cut < 3.0 && dy >= lip && dy < 20.0 - cut * 0.48 {
            result = if dy == lip { edge } else { stone };
        }
        if dy >= lip && cut.abs() < 6.0 + 0.04 * dy {
            let gleam = if b.name == "underworld" {
                rgb(222, 107, 42)
            } else {
                rgb(137, 168, 180)
            };
            let streak = noise1((u + v * 0.018) / 1.8, s);
            result = mix(result, gleam, 0.20 + 0.45 * streak);
        }
    } else if b.name == "fungal" {
        // A grove seen across the hollow, caps silhouetted against mist.
        let i = dx.div_euclid(46.0) as i64;
        let h = 18.0 + hash(i, row, s) * 54.0;
        let z = dy + h;
        let a = dx.rem_euclid(46.0) - 23.0;
        if z >= 0.0 && z < 9.0 && a * a < z * 54.0 {
            result = if z > 7.0 {
                mix(edge, b.glow, 0.33)
            } else {
                stone
            };
        } else if z >= 8.0 && (a - (z * 0.06).sin() * 3.0).abs() < 2.0 + z * 0.02 {
            result = stone;
        }
    } else if choice < 0.68 {
        // A vaulted crossing, sometimes broken away at its centre. Thin
        // lancets in a bell tower are the only signs of habitation.
        let a = (dx + 23.0).rem_euclid(46.0) - 23.0;
        let rise = (1.0 - (a.abs() / 20.0).min(1.0).powi(2)).sqrt();
        let broken = roll(41) < 0.54 && dx.abs() < 21.0 + 5.0 * chipped;
        if !broken && dy >= -3.0 && (a.abs() >= 20.0 || dy < 31.0 - 26.0 * rise) {
            result = if dy == -3.0 || dy == 1.0 || dy == 30.0 {
                edge
            } else {
                stone
            };
        }
        let tower = (dx + 69.0).abs();
        if dy < -3.0 && tower <= 10.0 && (dy >= -39.0 || tower * 2.4 <= dy + 63.0) {
            result = if tower == 10.0 || dy == -39.0 {
                edge
            } else {
                stone
            };
            if (tower == 3.0 || tower == 4.0) && (-32.0..=-26.0).contains(&dy) && roll(19) > 0.45 {
                result = rgb(184, 140, 82);
            }
        }
    } else if choice < 0.85 {
        // Old timber gantry, diagonal braces and the broken end of a rope.
        let span = dx.rem_euclid(31.0);
        let brace = (span - dy * 0.8).abs().min((31.0 - span - dy * 0.8).abs());
        if (-2.0..=0.0).contains(&dy) || dy > 0.0 && (span < 2.0 || (dy < 19.0 && brace < 1.1)) {
            result = stone;
        }
        if dx == 13.0 && (0.0..39.0).contains(&dy) {
            result = stone;
        }
        if (dx - 13.0).abs() <= 2.0 && (38.0..42.0).contains(&dy) {
            result = edge;
        }
        if dy == -4.0 && (dx == -30.0 || dx == -29.0) {
            result = rgb(192, 145, 87);
        }
    } else {
        // The tips of giant ribs emerging from a buried spine.
        let index = (dx / 20.0).floor();
        let length = 24.0 + 39.0 * (1.0 - (index / 6.0).powi(2)).max(0.0);
        let t = (26.0 - dy) / length;
        let rib = dx.rem_euclid(20.0) - 15.0 + t * t * 13.0;
        if dy >= 26.0 || (0.0..1.0).contains(&t) && rib.abs() < 4.4 - 3.8 * t {
            result = if rib > 0.0 && dy < 26.0 { edge } else { stone };
        }
    }
    if heel < 14.0 + chipped * 5.0 + 0.22 * dy && dy > -9.0 + 5.0 * chipped {
        result = stone;
    }
    mix(base, result, fade)
}
