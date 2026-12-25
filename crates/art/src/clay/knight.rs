//! Shared suit of plate. Joint targets are in cells relative to the soles.
//! Bake the end of the handle alongside the sprite so the chain always
//! follows the actual frame, even during hitstop and a change of facing.
use super::{Clay, V, ease, joint, stride};
use std::f32::consts::TAU;

const STEEL: &str = "abbccddeef";
const DARK: &str = "aabbccd";
const GOLD: &str = "hijjl";
const X: V = V(1., 0., 0.);
const Y: V = V(0., 1., 0.);
const Z: V = V(0., 0., 1.);
#[derive(Clone, Copy)]
struct Pose {
    drop: f32,
    bow: f32,
    look: f32,
    fist: V,
    other: V,
    shaft: f32,
    seat: f32,
    kneel: f32,
    walk: f32,
    phase: f32,
}
fn pose(clip: &str, p: f32) -> Pose {
    let w = (p * TAU).sin();
    let mut a = Pose {
        drop: 0.4 * w,
        bow: 9.,
        look: -9. + 2. * w,
        fist: V(5., 27. + w * 0.6, 7.),
        other: V(12., 28., -6.),
        shaft: -40.,
        seat: 0.,
        kneel: 0.,
        walk: 0.,
        phase: p,
    };
    let mut aim = |s: f32, d: f32, b: f32, l: f32, f: V, g: V, h: f32| {
        a.drop += (d - a.drop) * s;
        a.bow += (b - a.bow) * s;
        a.look += (l - a.look) * s;
        a.fist = a.fist.to(f, s);
        a.other = a.other.to(g, s);
        a.shaft += (h - a.shaft) * s;
    };
    match clip {
        "sit" | "watch" | "rise" | "empty" => {
            let t = if clip == "rise" { 1. - ease(0.18, 0.92, p) } else { 1. };
            let lift = if clip == "watch" {
                ease(0., 0.8, p)
            } else if clip == "rise" {
                1.
            } else {
                0.
            };
            aim(t, 12., 22., -32. + 32. * lift, V(18., 24., 5.), V(17., 28., 1.), -81.);
            a.seat = t;
            if clip == "rise" {
                a.bow += 16. * (p * std::f32::consts::PI * 1.6).sin();
            }
        }
        "yield" => {
            aim(1., 15., 28., -33., V(15., 6., 6.), V(18., 18., -3.), -9.);
            a.kneel = 1.;
        }
        "brace" | "skid" | "rush" => {
            let s = match clip {
                "brace" => ease(0., 0.73, p),
                "skid" => 1. - ease(0.34, 1., p),
                _ => 1.,
            };
            aim(s, 12., 53., -16., V(-9., 17., 7.), V(24., 11., -3.), -147.);
            if clip == "rush" {
                a.walk = 1.32;
                a.drop += 1.7 * (p * TAU * 2.).cos();
                a.bow += 4. * w;
                a.other = V(27., 30., -3.);
            } else {
                a.seat = -0.26 * s;
                if clip == "skid" {
                    a.bow -= 39. * s;
                }
            }
        }
        "mill" => {
            aim(
                1.,
                3.,
                14.,
                -6.,
                V(17. + 10. * (TAU * p).cos(), 37. - 13. * w, 8.),
                V(10., 34., -4.),
                -p * 360.,
            );
            a.walk = 1.;
            a.bow += 9. * w;
        }
        "summon" => {
            aim(ease(0., 0.6, p), -2., -9., 15., V(-5., 37., 7.), V(22., 61., -5.), -121.);
        }
        "rend" => {
            aim((p * std::f32::consts::PI).sin(), 3., -24., 27., V(-12., 36., 7.), V(21., 50., -6.), -110.);
        }
        "run" | "guard" => {
            let guard = clip != "run";
            if guard {
                aim(1., 4., 18., -11., V(15., 49., 8.), V(19., 44., 3.), -65.);
            }
            a.drop += 1.6 * (2. * TAU * p).cos();
            a.walk = 1.;
            a.fist.0 += if guard { 1. } else { 5. } * w;
            a.other.0 -= 3. * w;
        }
        "raise" | "slam" | "buried" => {
            let t = if clip == "raise" { ease(0., 0.6, p) } else { 1. };
            aim(t, 1., -12., 7., V(6. + 4. * w, 65., 7.), V(7., 59., 2.), 66. + 16. * w);
            if clip != "raise" {
                aim(
                    if clip == "slam" { ease(0., 0.92, p) } else { 1. - ease(0.62, 1., p) },
                    6.,
                    43.,
                    -25.,
                    V(24., 20., 7.),
                    V(21., 24., 2.),
                    -30.,
                );
            }
        }
        "wind" | "high_wind" | "sweep" | "high" => {
            let high = clip.starts_with("high");
            let prep = clip.ends_with("wind");
            let y = if high { 41. } else { 23. };
            aim(
                if prep { ease(0., 0.8, p) } else { 1. },
                4.,
                -10.,
                2.,
                V(-17., y, 7.),
                V(9., 39., -4.),
                if high { 144. } else { -132. },
            );
            if !prep {
                aim(
                    ease(0., 0.76, p),
                    5.,
                    32.,
                    -12.,
                    V(26., y, 7.),
                    V(19., y + 3., 1.),
                    if high { 0. } else { -22. },
                );
            }
        }
        "throw" | "reach" | "fist" => {
            let s = if clip == "throw" { 1. } else { ease(0., 0.68, p) };
            aim(s, 3., 18., -3., V(7., 32., 6.), V(33., 44., -4.), -24.);
            if clip == "throw" {
                aim(ease(0., 0.4, p), 4., 29., -6., V(33., 31., 7.), V(26., 33., 3.), -7.);
            }
            if clip == "fist" {
                aim(ease(0.46, 0.71, p), 5., 37., -12., V(13., 24., 5.), V(35., 27., 2.), -45.);
            }
        }
        "crack" => aim((p * std::f32::consts::PI).sin(), 7., 23., -26., V(4., 18., 7.), V(14., 49., 1.), -52.),
        "hurt" => aim(1. - ease(0.45, 1., p), 8., 39., -32., V(12., 12., 7.), V(20., 22., -4.), -33.),
        _ => {}
    }
    a
}

