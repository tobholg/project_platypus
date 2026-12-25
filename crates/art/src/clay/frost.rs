//! A drowned prisoner. The jaw moves independently of the skull. Every
//! pose supplies the simulation with the mouth, both irons and the shroud.
use super::{Clay, V, ease, joint};
use std::f32::consts::TAU;

const X: V = V(1., 0., 0.);
const Y: V = V(0., 1., 0.);
const Z: V = V(0., 0., 1.);

fn skull(c: &mut Clay, head: V, gape: f32, awake: bool, glow: f32) -> V {
    // Keep the pixels in each socket together even at a fractional pose.
    let at = |x, y| head + V(x, y, 20.);
    let jaw = (gape * 5.).round();
    // Veil hanging off the back of the skull, down the shoulder.
    let root = at(-5., 4.) - Z * 12.;
    let hem = root + V(-4. - gape * 2., -18., -3.);
    c.skin(root, hem, root + V(6., -11., 0.), "cdeff");
    c.line(root, hem, 0.5, 'g');
    c.line(root - X, hem + V(-3., -4., 0.), 0.3, 'e');
    c.line(root + X, hem + V(3., -3., 0.), 0.9, 'c');
    for (row, s) in [
        "   deffggf   ",
        "  dfghhhgggf ",
        " eghgfeddfghg",
        " fgeeefffefge",
        " egecaacafaae",
        " geedaaacgaab",
        " feeddcdegcce",
        " edcegfdaafg ",
        " cddebeefffd ",
        "   cegehghg  ",
    ]
    .iter()
    .enumerate()
    {
        for (col, ch) in s.chars().enumerate() {
            if ch != ' ' {
                c.dot(at(col as f32 - 6., 6. - row as f32), ch);
            }
        }
    }
    // Black sockets flank the bridge of the nose.
    for x in [0., 4.] {
        for dx in -1..=1 {
            for dy in 0..=1 {
                c.dot(at(x + dx as f32, 1. + dy as f32) + Z, 'a');
            }
        }
        if awake {
            c.dot(at(x, 1.) + Z * 2., 'i');
        }
    }
    let chin = at(2., -5. - jaw);
    c.limb(at(2., -4.) - Z * 3., chin - Z * 3., 2.5, 2.1, "a");
    for x in [1., 3.] {
        c.dot(chin + V(x - 2., 1., 3.), if gape > 0.35 { 'g' } else { 'c' });
    }
    c.line(at(-2., -2.), chin - X * 2., 3., 'd');
    c.line(chin - X * 2., chin + X * 2., 3., 'g');
    c.line(chin + X * 2., chin + V(3., 1., 0.), 3., 'f');
    let mouth = at(3., -4. - jaw * 0.5);
    if glow > 0.45 {
        c.limb(mouth + Z * 4., mouth + Z * 4. - X * 2., 0.6 + glow, 0.7, "klmn");
    }
    mouth
}

fn arm(c: &mut Clay, root: V, dest: V, side: f32, reach: f32, cold: f32) -> V {
    let (el, w) = joint(root, dest, 10.5, 12., V(-1., -0.75, side * 0.45));
    c.limb(root, el, 2.25, 1.25, "bcdefg");
    c.limb(root, root.to(el, 0.49), 3.25, 2.6, "bcdefgh");
    c.limb(el, w, 1.65, 1.15, "bcdefg");
    c.line(el + X + Z, w + X + Z, 0.7, 'e');
    let fore = (w - el).unit();
    let knuckle = V(reach, reach - 1., 0.).unit();
    let palm = w + knuckle * 3.;
    c.limb(w, palm, 1., 1.55, "bcdefg");
    for j in [-1., 0., 1.] {
        let p = palm + V(1. - reach, reach, 0.) * (j * 1.6);
        let end = p + knuckle * (3.2 - j.abs() * 0.9) + X * 0.6;
        c.line(palm, p, 1.3, 'e');
        c.line(p, end, 1.2, if j == 0. { 'h' } else { 'f' });
        c.line(end, end + V(-0.8, -1.5, 0.), 1.4, 'd');
    }
    c.limb(w - fore * 2., w, 2.65, 2.35, "abocde");
    c.dot(w + Z * 2.5, 'q');
    c.line(
        w - X * 1.4 + Z * 2.,
        w - X * 1.4 - Y * 4. + Z * 2.,
        0.4,
        if cold > 0.4 { 'n' } else { 'l' },
    );
    w
}

