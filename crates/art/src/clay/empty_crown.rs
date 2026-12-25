//! The Empty Crown. An empty pointed arch within a diadem. The same
//! arch recurs in the breastplate and the stole.
use super::{Clay, V, ease, joint, stride};
use std::f32::consts::TAU;

const X: V = V(1., 0., 0.);
const Y: V = V(0., 1., 0.);
const Z: V = V(0., 0., 1.);

// The six tines pivot from the same continuous band. Only the tips
// fan out when the crown opens. All coordinates rotate with the brow.
fn coronet(c: &mut Clay, brow: V, tilt: f32, open: f32, wave: f32) {
    let at = |x, y, z| brow + V(x, y, z).pitch(tilt);
    for side in [-1., 1.] {
        let band = |x: f32, z| at(2. + side * x, -0.62 * x, z);
        let up = Y.pitch(tilt);
        for (i, (inside, outside, reach, height, flare)) in [
            (3.8, 6.3, 10., 8., 3.),
            (1.5, 4.8, 5.7, 17., 2.5),
            (0., 2.5, 1.5, 10., 1.),
        ]
        .into_iter()
        .enumerate()
        {
            let depth = 12. + i as f32;
            let a = band(inside, depth);
            let b = band(outside, depth);
            let ridge = a.to(b, 0.5);
            let tip = at(
                1.5 + side * (reach + open * flare),
                height + open * (2. + wave),
                depth,
            );
            let (left, right) = if side < 0. { (b, a) } else { (a, b) };
            c.skin(left, ridge, tip, "j");
            c.skin(ridge, right, tip, "l");
            c.line(left, tip, 0.5, 'i');
            c.line(right, tip, 0.5, 'm');
            c.line(ridge, tip, 1., 'k');
            c.dot(tip + Z, 'n');
        }
        let apex = band(0., 17.);
        let temple = band(6.3, 17.);
        c.skin(apex, temple, temple + up * 2., "j");
        c.skin(apex, apex + up * 2., temple + up * 2., "j");
        c.line(apex, temple, 1., 'k');
        c.line(apex + up, temple + up, 1., 'n');
        c.dot(temple + Z * 2., 'm');
    }
}

fn diadem(c: &mut Clay, brow: V, tilt: f32, open: f32, wave: f32) {
    let at = |x, y, z| brow + V(x, y, z).pitch(tilt);
    // A narrow hood in three-quarter view. The trailing edge stops at
    // the nape, leaving space between the head and the shoulder plates.
    c.limb(at(-2., -2., 0.), at(-2., -7., 0.), 6.5, 6., "abccd");
    c.skin(at(-7., 1., 1.), at(-9., -12., 1.), at(3., -8., 2.), "b");
    c.line(at(-7., 1., 2.), at(-9., -12., 2.), 1., 'e');
    c.line(at(-6., -3., 3.), at(-7., -10., 3.), 2., 'd');
    let apex = at(2., 0., 10.);
    let chin = at(3., -14., 10.);
    for side in [-1., 1.] {
        let edge = at(2. + side * 4.5, -4., 10.);
        let jaw = at(2. + side * 3.5, -11., 10.);
        let rim = at(2. + side * 6.3, -4., 10.);
        let spur = at(3. + side * 3., -15., 10.);
        c.skin(apex, edge, jaw, "v");
        c.skin(apex, jaw, chin, "v");
        c.skin(apex, edge, rim, "k");
        c.skin(edge, rim, spur, "i");
        c.line(apex, edge, 1., 'm');
        c.line(edge, jaw, 1., 'j');
        c.line(rim, spur, 1., 'l');
        c.dot(spur + Z, 'm');
    }
    coronet(c, brow, tilt, open, wave);
    // Two pinpoints set back from the arch. Keep them one pixel each
    // even when the brow pitches. The ember fringe is lit with the hood.
    for x in [0.5, 4.5] {
        let eye = at(x, -6., 20.);
        for off in [X, -X, Y, -Y] {
            c.dot(eye + off, if open > 0.5 { 'w' } else { 'h' });
        }
        c.dot(eye + Z, 'g');
    }
    let gem = at(2., 3., 20.);
    c.limb(gem + Y, gem - Y, 1.5, 0.8, "ist");
    c.dot(gem + Z * 2., if open > 0. { 'y' } else { 'u' });
}

