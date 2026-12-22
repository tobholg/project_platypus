//! The lowest vault. Smoke and successive rows of basalt recede into
//! the heat. A broken escarpment feeds the lake of lava. Keep the pours,
//! their light on the rock and the cooling crust on the same plane.
use super::{Rgb, hash, mix, noise1, noise2, rgb};
use crate::{cells, smooth};

const LAVA_Y: f32 = -9.0;

fn ramp(t: f32) -> f32 {
    smooth(t.clamp(0.0, 1.0))
}

pub(super) fn pixel(layer: usize, x: i64, y: i64, seed: u64) -> Option<Rgb> {
    let (x, y) = (x as f32, y as f32);
    match layer {
        0 => Some(vault(x, y, seed)),
        1 => escarpment(x, y, seed),
        _ => shore(x, y, seed),
    }
}

fn vault(x: f32, y: f32, s: u64) -> Rgb {
    let soot = rgb(19, 16, 28);
    let ember = rgb(237, 78, 29);
    let plume = noise2((x + y * 0.27) / 39.0, y / 63.0, s);
    let curl = noise2(x / 28.0, (y + 38.0 * plume) / 12.0, s ^ 1);
    let smoke = noise2((x + curl * 8.0) / 12.0, (y + 12.0 * curl) / 5.0, s ^ 2);
    let heat = ramp(1.0 + (y + 7.0) / (87.0 + 67.0 * plume));
    let mut c = mix(soot, rgb(142, 49, 44), heat * (0.63 + 0.52 * curl));
    c = mix(
        c,
        rgb(255, 154, 72),
        heat.powi(2) * (0.21 + 0.69 * plume + 0.24 * smoke),
    );

    // Drapes of stone descend through haze, disappearing into the heat.
    let u = x + y * 0.09;
    let roof = -119.0
        + 81.0 * noise1(u / 92.0, s ^ 7)
        + 27.0 * noise1(u / 25.0, s ^ 8)
        + 13.0 * noise1((u / 5.0).floor(), s);
    let hanging = ramp((roof - y) / 49.0);
    c = mix(c, soot, hanging * (0.64 + 0.34 * noise1(u / 10.0, s)));
    for (i, span, lift) in [(0, 81.0, 31.0), (1, 53.0, 12.0), (2, 126.0, 3.0)] {
        let k = s ^ (53 + i);
        let u = x + (y * (0.16 - 0.13 * i as f32));
        let joint = (u / (3.0 + i as f32)).floor();
        let pillar = noise1(joint, k ^ 311);
        let peak = noise1(u / span, k) * 0.69 + noise1(u / 19.0, k ^ 93) * 0.31;
        let h =
            lift + peak.powi(3) * 116.0 + pillar * (3.0 + 15.0 * peak) + 3.0 * noise1(u / 2.0, k);
        if -y < h {
            let t = i as f32;
            let column = mix(soot, rgb(113, 50, 53), 0.14 + 0.19 * pillar);
            c = mix(c, column, 0.41 + 0.21 * t);
            let fog = ramp(1.0 + y / (45.0 - t * 11.0 + 15.0 * curl));
            c = mix(c, ember, fog * (0.37 + 0.43 * plume + 0.17 * smoke));
        }
    }
    c
}

