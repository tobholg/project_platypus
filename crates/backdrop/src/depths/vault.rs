//! Silhouettes on the far side of the shaft. A span can cross several
//! texture tiles, so its piers, fog and lights all use absolute coordinates.
//! The game exposes this scenery separately, inside the visibility shroud.
use super::{Band, Rgb, hash, mix, noise1, rgb, scale};
use crate::noise2;

/// A distant wall of sheer buttresses separated by luminous mist.
/// Keep the biggest shapes quiet enough for a torch-sized view.
pub(super) fn vault(b: &Band, x: i64, y: i64, s: u64, distant: bool) -> Option<(Rgb, f32)> {
    let (u, v) = (x as f32, y as f32);
    let mist = noise2(u / 135.0, v / 54.0, s ^ 531);
    // Backlight the silhouettes in broad pools. No camera-relative
    // gradient: the light belongs to this part of the distant cavern.
    let shaft = noise1((u + v * 0.31) / 53.0, s ^ 376);
    let bloom = crate::smooth(((mist - 0.22) / 0.62).clamp(0.0, 1.0));
    let cold = match b.name {
        "dirt" => mix(
            rgb(34, 30, 29),
            rgb(89, 106, 118),
            shaft.powi(4) * (0.4 + 0.6 * bloom),
        ),
        "stone" => mix(
            rgb(44, 54, 69),
            rgb(101, 129, 147),
            0.69 * bloom + 0.31 * shaft,
        ),
        "deep" => mix(
            rgb(36, 35, 51),
            rgb(88, 91, 122),
            0.76 * bloom + 0.24 * shaft,
        ),
        "fungal" => mix(rgb(25, 53, 56), rgb(65, 152, 130), bloom * bloom),
        "crystal" => mix(
            rgb(52, 46, 75),
            rgb(135, 145, 170),
            0.52 * bloom + 0.48 * shaft.powi(3),
        ),
        "ice" => mix(rgb(48, 70, 93), rgb(143, 181, 194), bloom),
        _ => mix(b.haze, b.light, 0.22 + 0.55 * bloom),
    };
    // A succession of flooded horizons. Stagger the shelves, and lose
    // their bases and the roots of the hanging spires in horizontal fog.
    let tier = y + match b.name {
        "deep" => 174,
        "stone" => 119,
        "dirt" => 98,
        _ => 152,
    };
    let row = tier.div_euclid(181);
    let level = tier.rem_euclid(181) as f32 - 82.0;
    let veil = noise2(u / 91.0, v / 12.0, s ^ 71);
    let bank = s ^ (row as u64).wrapping_mul(887);
    if distant {
        let depth = level + 21.0 * (noise1(u / 118.0, s ^ 12) - 0.5);
        let beams = noise1((u + v * 0.31) / 13.0, s ^ 51);
        let ray = (shaft * 0.79 + beams * 0.21).powi(4);
        let haze = scale(cold, 1.12 + 0.68 * ray + 0.22 * veil);
        let mut base = haze;
        for (i, reach, pitch, dark) in [
            (0, depth, 28.0, 0.33),
            (1, -depth - 24.0, 47.0, 0.52),
            (2, depth - 29.0, 54.0, 0.66),
        ] {
            let key = bank ^ (i * 353);
            let lean = if i == 1 { -0.045 } else { 0.07 };
            let q = u
                + lean * reach
                + 2.6 * noise1(reach / 15.0, key ^ 47)
                + (noise1(reach.floor() / 2.0, key) * 1.75).floor();
            let (edge, facet) = if b.name == "deep" {
                // Terraced basalt headlands behind the viaduct. Let the
                // faces catch a little of the light coming up through fog.
                let col = ((q + 7.0 * noise1(q / 18.0, key ^ 17)) / 11.0).floor();
                let bench = (noise1(col / 6.0, key) * 6.0).floor();
                let rim = noise1(col, key ^ 42);
                let edge = 32.0 - bench * 7.0 - rim * 19.0
                    + 4.0 * noise1(q / 3.0, key ^ 9)
                    + 2.0 * noise1(q, key ^ 11);
                (edge, 0.66 + 0.34 * rim)
            } else {
                let id = (q / pitch).floor() as i64;
                let tip = pitch * (0.25 + 0.5 * hash(id, 2, key));
                let dist = q.rem_euclid(pitch) - tip;
                let side = if dist < 0.0 { tip } else { pitch - tip };
                let tooth = (1.0 - dist.abs() / side).powi(2);
                let bluff = noise1(q / 56.0, key);
                let lip = 32.0 - 41.0 * bluff + 8.0 * noise1(q / 3.0, key ^ 27)
                    - 16.0 * noise1((q / 6.0).floor(), key ^ 53)
                    + 3.0 * noise1(q, key ^ 55);

                let edge = lip - tooth * (6.0 + hash(id, 5, key).powi(2) * 43.0) * (0.5 + bluff);
                (edge, if dist < 0.0 { 0.8 } else { 1.0 })
            };
            if reach < edge {
                continue;
            }
            let fade = ((82.0 - level.abs()) / 30.0).clamp(0.0, 1.0);
            let fog = ((reach - edge + veil * 20.0) / 105.0).clamp(0.0, 0.84);
            base = mix(base, scale(cold, 0.24), fade * dark * facet * (1.0 - fog));
        }
        return Some((base, 1.0));
    }

    let shift = match b.name {
        "deep" => 150,
        "stone" => 123,
        _ => 91,
    };
    let across = x + shift + (hash(row, 2, s) * 334.0) as i64;
    let bay = across.div_euclid(334);
    let roll = |k| hash(bay, row, s ^ k);
    let local = (across.rem_euclid(334) - 167) as f32;
    let dx = if roll(23) < 0.5 { local } else { -local };
    let dy = level + 6.0 - (roll(29) * 20.0).floor();
    let width = 112.0 + (roll(21) * 33.0).floor();
    let fade = ((width + 20.0 - dx.abs()) / 19.0).clamp(0.0, 1.0)
        * ((95.0 - level) / (42.0 + veil * 23.0)).clamp(0.0, 1.0)
        * ((level + 82.0) / 18.0).clamp(0.0, 1.0);
    if fade == 0.0 {
        return None;
    }

    let stone = mix(scale(b.dark, 0.46), cold, 0.17);
    let edge = mix(stone, cold, 0.37);
    let chipped = noise1(u / 7.0, s ^ 50);
    let heel = width - dx.abs();
    // Coverage is separate from colour. The mist behind the arches
    // and through the spray can scroll at its own speed.
    let mut colour = [0.0; 3];
    let mut alpha = 0.0;
    let mut paint = |c, a: f32| {
        colour = mix(colour, c, a);
        alpha += (1.0 - alpha) * a;
    };
    let choice = roll(11);
    // A thin waterfall drops from a broken ledge, vanishing into spray.
    if b.name == "crystal" {
        // A fan of translucent prisms rising out of a fault. Their
        // diamond tips and bevels catch the light on one side only.
        for j in -3_i64..=3 {
            let h = 52.0 + 40.0 * roll(130 + (j + 3) as u64) + 15.0 * (1.0 - j.abs() as f32 / 3.0);
            let z = 51.0 - dy;
            let a = dx - j as f32 * (15.0 + 0.18 * z) + 0.24 * z * (hash(j, row, s) - 0.5);
            let r = 5.0 + 7.0 * hash(j, bay, s ^ 781);
            let point = h - z - 1.9 * a.abs();
            if a.abs() < r && point >= 0.0 {
                let gleam = if point < 1.4 || (0.0..1.0).contains(&a) {
                    0.78
                } else if point < 2.0 * r {
                    0.47
                } else if a < 0.0 {
                    0.16
                } else {
                    0.04
                };
                paint(mix(stone, rgb(168, 166, 207), gleam * z.max(0.0) / h), 1.0);
            }
        }
        if dy > 45.0 + noise1(u / 6.5, bank) * 17.0 {
            paint(stone, 1.0);
        }
    } else if b.name == "ice"
        || (b.name == "stone" && choice < 0.31)
        || (0.34..0.61).contains(&choice) && b.name != "fungal"
    {
        let cut = dx + 14.0 + 0.5 * noise1(v / 9.0, s);
        let lip = -28.0 + (8.0 * chipped).floor();
        let cliff =
            4.0 - noise1(v / 14.0, s) * 18.0 - 0.17 * (dy - lip) - noise1(v / 2.0, s ^ 7) * 3.0;
        let shelf = lip + (cut.min(0.0) * 0.22).max(-24.0) + 4.0 * noise1(u / 3.0, bank);
        if (cut < cliff || (cut < 4.0 && dy <= lip + 4.0)) && dy >= shelf.floor() {
            let flute = noise1((u / 6.0).floor(), s ^ 562);
            paint(
                if dy == shelf.floor() || cut > cliff - 2.0 {
                    edge
                } else {
                    mix(stone, edge, 0.38 * flute)
                },
                1.0,
            );
        }
        if dy >= lip && cut.abs() < 9.0 + 0.04 * dy {
            let gleam = rgb(137, 168, 180);
            let streak = noise1((u + v * 0.018) / 1.8, s);
            let mist = ((dy - 24.0) / 42.0).clamp(0.0, 1.0);
            let flow = (1.0 - (cut / 10.0).abs()).max(0.0);
            paint(gleam, (0.13 + streak * 0.49) * flow * (1.0 - mist));
            if (cut - 0.5).abs() < 0.65 && dy < 29.0 {
                paint(gleam, 0.46);
            }
        }
        if dy >= lip.min(shelf.floor()) {
            for (at, width, drop) in [(-5.0, 2.5, 0.0), (-12.0, 1.0, 8.0), (-24.0, 1.8, 2.0)] {
                let flow = cut - at - 0.6 * noise1(v / 19.0, s ^ 37);
                let bright = rgb(131, 160, 186);
                let intensity = ((68.0 - dy - drop) / 43.0).clamp(0.0, 1.0);
                let core = (width + 0.5 - flow.abs()).clamp(0.0, 1.0);
                let halo = (1.0 - flow.abs() / (width * 4.0)).max(0.0).powi(2);
                let ripple = noise2(u / 1.8, v / 13.0, s);
                paint(
                    bright,
                    intensity * (0.18 * halo + core * (0.23 + ripple * 0.36)),
                );
            }
        }
    } else if b.name == "fungal" {
        // A grove seen across the hollow, caps silhouetted against mist.
        let i = dx.div_euclid(46.0) as i64;
        let h = 15.0 + hash(i ^ bay, row, s ^ 68) * 63.0;
        let a = dx.rem_euclid(46.0) - 23.0;
        let z = dy + h - 16.0 + a * (hash(i, 99, s) - 0.5) * 0.44;
        let cap = 11.0 - 0.013 * a * a;
        let under = z - cap;
        let glimmer = (1.0 - (a.abs() * 0.033 + under.abs() * 0.063)).max(0.0);
        paint(b.glow, glimmer * 0.24);
        if z > a * a * 0.019 && under <= 3.0 {
            paint(
                if under >= 0.0 {
                    mix(edge, b.glow, 0.17 + 0.3 * noise1((a * 0.55).floor(), s))
                } else if hash(x, y, s) < 0.055 {
                    edge
                } else {
                    stone
                },
                1.0,
            );
        } else if under >= 0.0 && (a - ((z - 12.0) * 0.06).sin() * 3.0).abs() < 2.1 + z * 0.028 {
            paint(stone, 1.0);
        }
    } else if (choice < 0.34 || choice > 0.90) && !matches!(b.name, "dirt" | "toxic") {
        // The hollow causeway. The smaller upper arcade and cutwaters
        // share the same piers. Remove a whole bay in a ruined stretch.
        let a = (dx + 25.0).rem_euclid(50.0) - 25.0;
        let pier = 25.0 - a.abs();
        let rise = (1.0 - (a.abs() / 21.0).min(1.0).powi(2)).sqrt();
        let broken = roll(41) < 0.47 && dx.abs() < 18.0 + 7.0 * chipped;
        if !broken {
            let arch = 39.0 - 32.0 * rise;
            let slot = (a.abs() - 14.0).abs();
            let cutout = dy >= slot * 1.6 + 1.0 && dy < arch - 3.0 && slot < 2.8;
            if dy >= -4.0 && (pier <= 4.0 || dy < arch) && !cutout {
                paint(
                    if dy == -4.0 || dy == -1.0 || dy >= arch - 1.3 && pier > 4.0 {
                        edge
                    } else if pier == 4.0 {
                        mix(stone, edge, 0.63)
                    } else {
                        stone
                    },
                    1.0,
                );
            }
            if (pier <= 5.0 && (dy == 0.0 || dy == 38.0))
                || (dy >= 26.0 && pier < 1.0 + (dy - 26.0) * 0.06)
            {
                paint(edge, 1.0);
            }
            if (-7.0..-4.0).contains(&dy)
                && (pier <= 1.0 || dy == -6.0 && chipped > 0.49 || a.rem_euclid(5.0) == 0.0)
            {
                paint(stone, 1.0);
            }
            // Lanterns on the piers and a pair of lancets in the belfry.
            if pier == 0.0 && dy == -8.0 && hash(dx as i64, bay, s) > 0.43 {
                paint(rgb(215, 158, 84), 1.0);
            }
        }
        let tower = (dx + 75.0).abs();
        if (-68.0..-4.0).contains(&dy) {
            let roof = -59.0 + 2.5 * tower;
            let spire = tower == 0.0 || (tower == 8.0 && dy >= -47.0);
            let buttress = tower <= 9.0 && dy >= -35.0 || tower <= 11.0 && dy >= -14.0;
            if spire || buttress || dy >= roof && tower <= 11.0 {
                paint(
                    if tower == 9.0 || dy == -35.0 || dy == -18.0 {
                        edge
                    } else {
                        stone
                    },
                    1.0,
                );
                let slit = (tower - 3.0).abs();
                if slit <= 1.0 && dy >= -31.0 + slit * 2.0 && dy <= -23.0 {
                    paint(
                        if roll(19) < 0.82 {
                            rgb(194, 142, 82)
                        } else {
                            cold
                        },
                        1.0,
                    );
                }
            }
            // Twin pinnacles, weathered string courses and the gate.
            let pinnacle = (tower - 11.0).abs();
            if pinnacle * 4.0 <= dy + 49.0 && pinnacle <= 1.0
                || tower <= 14.0 && (dy == -18.0 || dy == -34.0)
                || tower <= 14.0 && dy >= -12.0 && pinnacle <= 2.0
            {
                paint(if pinnacle == 1.0 { edge } else { stone }, 1.0);
            }
            if tower < 3.0 && dy > -14.0 + tower * 1.4 {
                paint(edge, 0.38);
            }
            if tower == 1.0 && dy == -64.0 {
                paint(edge, 1.0);
            }
            let window = ((tower - 3.0).powi(2) + (dy + 27.0).powi(2)).sqrt();
            if roll(19) < 0.82 {
                paint(
                    rgb(225, 144, 67),
                    0.33 * (1.0 - window / 12.0).max(0.0).powi(2),
                );
            }
        }
    } else if choice < 0.85 {
        // The mine's old trestle. Splayed timbers, cross-bracing and a
        // slack rail rope. A cage hangs below the hoist.
        let a = (dx + 25.0).rem_euclid(50.0) - 25.0;
        let post = 3.0 + dy * 0.075;
        let brace = (a.abs() - (17.0 - dy * 0.82)).abs();
        let cross = (a.abs() - post * (dy.rem_euclid(18.0) / 9.0 - 1.0).abs()).abs();
        if (-2.0..=0.0).contains(&dy)
            || dy > 0.0
                && ((a.abs() - post).abs() < 1.2
                    || dy < 16.0 && brace < 1.1
                    || cross < 0.74
                    || dy.rem_euclid(18.0) < 2.0 && a.abs() < post + 2.0)
        {
            paint(if dy == -2.0 { edge } else { stone }, 1.0);
        }
        let rope = (a.abs() * (50.0 - a.abs()) * 0.009).round() - 12.0;
        if (-12.0..-2.0).contains(&dy) && (a == 0.0 || dy == rope) {
            paint(stone, 1.0);
        }
        let cage = (dx - 19.0).abs();
        if (-19.0..-2.0).contains(&dy)
            && (cage < 1.0 || (dx + dy - 2.0).abs() <= 1.0 && dy >= -17.0)
            || cage < 1.0 && (0.0..35.0).contains(&dy)
            || cage <= 4.0
                && (35.0..=44.0).contains(&dy)
                && (dy < 37.0 || dy > 42.0 || cage.rem_euclid(2.0) == 0.0)
        {
            paint(stone, 1.0);
        }
        if (dx == 2.0 || dx == 3.0) && (-10.0..=-8.0).contains(&dy) {
            paint(rgb(206, 143, 72), 1.0);
        }
    } else {
        // The tips of giant ribs emerging from a buried spine.
        let index = (dx / 20.0).floor();
        let length = 24.0 + 39.0 * (1.0 - (index / 6.0).powi(2)).max(0.0);
        let t = (26.0 - dy) / length;
        let rib = dx.rem_euclid(20.0) - 15.0 + t * t * 13.0;
        if dy >= 26.0 || (0.0..1.0).contains(&t) && rib.abs() < 4.4 - 3.8 * t {
            paint(if rib > 0.0 && dy < 26.0 { edge } else { stone }, 1.0);
        }
    }
    // The spans die into fractured cliffs. Shelves extend down into
    // the mist, avoiding a flat rectangular end to the bridge.
    let ledge = -8.0 - 23.0 * chipped - noise1(u / 2.0, bank) * 6.0;
    let face = 9.0 + 9.0 * noise1((v / 6.0).floor(), s ^ 277) + 0.15 * dy;
    if heel < face && dy >= ledge {
        paint(
            if heel > face - 2.0 {
                edge
            } else {
                mix(stone, edge, 0.36 * chipped)
            },
            1.0,
        );
    }
    (alpha > 0.0).then(|| (scale(colour, alpha.recip()), alpha * fade))
}