fn robes(c: &mut Clay, waist: V, p: f32, walking: bool, open: f32) {
    let wave = |i: f32| (TAU * p - i).sin();
    for side in [-1., 1.] {
        let (x, h) = if walking {
            stride(p + side * 0.25, 0.58, 10., 5.)
        } else {
            (side * 8., 0.)
        };
        let boot = V(x, 2. + h, -4.);
        c.limb(waist, boot + Y * 3., 5., 3., "aab");
        c.limb(boot - X, boot + X * 6., 2., 1.3, "aijk");
        c.skin(boot - X * 2. + Y * 7., boot + X * 9., boot - X * 2., "ij");
        for n in 0..3 {
            let b = boot + X * (n as f32 * 2.) + Z * 3.;
            c.line(b + Y * (5. - n as f32), b + X * 2. + Y, 1., 'k');
        }
        c.line(boot + Y * 2. + X * 5., boot + X * 9., 3., 'l');
    }
    // Separate, unequal gores, with dark valleys and a ridge of light.
    let trailing = if walking { 8. } else { 0. };
    for (i, (x, y)) in [
        (-35., 7.),
        (-28., 1.),
        (-24., 5.),
        (-19., 0.),
        (-14., 2.),
        (-10., 0.),
        (-5., 3.),
        (0., 1.),
        (6., 9.),
        (13., 3.),
        (19., 7.),
    ]
    .into_iter()
    .enumerate()
    {
        let f = i as f32;
        let top = waist + V(f * 1.65 - 9., 0., 0.);
        let tip = V(
            x + wave(f * 0.52) * 2. - trailing,
            y + open * (5. + wave(f) * 3.),
            1.,
        );
        let ridge = top.to(tip, 0.65) + V(2., 0., 1.);
        let l = top - X * 4.;
        let r = top + X * 3.;
        c.skin(l, r, tip, "a");
        c.skin(l, tip - X * 4. + Y * 5., tip, "a");
        c.skin(l, ridge, tip, "b");
        c.skin(r, ridge, tip, "c");
        c.skin(l, r, ridge, "bc");
        c.line(r, ridge, 0.4, if i % 3 == 0 { 'e' } else { 'd' });
        c.line(ridge, tip, 0.5, if i % 2 == 0 { 'd' } else { 'c' });
        if i % 3 != 0 {
            let split = ridge.to(tip, 0.47);
            c.skin(ridge, split - X * 3., tip - X * 5. + Y * 2., "b");
            c.line(split - X * 3., tip - X * 5. + Y * 2., 0.7, 'd');
        }
    }
    // Split stole with worn embroidery, drifting clear of the hem.
    for side in [-1., 1.] {
        let a = waist + V(3. + side * 3., 1., 7.);
        let b = a + V(side * 3. - 2., -13., 0.);
        let end = V(
            2. + side * 9. + wave(side) * 2. - trailing,
            9. + side * 2. + open * 5.,
            7.,
        );
        c.skin(a - X * 3., a + X * 3., b - X * 3., "s");
        c.skin(b - X * 3., b + X * 3., a + X * 3., "r");
        c.skin(b - X * 3., b + X * 3., end, "s");
        c.line(a + X * 3., b + X * 3., 1., 't');
        c.line(b + X * 3., end, 1., 'k');
        c.line(b - X * 3., end, 1., 'i');
        for s in [-1., 1.] {
            c.line(b + Y * 5., b + X * 2. * s, 1., 'l');
            c.line(b + X * 2. * s, b - Y * 4., 1., 'k');
        }
    }
}