fn escarpment(x: f32, y: f32, s: u64) -> Option<Rgb> {
    let dark = rgb(23, 16, 25);
    let hot = rgb(250, 75, 19);
    let gold = rgb(255, 193, 83);
    // Unevenly spaced breaches in a cliff. One broad molten stream
    // accelerates into thin strands as it drops past the basalt organs.
    const SPAN: f32 = 317.0;
    let bay = (x / SPAN).floor() as i64;
    let roll = |id| hash(bay, id, s);
    let dx = x.rem_euclid(SPAN) - SPAN * (0.30 + 0.40 * roll(1));
    let hand = if roll(2) < 0.5 { -1.0 } else { 1.0 };
    let lip = 18.0 + 72.0 * roll(3).powf(1.5);
    let width = 1.2 + 5.3 * roll(4).powi(2);
    let h = LAVA_Y - y;
    let dist = (dx - hand * 4.0).abs();
    let light = ramp(1.0 - dist / (40.0 + width * 4.0)).powi(2);
    if h < 0.0 {
        // Oblique rafts of cooling crust. Only the breaks are incandescent.
        let z = -h;
        let t = (1.0 + z / 9.0).ln() * 69.0;
        let ripple = noise2(x / 12.0, y, s);
        let (id, a, b, _) = cells(
            x + 4.0 * ripple + 7.0 * noise2(x / 21.0, t / 13.0, s),
            t,
            12.0,
            1.65,
            0.89,
            s ^ 80,
        );
        let gap = b - a;
        let seam = ramp(1.0 - gap / (1.2 + 1.8 * ripple));
        let flare = (1.0 - z / 48.0).max(0.0);
        let reflection = light * flare * (0.24 + 0.8 * ripple);
        let crust = mix(
            dark,
            rgb(159, 39, 21),
            0.1 + 0.25 * hash(id, 3, s) + 0.29 * flare,
        );
        let lava = mix(hot, gold, 0.13 + reflection + 0.38 * ripple);
        let heat = (seam * (0.35 + 0.61 * ripple) + reflection + (1.0 + 1.4 * ripple) / (z + 1.0))
            .min(1.0);
        return Some(mix(dark, mix(crust, lava, heat), ramp(1.0 - z / 79.0)));
    }

    let u = x + h * 0.075;
    let block = (u / 6.0).floor();
    let col = noise1(block, s ^ 72);
    let side = dx * hand;
    let notch = noise1(x / 2.0, s ^ 141) * 2.0 + 0.14 * side;
    let drop = lip - h - notch;
    // The far side of the breach steps up into an irregular buttress.
    // Keep both flanks inside the bay, even at the largest displacement.
    let back = ramp((-side - width - 1.0) / 19.0);
    let shoulder = lip + (12.0 + 68.0 * roll(5)) * back;
    let slope = if side < 0.0 {
        73.0
    } else {
        21.0 + 24.0 * roll(6)
    };
    let crest = shoulder * ramp(1.0 - (side.abs() - 13.0) / slope);
    let ledge = 5.0 + 25.0 * noise1(u / 61.0, s) + 21.0 * noise1(u / 19.0, s ^ 42);
    let top = crest.max(ledge - 32.0) + col * 10.0 + 3.0 * noise1(u / 3.0, s);
    let spray = light * ramp(1.0 - h / 18.0);
    if h > top {
        return None;
    }
    let facet = noise1(block, s ^ 43) * 0.5 + 0.5 * u.rem_euclid(6.0) / 6.0;
    let shelf = noise2(u / 8.0, (h + 0.17 * x) / 3.0, s);
    let heat = ramp(1.0 - h / 14.0) * 0.41 + light * (0.24 + 0.41 * facet);
    let mut c = mix(dark, rgb(92, 42, 41), 0.08 + 0.35 * facet + 0.15 * shelf);
    c = mix(c, hot, heat * (0.48 + 0.49 * facet + 0.23 * shelf));
    if drop >= 0.0 {
        let arc = (drop / lip).sqrt();
        let streak = side - arc * 4.0 + noise1(y / 12.0, s) * 1.6;
        for (offset, size) in [
            (0.0, width),
            (-width - 4.0, 0.54 + roll(7)),
            (width + 3.0 + 5.0 * roll(8), roll(9)),
        ] {
            let r = (streak - offset).abs();
            let w = size * (1.24 - 0.58 * arc) + 0.7 * noise1(y / 5.0, s);
            let strand = noise2(streak / 1.7, h / 15.0, s ^ 82);
            let core = ramp((w - r) * 1.4);
            if r < w + 2.0 && (offset == 0.0 || strand > 0.21) {
                c = mix(c, hot, ramp((w + 2.0 - r) / 3.0));
                c = mix(
                    c,
                    gold,
                    core * (0.12 + 0.98 * strand + 0.27 * spray + 0.4 * ramp(1.0 - drop / 3.0)),
                );
            }
        }
    }
    // Broken steps of nearer basalt interrupt the foot of a pour.
    let foot = 17.0 * noise1(u / 19.0, s ^ 171) + 6.0 * col - 9.0;
    if h < foot && dist > width * 0.7 {
        let rim = ramp(1.0 - (foot - h) / 2.0);
        c = mix(
            dark,
            hot,
            0.14 * facet + 0.44 * light * rim + 0.25 * ramp(1.0 - h / 3.0),
        );
    }
    Some(mix(
        c,
        gold,
        spray * (0.19 + 0.64 * shelf) * (1.0 - dist / 29.0).max(0.0),
    ))
}