fn draw(c: &mut Clay, p: Pose, guard: bool, bare: bool, empty: bool) -> V {
    let floor = Y * (-32.);
    let hollow = !guard && bare;
    let drift = if hollow { 3. + 1.2 * (p.phase * TAU).sin() } else { 0. };
    let hip = floor + Y * (31. - p.drop) - X * (7. * p.seat);
    let chest = hip + Y.pitch(-p.bow) * (17. + drift);
    let bone = |c: &mut Clay, a: V, b: V, r: f32, near: bool| {
        let steel = if near { STEEL } else { DARK };
        c.limb(a, b, r, r * 0.68, steel);
        for f in [0.12, 0.23, 0.86] {
            let at = a.to(b, f);
            c.limb(at, at, r * (1.09 - 0.31 * f), r, if near && f == 0.86 { GOLD } else { steel });
        }
        c.line(a.to(b, 0.29) + X * 1.2, a.to(b, 0.76) + X * 0.8, r * 0.89, if near { 'e' } else { 'c' });
    };
    for s in [-1., 1.] {
        let near = s > 0.;
        let (dx, dy) = stride(p.phase + if near { 0. } else { 0.5 }, 0.59, 10., 5.);
        let foot = floor
            + V(
                -6. * s * (1. - p.walk) + dx * p.walk + 10. * p.seat + if near { -13. } else { 8. } * p.kneel,
                3. + dy * p.walk,
                4. * s,
            );
        let top = hip + Z * 4. * s;
        let (knee, ankle) = joint(top, foot, 15., 15., if near && p.kneel > 0. { V(0.7, -1., 0.) } else { X });
        bone(c, top, knee, 4.1, near);
        bone(c, knee, ankle, 3.5, near);
        c.limb(knee, knee + X * 2., 4.2, 3., if near { STEEL } else { DARK });
        c.limb(ankle - X, ankle + X * 6. - Y, 2.9, 1.9, if near { STEEL } else { DARK });
        c.line(ankle - X * 3. - Y * 2.5, ankle + X * 7. - Y * 2.5, 2., 'a');
    }
    // Flared skirt of overlapping lames and a split tabard.
    c.limb(hip, chest, 6., 9., STEEL);
    for i in 0..4 {
        let a = hip + Y * (3. - i as f32 * 2.3);
        c.limb(a - X * 4., a + X * 5., 4. + i as f32 * 0.45, 4., DARK);
        c.line(a + V(-7., -1., 6.), a + V(6., -2., 6.), 0., 'd');
    }
    let tail = hip + V(3. - p.walk * 5., -17. + p.seat * 8. + p.kneel * 6., 6.);
    c.skin(hip + V(-3., 1., 6.), hip + V(7., 1., 7.), tail + X * 3., "nno");
    c.skin(hip + V(-3., 1., 6.), tail - X * 5. + Y * 3., tail + X * 3., "mno");
    c.line(tail - X * 4. + Y * 4., tail + X * 3. + Y, 2., 'i');
    c.limb(hip - X * 5. + Z * 6., hip + X * 6. + Z * 6., 1.7, 1.7, "hhi");
    c.limb(hip + V(4., 0., 8.), hip + V(7., 0., 8.), 1.6, 1.6, GOLD);
    // Faceted breastplate.
    for i in 0..3 {
        let a = hip.to(chest, 0.3 + i as f32 * 0.23);
        c.limb(a - X * 2., a + X * 4., 5. + i as f32, 5. + i as f32, STEEL);
        c.line(a + V(-4., 0., 7.), a + V(6., -2., 7.), 0.5, 'c');
    }
    c.limb(chest - Y, chest + Y * 4., 8., 6.8, DARK);
    let h = chest + V(2., 10., 0.);
    let head = |x: f32, y: f32, z: f32| h + V(x, y, z).pitch(p.look);
    if guard {
        if bare {
            c.limb(h + Y * 2., h + X * 2. - Y * 2., 5.8, 4.8, "qqrrst");
            c.limb(head(3., -1., 0.), head(4., -5., 0.), 3.7, 2.7, "qrrst");
            c.limb(head(2., 1., 4.), head(5., 0., 4.), 1.7, 1.6, "vvq");
            c.dot(head(4., 0., 6.), 'k');
            c.line(head(3., -3., 4.), head(6., -3., 4.), 0., 'q');
            for i in 0..4 {
                c.limb(head(-4. + i as f32, 4., 2.), head(-6. + i as f32, -6., 4.), 1.7, 0.5, DARK);
            }
        } else {
            // Great helm, rolled rim, projecting bevor, narrow sight and breaths.
            c.limb(head(-1., 3., 0.), head(1., -2., 0.), 6.8, 6.2, STEEL);
            c.limb(head(-3., 1., 0.), head(6., 1., 0.), 5.1, 4.8, STEEL);
            for i in -4..=8 {
                let x = i as f32;
                let high = if i < 0 { 2. } else { 1. };
                c.line(
                    head(x, high, 7.),
                    head(x, -5. + x * 0.08, 7.),
                    0.,
                    if i < 0 {
                        'c'
                    } else if i < 6 {
                        'd'
                    } else {
                        'e'
                    },
                );
            }
            for (y, ch) in [(3., 'f'), (2., 'i'), (1., 'v'), (0., 'a'), (-5., 'b'), (-6., 'j')] {
                c.line(head(-4., y + 0.8, 8.), head(9., y, 8.), 0.1, ch);
            }
            for i in [1., 3., 5., 7.] {
                c.line(head(i, -2., 8.), head(i, -4., 8.), 1., 'a');
            }
            c.dot(head(-3., 1., 9.), 'l');
            if !empty {
                c.dot(head(6., 1., 9.), 'k');
            }
            c.line(head(7., 2., 9.), head(8., -5., 9.), 0., 'f');
            c.line(head(-3., 8., 3.), head(4., 6., 5.), 0.4, 'e');
        }
    } else if hollow {
        // Empty gorget. The broken crown hangs over open air.
        let throat = chest + V(0., 4., 8.);
        c.limb(throat - X * 6., throat + X * 7., 3., 2.5, STEEL);
        c.limb(throat - X * 4. + Y + Z * 3., throat + X * 6. + Y + Z * 3., 2., 1.8, "v");
        for side in [-1., 1.] {
            let tip = h + V(side * 8., 3. + drift, 1.);
            c.limb(tip, tip + V(side * 3., 5., 0.), 1.9, 0.5, STEEL);
            c.line(tip, tip - X * side * 3., 1., 'k');
            let seam = hip.to(chest, 0.56) + V(4. * side, 0., 10.);
            c.line(seam, seam + V(-3. * side, -4., 0.), 0.7, 'k');
        }
        c.limb(hip.to(chest, 0.43) + Z * 11., hip.to(chest, 0.69) + Z * 11., 2.3, 1.6, "v");
    } else {
        c.limb(h - Y * 3., h + Y * 4., 8., 6., DARK);
        c.limb(h + V(4., 3., 5.), h + V(4., -3., 5.), 4.6, 4.4, "v");
        for side in [-1., 1.] {
            let horn = h + V(5. * side, 4., 0.);
            c.limb(horn, horn + V(5. * side, 8., 0.), 2.6, 1.5, STEEL);
            c.limb(horn + V(5. * side, 8., 0.), horn + V(2. * side, 15., 0.), 1.5, 0.3, STEEL);
            c.line(head(4. + side * 2., 1., 10.), head(4. + side * 2., -1., 10.), 0., 'k');
        }
    }
    let mut end = V::default();
    for s in [-1., 1.] {
        let near = s > 0.;
        let shoulder = chest + V(-3.8 * s, 0., 7. * s);
        let target = if near { p.fist } else { p.other };
        let (elbow, hand) = joint(shoulder, floor + target, 14., 15., V(-1., -0.5, s * 0.36));
        if hollow {
            bone(c, shoulder, shoulder.to(elbow, 0.58), 4.4, near);
            bone(c, elbow.to(hand, 0.32), hand, 3.7, near);
            c.dot(elbow + Z * 4., 'k');
        } else {
            bone(c, shoulder, elbow, 4.4, near);
            bone(c, elbow, hand, 3.7, near);
        }
        c.limb(elbow - X * 1.5, elbow, 3.4, 4.2, if near { STEEL } else { DARK });
        for i in 0..3 {
            let at = shoulder + V(-1., 3. - i as f32 * 3.5, 1.);
            c.limb(at - X * 3., at + X * 2., 6.9 - i as f32, 6. - i as f32, if near { STEEL } else { DARK });
            c.line(at + V(-8., -0.5, 6.), at + V(5., -1.8, 6.), 1., if near && i == 0 { 'j' } else { 'c' });
        }
        if near {
            for i in 0..4 {
                let x = -7. + i as f32 * 3.;
                c.line(shoulder + V(x + 3., 8., 6.), shoulder + V(x, 2., 8.), 0.8, if i == 0 { 'j' } else { 'e' });
                c.dot(shoulder + V(x, 0., 8.), 'l');
            }
            let dir = X.pitch(p.shaft);
            end = hand + dir * 12.;
            if !empty {
                c.limb(hand - dir * 6., end, 1.65, 1.35, "hij");
                c.limb(end, end, 2.1, 2.1, GOLD);
                c.limb(hand - dir * 6., hand - dir * 6., 2.1, 2.1, STEEL);
            }
        }
        c.limb(hand, hand + Z * 2., 3.6, 3.2, if near { STEEL } else { DARK });
        for i in 0..3 {
            c.line(hand + V(i as f32 * 1.5 - 1., 1., 5.), hand + V(i as f32 * 1.5 - 1., -1., 5.), 0., 'c');
        }
    }
    if guard {
        let rose = chest + V(5., -1., 11.);
        for dx in [-1., 1.] {
            c.limb(rose, rose + V(dx * 3., -9. + dx, 0.), 1., 0.65, "rst");
        }
        c.limb(rose, rose, 3., 3., "rrstu");
        c.dot(rose + Z * 4., 's');
        c.dot(rose + V(1., 1., 4.), 'u');
    }
    end
}