fn arm(c: &mut Clay, root: V, goal: V, near: bool, cast: f32) -> V {
    let (elbow, hand) = joint(
        root,
        goal,
        16.,
        17.,
        V(-1., -1., if near { 1. } else { -1. }),
    );
    c.limb(root, elbow, 4.6, 3., "aabcd");
    c.limb(elbow, hand, 3., 2., "aijk");
    let ridge = elbow.to(hand, 0.25) + Z * 3.;
    c.skin(elbow - X * 4. + Z * 3., ridge + Y * 4., hand + Z * 2., "jk");
    c.line(ridge + Y * 4., hand + Z * 2., 1., 'l');
    for i in 0..3 {
        let p = elbow.to(hand, 0.61 + 0.12 * i as f32);
        c.limb(p, p + Y, 3., 2.5, "aijkl");
    }
    // Overlapping pointed lames. Longest blade sweeps back over the cloak.
    let side = if near { -1. } else { 1. };
    for i in 0..3 {
        let f = i as f32;
        let a = root + V(-side * 6., 1. - f * 3., 7. - f);
        let crest = a + V(6. * side, 3. - f, 0.);
        let tip = crest
            + V(
                side * (if near { 14. } else { 11. } - f * 2.),
                5. - f * 4.,
                0.,
            );
        let low = a + V(7. * side, -4., 0.);
        c.skin(a, crest, low, "jk");
        c.skin(crest, low, tip, "ij");
        c.line(a, crest, 0.6, 'm');
        c.line(crest, tip, 0.6, 'l');
        c.line(crest - Y * 2., tip, 0.8, 'j');
        c.line(crest - Y * 2., low, 0.8, 'k');
        c.line(tip, low, 0.6, 'k');
        c.line(low, a, 0.6, 'i');
        c.dot(crest + Z, 'n');
        c.dot(crest - Y * 3. + Z, 'l');
    }
    c.limb(hand, hand + X, 3., 2.8, "ijklm");
    if near {
        for i in -1..=1 {
            let p = hand + X * (2. * i as f32) + Z * 3.;
            c.line(p + Y, p - Y * 2., 1., 'k');
            c.dot(p + Y + Z * 2., 'm');
        }
        hand
    } else {
        for i in -1..=2 {
            let d = X.pitch(-62. + cast * 96. + i as f32 * 19.);
            let mid = hand + d * 5.;
            let tip = mid + d.pitch(-50.) * (2. + cast);
            c.line(hand, mid, 3., 'l');
            c.line(mid, tip, 3., 'k');
            c.dot(mid + Z * 4., 'n');
        }
        hand + X * 7. + Y * 5.
    }
}