fn shore(x: f32, y: f32, s: u64) -> Option<Rgb> {
    let u = x + 0.24 * y;
    let col = (u / 10.0).floor();
    let facet = noise1(col, s ^ 77);
    let crest = 58.0
        - 138.0 * noise1(u / 116.0, s).powi(4)
        - 21.0 * noise1(u / 32.0, s)
        - facet * 17.0
        - noise1(u / 3.0, s) * 4.0;
    let roof = -161.0
        + 95.0 * noise1((x - y * 0.1) / 87.0, s ^ 57).powi(2)
        + 9.0 * noise1(x / 12.0, s)
        + 7.0 * noise1(x / 3.0, s);
    let d = (y - crest).max(roof - y);
    if d < 0.0 {
        return None;
    }
    let rim = if y > crest && d < 1.4 { 0.52 } else { 0.0 };
    let glow = ramp(1.0 - d / 22.0) * (0.13 + facet * 0.24);
    Some(mix(
        rgb(16, 13, 21),
        rgb(191, 55, 26),
        (glow + rim) * (0.45 + 0.55 * facet),
    ))
}

/// Build a vertical strip once when the middle plane is streamed in.
/// Keep the silhouette fixed. Gold moves down the streams, and light
/// travels more slowly along cracks in the skin of the lake. The phase
/// uses absolute coordinates so neighbouring tiles agree at every frame.
pub fn lava_strip(mut rgba: Vec<u8>, x0: i64, y0: i64, width: usize) -> Vec<u8> {
    const FRAMES: usize = 12;
    let len = rgba.len();
    if !rgba.chunks_exact(4).any(|c| c[0] > 153 && c[1] > 40) {
        return rgba;
    }
    rgba.reserve(len * (FRAMES - 1));
    for _ in 1..FRAMES {
        rgba.extend_from_within(..len);
    }
    for i in (0..len).step_by(4) {
        let r = rgba[i] as f32;
        let g = rgba[i + 1] as f32;
        if r <= 153.0 || g <= 40.0 {
            continue;
        }
        let x = (x0 + (i / 4 % width) as i64) as f32;
        let y = (y0 + (i / 4 / width) as i64) as f32;
        let phase = if y < LAVA_Y {
            y * 0.33 + 5.0 * noise1(x / 2.3, 391)
        } else {
            x * 0.075 + 6.0 * noise1(y, 397)
        };
        let gain = ramp((r - 153.0) / 95.0) * ramp((g - 40.0) / 50.0);
        for f in 0..FRAMES {
            let t = std::f32::consts::TAU * f as f32 / FRAMES as f32;
            let flow = (phase - t).sin() * gain;
            let j = i + len * f;
            rgba[j] = (r + 12.0 * flow) as u8;
            rgba[j + 1] = (g + 26.0 * flow) as u8;
            rgba[j + 2] = (rgba[j + 2] as f32 + 13.0 * flow) as u8;
        }
    }
    rgba
}