pub fn prepare(name: &str, file: &mut crate::ArtFile) {
    if !matches!(name, "guard_captain" | "dread_knight") {
        return;
    }
    let captain = name == "guard_captain";
    let mut clips = vec![
        ("idle", 16, 2.2, true),
        ("run", 28, 0.78, true),
        ("raise", 24, 1., false),
        ("slam", 12, 0.36, false),
        ("buried", 18, 0.9, false),
        ("wind", 14, 0.55, false),
        ("sweep", 16, 0.6, false),
        ("reach", 18, 0.85, false),
        ("hurt", 16, 1.3, false),
    ];
    if captain {
        clips.extend([
            ("sit", 16, 3., true),
            ("watch", 14, 0.6, false),
            ("rise", 42, 1.85, false),
            ("empty", 1, 1., false),
            ("yield", 12, 2., true),
            ("guard", 22, 0.76, true),
            ("rush", 12, 0.22, true),
            ("brace", 18, 0.62, false),
            ("skid", 14, 0.56, false),
            ("mill", 24, 0.74, true),
            ("high_wind", 18, 0.72, false),
            ("high", 16, 0.6, false),
            ("throw", 15, 0.5, false),
            ("fist", 15, 0.55, false),
            ("crack", 24, 1.2, false),
        ]);
    }
    if !captain {
        clips.extend([("rend", 26, 1.25, false), ("summon", 24, 1.4, false)]);
    }
    for (clip, n, secs, looping) in clips {
        for bare in [false, true] {
            if bare && matches!(clip, "sit" | "rise" | "watch" | "empty") {
                continue;
            }
            let key = if bare { format!("bare_{clip}") } else { clip.into() };
            let mut frames = Vec::new();
            for i in 0..n {
                let mut clay = Clay::new(file.size, (file.feet.0, file.feet.1 - 32.));
                let p = i as f32 / if looping { n } else { (n - 1).max(1) } as f32;
                let end = draw(&mut clay, pose(clip, p), captain, bare, clip == "empty");
                let id = format!("{key}_{i:02}");
                file.anchors.entry("chain".into()).or_default().insert(id.clone(), clay.at(end));
                file.frames.insert(id.clone(), clay.rows());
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
    let used: std::collections::HashSet<char> = file.frames.values().flatten().flat_map(|row| row.chars()).collect();
    file.palette.retain(|ch, _| used.contains(ch));
    for alias in ["fall", "jump"] {
        file.clips.insert(alias.into(), file.clips["idle"].clone());
    }
}

#[test]
fn fits() {
    for s in ["guard_captain", "dread_knight"] {
        let mut file = crate::parse(include_str!("../../../../assets/art/dread_knight.ron")).unwrap();
        prepare(s, &mut file);
        for (name, rows) in &file.frames {
            assert!(
                rows.iter().all(|r| r.starts_with('.') && r.ends_with('.'))
                    && rows[0].trim_matches('.').is_empty()
                    && rows.last().unwrap().trim_matches('.').is_empty(),
                "{s}: {name}"
            );
            assert!(file.anchors["chain"].contains_key(name));
        }
        crate::compile(&file).unwrap();
    }
}