fn draw(c: &mut Clay, clip: &str, p: f32, awakened: bool) -> (V, V, V, V) {
    // Held spells have their own cycle. The hands stay extended as
    // the cloth, shoulders and crown carry on through the end pose.
    let hold = clip.ends_with("_hold");
    let clip = clip.strip_suffix("_hold").unwrap_or(clip);
    let wave = (TAU * p).sin();
    let run = clip == "run";
    let open = if !awakened {
        0.
    } else if clip == "rend" {
        ease(0.28, 0.78, p)
    } else {
        1.
    };
    let t = ease(0., 1., p);
    let mut lean = 0.;
    let mut drop = 0.;
    let mut tilt = -6.;
    let mut cast = 0.;
    let rest = V(-5. + if run { wave * 7. } else { 0. }, 27. + wave, 13.);
    let mut fist = rest;
    let mut palm = V(17., 32. - wave * 2., -7.);
    match clip {
        "raise" => {
            let f = ease(0., 0.68, p);
            fist = rest.to(V(1. + wave * 5., 78., 14.), f);
            lean = -4. * f;
            tilt += 12. * f;
        }
        "slam" | "buried" => {
            let f = if clip == "slam" {
                ease(0., 0.76, p)
            } else {
                1. - ease(0.55, 1., p)
            };
            lean = 13. * f;
            drop = 10. * f;
            tilt -= 11. * f;
            fist = if clip == "slam" {
                V(1., 78., 14.).to(V(32., 24., 12.), f) + X * (p * TAU * 0.5).sin() * 18.
            } else {
                rest.to(V(32., 24., 12.), f)
            };
        }
        "wind" => {
            lean = -4. * t;
            fist = rest.to(V(-33., 44., 12.), t);
        }
        "sweep" => {
            let f = ease(0., 0.63, p);
            lean = -4. + f * 14.;
            drop = f * 6.;
            fist = V(-33., 44., 12.).to(V(34., 40., 13.), f) - Y * (f * TAU * 0.5).sin() * 14.;
        }
        "summon" | "reach" => {
            cast = if hold { 1. } else { ease(0., 0.78, p) };
            let high = clip == "summon";
            lean = if high { -4. } else { 4. } * cast;
            fist = rest.to(V(-17., 31., 10.), cast);
            palm = palm.to(
                if high {
                    V(27., 76., -4.)
                } else {
                    V(40., 53., -5.)
                },
                cast,
            );
            tilt += if high { 17. } else { 4. } * cast;
        }
        "hurt" => {
            let f = ease(0., 0.18, p) - ease(0.52, 1., p);
            lean = -10. * f;
            drop = 7. * f;
            tilt += 21. * f;
        }
        "rend" => {
            let bow = ease(0., 0.24, p) - ease(0.24, 0.55, p);
            cast = ease(0.26, 0.54, p) - ease(0.72, 1., p);
            lean = bow * 9. - cast * 4.;
            drop = bow * 9.;
            tilt += cast * 24. - bow * 18.;
            palm = palm.to(V(36., 68., -4.), cast);
            fist = rest.to(V(-35., 57., 12.), cast);
        }
        _ => {}
    }
    let lift = open * (3. + wave);
    let waist = V(lean * 0.28, 36. + lift - drop * 0.6, 0.);
    let chest = V(lean, 53. + lift - drop + wave, 0.);
    robes(c, waist, p, run, open);
    // The throat bends forward as he bears down. Its dark band breaks
    // the silver outline between the cheek plates and the gorget.
    let nod = (TAU * (p - 0.12)).sin();
    let head = chest
        + V(
            4. + lean * 0.24 - tilt * 0.07,
            24. + nod * 0.7 - lean.abs() * 0.14,
            5.,
        );
    let nape = head + V(-3., -9., -6.).pitch(tilt);
    c.limb(chest + Y * 4., nape, 4.6, 3.5, "aaab");
    c.line(chest + V(-5., 4., 3.), nape - X * 3., 1., 'd');
    c.limb(waist, chest - Y * 2., 5.5, 8.5, "abbcd");
    // A strip of mail under the jaw and a rolled lip on the collar.
    for i in 0..3 {
        let a = chest.to(nape, 0.38 + i as f32 * 0.15) + Z * 6.;
        c.line(a - X * 3., a + X, 0., 'c');
        c.dot(a - X * (i % 2) as f32 + Z, 'd');
    }
    for side in [-1., 1.] {
        let pin = chest + V(2. + side * 10., 2., 13.);
        let collar = chest + V(side * 6., 6., 12.);
        let throat = chest + V(2., 1., 12.);
        c.skin(collar, pin, throat, "j");
        c.line(collar, throat, 1., 'l');
        c.line(collar - Y * 2., throat - Y * 2., 2., 'i');
        c.line(collar, pin, 1., 'k');
        // Curved, overlapping ribs taper towards the belt. Leave a
        // dark interval between each successive plate.
        for i in 0..3 {
            let f = i as f32;
            let a = chest + V(2., -6. - f * 4., 10.);
            let b = a + V(side * (8.5 - f * 1.3), 4., 0.);
            let mid = a.to(b, 0.62) - Y;
            c.skin(a, b, mid - Y * 2., "j");
            c.line(a, mid, 1., if open > 0.5 { 'x' } else { 'k' });
            c.line(mid, b, 1., 'l');
        }
        let brooch = chest + V(2., -5., 15.);
        let mid = pin.to(brooch, 0.5) - Y * 1.5;
        c.line(pin, mid, 1., 'k');
        c.line(mid, brooch, 1., 'k');
        for i in 0..3 {
            let u = i as f32 / 3.;
            c.dot(pin.to(mid, u) + Z * 2., 'm');
            c.dot(mid.to(brooch, u) + Z * 2., 'm');
        }
    }
    // Drops of silver from the collar and the ends of the pauldrons.
    for (x, length) in [(-17., 8.), (-15., 11.), (-12., 6.), (12., 7.), (15., 5.)] {
        let start = chest + V(x, 1., 17.);
        let end = start + V(wave - 1., -length, 0.);
        c.line(start, end, 0., 'j');
        for n in 0..4 {
            c.dot(start.to(end, n as f32 / 4.) + Z, 'l');
        }
        c.line(end, end - Y * 2., 1., 'm');
    }
    // Cinched waist beneath the last rib.
    let belt = waist + V(1., 0., 10.);
    c.line(belt - X * 7., belt + X * 6., 1., 'j');
    c.line(belt - X * 6. + Y, belt + X * 6. + Y, 1., 'k');
    c.limb(belt + X * 2., belt + X * 2. + Y, 1.5, 1.5, "jklm");
    let pendant = chest + V(2., -5., 17.);
    c.limb(pendant, pendant - Y * 4., 2., 0.5, "jklm");
    c.line(
        pendant,
        pendant - Y * 2.,
        3.,
        if open > 0.5 { 'y' } else { 'u' },
    );
    let hand = arm(c, chest + V(-9., 0., 7.), fist + Y * lift, true, 0.);
    let spell = arm(c, chest + V(9., 0., -8.), palm + Y * lift, false, cast);
    let pitch = tilt + 2. * nod;
    diadem(c, head, pitch, open, wave);
    let cowl = head + V(3., -12., 0.).pitch(pitch);
    (hand, spell, chest, cowl)
}