fn pose(c: &mut Clay, key: &str, t: f32) -> [(&'static str, V); 4] {
    let wave = (TAU * t).sin();
    let phase = |who| if key == who { ease(0., 1., t) } else { 0. };
    let down = match key {
        "idle" => 1.,
        "wake" => 1. - phase("wake"),
        "hurt" => (t * TAU * 0.5).sin(),
        _ => 0.,
    };
    // The hand completes its arc during the last few wind-up frames.
    let throw = if key == "wind" { ease(0.78, 1., t) } else { 0. };
    let lift = if key == "wind" { ease(0., 0.77, t) } else { 0. };
    let exhale = if key == "inhale" { ease(0.82, 1., t) } else { 0. };
    let inhale = phase("inhale") * (1. - exhale);
    let cast = if key == "breathe" { 0.96 + wave * 0.04 } else { exhale };
    let lash = if key == "lash" { 1. } else { throw };
    let grab = phase("reach")
        + if key == "hold" {
            1.
        } else if key == "rake" {
            1. - ease(0., 0.32, t)
        } else {
            0.
        };
    let rake = if key == "rake" {
        (1. - ease(0.32, 1., t)) * ease(0., 0.32, t)
    } else {
        0.
    };
    let cold = inhale + cast;
    let strain = cast + lash + grab + rake;
    let sway = wave * (1. - strain.min(1.) * 0.68) * 0.9;
    let hr = V(-1. + strain * 3. - inhale * 2., 23. + sway * 0.7 + inhale * 2. - down * 2., 0.);
    let hip = V(-2. - sway * 0.7, 12., 0.);
    let head = hr
        + V(
            3. + down * 2. + strain * 2. - inhale * 3. + lift * (1. - throw) * 1.5,
            11. + inhale * 2. - down * 6. - cast * 1.5 + sway * 0.4,
            0.,
        );
    c.limb(hr, head, 2.5, 2.1, "bcdef");
    c.limb(hip, hr, 3., 6.5, "abccd");
    c.limb(
        hr - Y * 7. + Z * 4.,
        hr + Y + Z * 5.,
        2.7,
        4.,
        if cold > 0.65 {
            "klmmn"
        } else if cold > 0.23 {
            "jklm"
        } else {
            "abjk"
        },
    );
    for j in 0..4 {
        let p = hr + V(1., 1. - 2. * j as f32, 10.);
        for side in [-1., 1.] {
            let end = p + V(side * (5. - j as f32 * 0.52), -1.9, 0.);
            c.line(p, end, 1., if j == 0 { 'h' } else { 'f' });
            c.line(end, end - Y, 1., 'd');
        }
    }
    c.line(hr + V(1., 2., 12.), hr + V(1., -4., 12.), 0.3, 'g');
    // Folded shroud over the spine, split almost to the shoulders.
    for side in [-1., 1.] {
        let pin = hr + V(side * 6., 3., 5.);
        let hem = hip + V(side * 7. - sway, -10. + side * 3., 6.);
        c.skin(pin, hip + V(0., 2., 4.), hem, "bcdef");
        c.line(pin, hem, 1.2, 'f');
        c.line(pin - X * side, hem + V(-2. * side, 5., 0.), 1.4, 'd');
        // A frayed edge with a few glassy icicles.
        c.line(pin + Z * 3., pin + V(side * 2., -8., 3.), 0.5, 'l');
        c.dot(pin + V(side * 2., -8., 4.), 'm');
        c.limb(pin, hr + Y * 4., 2.6, 2.1, "cdefgh");
        c.line(pin + Z * 3., pin + V(side * 2., -6., 3.), 0.6, 'g');
    }
    c.limb(hip - Y, hip + Y * 2., 4.9, 4.1, "abcde");
    c.line(hip + V(-5., 2., 6.), hip + V(4., -1., 6.), 0.7, 'f');
    c.line(hip + V(-4., -1., 8.), hip + V(3., 1., 8.), 0.8, 'd');
    c.dot(hip + V(-2., 1., 10.), 'q');
    let mut wrists = [hr; 2];
    for (i, side) in [1., -1.].into_iter().enumerate() {
        let front = i == 0;
        let should = hr + V(-side * 5.5, 2., side * 5.);
        let mut dest = should + V(2. - side * 4. + sway * 2., -21. + sway * side + if front { 0. } else { 3. }, 2.);
        dest = dest.to(should + V(-side * 16., -10., 1.), inhale + cast * 0.65);
        if front {
            dest = dest.to(should + V(-12., 15., 1.), lift);
            dest = dest.to(should + V(22., -4., 2.), lash) + Y * (throw * (1. - throw) * 42.);
        }
        dest = dest.to(should + V(21., -6. + side * 4., 2.), grab);
        dest = dest.to(should + V(19., -12. + side * 4., 2.), rake);
        wrists[i] = arm(c, should, dest, side, (grab + lash + rake).min(1.), lift + cold);
    }
    let mouth = skull(
        c,
        head,
        inhale * 0.62 + cast + grab * 0.4 + rake,
        key != "idle" && (key != "wake" || t > 0.53),
        cold,
    );
    [("wrist_f", wrists[0]), ("wrist_b", wrists[1]), ("mouth", mouth), ("mantle", hip + Y * 4.)]
}

pub fn prepare(name: &str, file: &mut crate::ArtFile) {
    if name != "frost_dead" {
        return;
    }
    for (key, n, secs, looping) in [
        ("idle", 32, 3., true),
        ("wake", 24, 1., false),
        ("watch", 32, 2.2, true),
        ("wind", 18, 0.72, false),
        ("lash", 8, 0.32, true),
        ("reach", 15, 0.52, false),
        ("hold", 10, 0.5, true),
        ("rake", 12, 0.42, false),
        ("inhale", 22, 0.84, false),
        ("breathe", 14, 0.6, true),
        ("hurt", 18, 0.65, false),
    ] {
        let mut frames = vec![];
        for i in 0..n {
            let mut c = Clay::new(file.size, file.feet);
            let t = i as f32 / (if looping { n } else { n - 1 }) as f32;
            let id = format!("{key}_{i:02}");
            for (anchor, p) in pose(&mut c, key, t) {
                file.anchors.entry(anchor.into()).or_default().insert(id.clone(), c.at(p));
            }
            file.frames.insert(id.clone(), c.rows());
            frames.push(id);
        }
        file.clips.insert(
            key.into(),
            crate::Clip {
                frames,
                fps: n as f32 / secs,
                looping,
            },
        );
    }
    for alias in ["fall", "jump"] {
        file.clips.insert(alias.into(), file.clips["idle"].clone());
    }
}

#[test]
fn irons_and_breath_stay_on_the_body() {
    let mut file = crate::parse(include_str!("../../../../assets/art/frost_dead.ron")).unwrap();
    prepare("frost_dead", &mut file);
    for (id, rows) in &file.frames {
        for key in ["wrist_f", "wrist_b", "mouth", "mantle"] {
            let (x, y) = file.anchors[key][id];
            assert!(x > 1 && y > 1 && x < 78 && y < 70, "{id} {key}");
            assert_ne!(rows[y as usize].as_bytes()[x as usize], b'.', "{id} {key}");
        }
    }
    crate::compile(&file).unwrap();
}