pub fn prepare(name: &str, file: &mut crate::ArtFile) {
    if name != "empty_crown" {
        return;
    }
    for (clip, n, secs, looping) in [
        ("idle", 24, 2.2, true),
        ("run", 28, 0.78, true),
        ("raise", 24, 1., false),
        ("slam", 12, 0.36, false),
        ("buried", 18, 0.9, false),
        ("wind", 14, 0.55, false),
        ("sweep", 16, 0.6, false),
        ("reach", 18, 0.85, false),
        ("reach_hold", 36, 1.8, true),
        ("summon_hold", 36, 1.8, true),
        ("hurt", 16, 1.3, false),
        ("rend", 30, 1.25, false),
        ("summon", 30, 1.45, false),
    ] {
        for opened in [false, true] {
            if !opened && matches!(clip, "rend" | "summon" | "summon_hold") {
                continue;
            }
            let key = if opened {
                format!("bare_{clip}")
            } else {
                clip.into()
            };
            let mut frames = Vec::new();
            for i in 0..n {
                let id = format!("{key}_{i:02}");
                let mut c = Clay::new(file.size, file.feet);
                let p = i as f32 / if looping { n } else { n - 1 } as f32;
                let (hand, palm, chest, cowl) = draw(&mut c, clip, p, opened);
                for (name, anchor) in [
                    ("chain", hand),
                    ("palm", palm),
                    ("mantle", chest),
                    ("cowl", cowl),
                ] {
                    file.anchors
                        .entry(name.into())
                        .or_default()
                        .insert(id.clone(), c.at(anchor));
                }
                file.frames.insert(id.clone(), c.rows());
                frames.push(id);
            }
            file.clips.insert(
                key,
                crate::Clip {
                    frames,
                    fps: n as f32 / secs,
                    looping,
                },
            );
        }
    }
    for alias in ["fall", "jump"] {
        file.clips.insert(alias.into(), file.clips["idle"].clone());
    }
}

#[test]
fn crown_and_hands_fit_every_pose() {
    let mut file = crate::parse(include_str!("../../../../assets/art/empty_crown.ron")).unwrap();
    prepare("empty_crown", &mut file);
    for (id, rows) in &file.frames {
        assert!(
            rows.iter().all(|r| r.starts_with('.') && r.ends_with('.'))
                && rows[0].trim_matches('.').is_empty()
                && rows.last().unwrap().trim_matches('.').is_empty(),
            "{id}"
        );
        assert_eq!(
            rows.iter()
                .map(|row| row.matches('g').count())
                .sum::<usize>(),
            2,
            "{id}"
        );
        if !id.starts_with("bare_rend_") {
            assert_eq!(
                rows.iter().any(|r| r.contains('w')),
                id.starts_with("bare_"),
                "{id}"
            );
        }
        assert_crown_attached(id, rows);
        for key in ["chain", "palm", "mantle", "cowl"] {
            let (x, y) = file.anchors[key][id];
            assert!((0..112).contains(&x) && (0..112).contains(&y), "{id} {key}");
        }
    }
    for key in ["reach", "bare_reach", "bare_summon"] {
        let held = &file.clips[&format!("{key}_hold")];
        assert!(held.looping);
        let end = file.clips[key].frames.last().unwrap();
        let start = &held.frames[0];
        for anchor in ["chain", "palm", "mantle", "cowl"] {
            assert_eq!(
                file.anchors[anchor][end], file.anchors[anchor][start],
                "{key} {anchor}"
            );
        }
        assert_ne!(
            file.frames[start][74..],
            file.frames[&held.frames[9]][74..],
            "{key} hem"
        );
    }
    crate::compile(&file).unwrap();
}

/// Walk the actual sprite from the cowl to the steel highlights.
#[cfg(test)]
fn assert_crown_attached(id: &str, rows: &[String]) {
    let width = rows[0].len();
    let pixels: Vec<_> = rows.iter().flat_map(|row| row.bytes()).collect();
    let mut seen = vec![false; pixels.len()];
    let mut todo = vec![pixels.iter().position(|&p| p == b'g').unwrap()];
    // The frame test above guarantees an empty one-pixel border.
    while let Some(i) = todo.pop() {
        if seen[i] || pixels[i] == b'.' {
            continue;
        }
        seen[i] = true;
        for mid in [i - width, i, i + width] {
            todo.extend([mid - 1, mid, mid + 1]);
        }
    }
    for (i, &p) in pixels.iter().enumerate() {
        if p == b'n' {
            assert!(
                seen[i],
                "{id}: detached steel at ({}, {})",
                i % width,
                i / width
            );
        }
    }
}

#[test]
fn spike_roots_stay_inside_the_temples() {
    // A tine can touch its neighbour higher up while its foot floats
    // beside the hood. Inspect the lower band in head-local coordinates.
    for degrees in -28..=24 {
        let tilt = degrees as f32;
        for step in 0..=10 {
            let mut c = Clay::new((64, 64), (32., 32.));
            diadem(&mut c, V(0., 0., 0.), tilt, step as f32 / 10., 0.);
            for (i, pixel) in c.ink.iter().enumerate() {
                if !matches!(pixel, 'i' | 'j' | 'k' | 'l' | 'm' | 'n') {
                    continue;
                }
                let p = V((i % 64) as f32 - 31.5, 31.5 - (i / 64) as f32, 0.).pitch(-tilt);
                if (-5.0..-2.5).contains(&p.1) {
                    // Temples are 6.3 pixels from centre, plus rounding.
                    assert!(
                        (p.0 - 2.).abs() <= 7.5,
                        "root outside hood at {p:?}, tilt {tilt}, phase {step}"
                    );
                }
            }
        }
    }
}
