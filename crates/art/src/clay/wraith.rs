//! The wraiths, modelled: prisoners who died in their irons. One body for
//! all of them: starved, a neck too long and bent, arms too long, an iron
//! collar and cuffs, a shirt gone to rags and nothing under it. How each
//! died (`Death`) gives it its head, what's on it and its colours (its art
//! file's palette). Clips are named for what it's at (custom/wraith.rs).

use std::f32::consts::TAU;

use super::{Clay, V, bake, ease, joint};

/// Its rags, its flesh, its irons, what burns in it (dark to light).
const RAGS: &str = "abcdef";
const FLESH: &str = "opqrs";
const IRON: &str = "uvwx";
const GLOW: &str = "klmn";
/// The hood on the hanged one.
const SACK: &str = "ABCDEF";

#[derive(Clone, Copy, PartialEq)]
enum Death {
    /// Hanged in his irons, a sack over his head.
    Chained,
    /// Drowned under the ice: it's on him still.
    Drowned,
}

/// How it holds itself (x ahead of it, z toward you; its hem at 0).
#[derive(Clone, Copy)]
struct Pose {
    /// Leaning ahead (degrees); its head from where it hangs (cells), and
    /// tipped (degrees, up: +).
    lean: f32,
    head: V,
    nod: f32,
    /// Its hands, from its shoulders (the near one, the far), and the way
    /// its fingers point; how spread they are.
    near: V,
    far: V,
    point: V,
    claw: f32,
    jaw: f32,
    /// What's lit in its chest, 0..1 (up from its belly).
    lit: f32,
    /// Its rags: streaming behind it (cells), swaying.
    stream: f32,
    sway: f32,
    rise: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Pose { lean: 8.0, head: V(0.0, 0.0, 0.0), nod: -6.0, near: V(4.0, -19.0, 2.0), far: V(1.0, -20.0, -2.0), point: V(0.25, -1.0, 0.0), claw: 0.2, jaw: 0.1, lit: 0.0, stream: 2.0, sway: 0.0, rise: 0.0 }
    }
}

impl Pose {
    fn to(self, o: Pose, t: f32) -> Pose {
        let f = |a: f32, b: f32| a + (b - a) * t;
        Pose {
            lean: f(self.lean, o.lean),
            head: self.head.to(o.head, t),
            nod: f(self.nod, o.nod),
            near: self.near.to(o.near, t),
            far: self.far.to(o.far, t),
            point: self.point.to(o.point, t),
            claw: f(self.claw, o.claw),
            jaw: f(self.jaw, o.jaw),
            lit: f(self.lit, o.lit),
            stream: f(self.stream, o.stream),
            sway: f(self.sway, o.sway),
            rise: f(self.rise, o.rise),
        }
    }
}

type Anchors = [(&'static str, V); 5];

fn arm(c: &mut Clay, d: Death, shoulder: V, hand: V, side: f32, p: &Pose) -> V {
    let (elbow, wrist) = joint(shoulder, hand, 12.5, 13.0, V(-1.0, -0.5, side * 0.5));
    c.limb(shoulder, elbow, 1.9, 1.3, FLESH);
    c.limb(elbow, wrist, 1.5, 1.0, FLESH);
    // (Its elbow, sharp.)
    c.dot(elbow + V(0.0, 0.0, 2.0), 's');
    // A rag of sleeve.
    c.limb(shoulder, shoulder.to(elbow, 0.4), 2.7, 2.2, RAGS);
    let fall = shoulder.to(elbow, 0.45);
    c.skin(shoulder.to(elbow, 0.2) + V(0.0, 0.0, 1.0), fall + V(1.0, 0.0, 1.0), fall + V(-1.5 - p.stream * 0.4, -6.0, 0.5), RAGS);
    // Its hand: a palm, fingers too long, a thumb.
    let way = p.point.unit();
    let across = V(-way.1, way.0, 0.0);
    let palm = wrist + way * 2.6;
    c.limb(wrist, palm, 1.1, 1.4, FLESH);
    for j in [-1.0f32, 0.0, 1.0] {
        let root = palm + across * (j * 1.2);
        let knuckle = root + way * 2.6 + across * (j * (0.5 + 1.6 * p.claw));
        let tip = knuckle + way * (2.8 - j.abs() * 0.7) - across * (0.9 * p.claw) + across * (j * 0.4);
        c.line(root, knuckle, 1.2, 'r');
        c.line(knuckle, tip, 1.1, if j == 0.0 { 's' } else { 'q' });
    }
    // The cuff, far too big for what's left of its wrist.
    let fore = (wrist - elbow).unit();
    c.limb(wrist - fore * 3.4, wrist - fore * 0.4, 2.5, 2.5, IRON);
    let rim = V(-fore.1, fore.0, 0.0);
    c.line(wrist - fore * 0.4 + rim * 2.0, wrist - fore * 0.4 - rim * 2.0, 2.8, 'x');
    if d == Death::Drowned {
        // Ice grown down its arm, long teeth of it off the elbow.
        c.limb(elbow, elbow.to(wrist, 0.55), 2.1, 1.7, "jklm");
        for (i, l) in [(0.0, 5.0), (0.22, 3.6), (0.44, 2.4)] {
            let at = elbow.to(wrist, i);
            c.line(at, at + V(-0.6, -l, 0.0), 1.6, 'm');
        }
    }
    wrist
}

/// Its head, at `at` (the top of its neck), and where its mouth is. Its
/// face is toward you, half: two eyes.
fn head(c: &mut Clay, d: Death, at: V, p: &Pose) -> V {
    let h = |x: f32, y: f32, z: f32| at + V(x, y, z).yaw(46.0).pitch(p.nod);
    let gape = p.jaw;
    let mouth = h(3.4, -3.2 - gape * 1.8, 0.6);
    // A hole in what covers him: dark, whatever the light.
    let hole = |c: &mut Clay, a: V, b: V, r: f32| c.limb(a, b, r, r, "0");
    match d {
        Death::Chained => {
            // The hood they hanged him in: a long point of it fallen back,
            // drawn down under his chin and roped there, his jaw gone long
            // in it.
            let drop = gape * 4.6;
            c.limb(h(-1.2, 2.6, 0.0), h(0.6, 0.6, 0.0), 4.4, 4.0, SACK);
            c.limb(h(0.6, 0.6, 0.0), h(1.2, -4.4 - drop, 0.0), 4.0, 2.7, SACK);
            c.limb(h(-2.4, 5.2, 0.0), h(-6.4, 9.4, 0.0), 3.2, 2.0, SACK);
            c.limb(h(-6.4, 9.4, 0.0), h(-11.4, 8.4 - p.stream * 0.3, 0.0), 2.0, 1.1, SACK);
            c.limb(h(-11.4, 8.4 - p.stream * 0.3, 0.0), h(-14.6 - p.stream * 0.2, 4.0 + p.sway, 0.0), 1.1, 0.4, SACK);
            c.limb(h(-1.6, -1.0, 0.0), h(-1.8, -6.4, 0.0), 3.4, 2.6, SACK);
            // (Folds pulled from the point, and from the rope.)
            c.line(h(-3.0, 6.6, 1.2), h(1.0, 3.4, 3.6), 1.3, 'B');
            c.line(h(-4.0, 3.0, 2.0), h(-2.6, -4.6, 3.0), 1.3, 'B');
            c.line(h(-1.4, 4.0, 3.4), h(-0.8, -3.0, 4.0), 1.0, 'F');
            c.line(h(-3.8, -5.8, 2.4), h(1.6, -6.4 - drop, 1.6), 2.2, 'w');
            c.line(h(-3.4, -6.6, 2.4), h(1.4, -7.2 - drop, 1.6), 2.0, 'u');
            c.line(h(-2.6, -6.6, 3.4), h(-4.2 - p.stream * 0.3, -14.0, 3.0), 2.4, 'w');
            // Rotted through at his eyes, torn down over his mouth.
            for z in [-2.4, 2.4] {
                hole(c, h(4.0, 1.7, z), h(3.8, 0.9, z), 1.3);
            }
            hole(c, h(4.3, -2.2, 0.3), h(3.6, -3.6 - drop, -0.2), 1.0 + gape * 0.9);
            c.line(h(4.8, -1.6, 0.6), h(4.0, -5.0 - drop, -0.6), 2.0, '0');
            for (y, z) in [(-2.0, 1.4), (-2.2, -1.3), (-3.4 - drop, 1.1), (-3.6 - drop, -1.2)] {
                c.dot(h(4.9, y, z) + V(0.0, 0.0, 3.0), 's');
            }
            // (What's run from his eyes, and dried.)
            c.line(h(4.4, 0.0, 2.4), h(3.8, -3.0, 2.8), 1.6, 'C');
        }
        Death::Drowned => {
            // A skull, the skin shrunk on it, his jaw long and loose.
            c.limb(h(-1.8, 2.4, 0.0), h(0.8, 1.2, 0.0), 4.3, 3.9, "opqrst");
            c.limb(h(0.8, -0.6, 0.0), h(3.0, -1.6, 0.0), 3.0, 2.3, "opqrs");
            for z in [-2.0, 2.0] {
                hole(c, h(4.2, 1.5, z), h(4.2, 0.5, z), 1.5);
            }
            c.dot(h(5.0, -1.0, 0.0) + V(0.0, 0.0, 2.0), '0');
            hole(c, h(4.2, -2.9, 0.0), h(3.4, -3.6 - gape * 4.6, 0.0), 1.9);
            c.limb(h(0.2, -3.6 - gape * 2.4, 0.0), h(3.7, -5.6 - gape * 4.8, 0.0), 1.6, 1.4, "opqrs");
            for z in [-1.5, 0.1, 1.6] {
                c.dot(h(4.8, -2.7, z) + V(0.0, 0.0, 3.0), 't');
                c.dot(h(4.6, -4.4 - gape * 4.6, z * 0.9) + V(0.0, 0.0, 3.0), 's');
            }
            if p.lit > 0.35 {
                c.limb(h(4.6, -3.6 - gape * 1.4, 0.0), h(4.4, -3.8 - gape * 2.4, 0.0), 0.8 + gape * 0.6, 0.8 + gape * 0.5, GLOW);
            }
            // Ice on his crown, in shards, combed back by the current.
            for (x, y, l, k, z) in [(-0.4, 5.2, 5.4, 1.15, 1.0), (-2.8, 5.2, 9.0, 1.3, -0.4), (-4.4, 3.4, 9.6, 1.55, 0.8), (-5.0, 1.2, 6.4, 1.9, -0.4)] {
                let root = h(x, y, z);
                c.limb(root, h(x - l * f32::sin(k), y + l * f32::cos(k), z), 1.7, 0.3, "jklmn");
            }
            // His hair, wet, in strings.
            for (x, l, z) in [(-3.6, 14.0, 2.4), (-5.0, 19.0, 0.6), (-1.8, 9.0, 3.6)] {
                let root = h(x, 1.6, z);
                let mid = root + V(-1.4 - p.stream * 0.35, -l * 0.5, 0.0);
                let end = mid + V(0.8 - p.stream * 0.6 + p.sway, -l * 0.5, 0.0);
                for dx in [0.0, 1.0] {
                    c.line(root + V(dx, 0.0, 0.0), mid + V(dx, 0.0, 0.0), 1.8, if dx > 0.0 { 'c' } else { 'a' });
                }
                c.line(mid, end, 1.8, 'b');
            }
        }
    }
    for z in [-2.1, 2.1] {
        c.dot(h(4.6, 1.1, z) + V(0.0, 0.0, 4.0), 'i');
    }
    mouth
}

fn wraith(c: &mut Clay, d: Death, p: Pose) -> Anchors {
    let hip = V(-3.0, 15.0 + p.rise, 0.0);
    let up = |v: V| hip + v.pitch(-p.lean);
    let chest = up(V(0.0, 14.0, 0.0));
    let nape = up(V(0.6, 18.5, 0.0));
    // His shirt's rags: strips off his hips, longest behind, to nothing.
    for layer in [0.0f32, 1.0] {
        for i in 0..6 {
            let u = i as f32 / 5.0 * 2.0 - 1.0;
            let z = if layer > 0.0 { 3.0 } else { -3.0 };
            let long = [13.0, 19.0, 15.0, 22.0, 17.0, 24.0][(i + layer as usize * 2) % 6];
            let top = hip + V(-u * 3.6, 2.0, z * (1.0 - u.abs() * 0.4));
            let wave = p.sway * (0.8 + 0.4 * (i as f32 * 1.9 + layer).sin());
            let mid = top + V(-u * 1.8 - p.stream * 0.55 + wave * 0.6, -long * 0.5, 0.0);
            let tip = top + V(-u * 2.2 - p.stream * 1.6 + wave * 1.8, -long, 0.0);
            let ramp = if layer > 0.0 { RAGS } else { "abcd" };
            c.skin(top + V(-1.9, 0.0, 0.0), top + V(1.9, 0.0, 0.0), mid + V(-1.5, 0.0, 0.0), ramp);
            c.skin(top + V(1.9, 0.0, 0.0), mid + V(-1.5, 0.0, 0.0), mid + V(1.5, 0.0, 0.0), ramp);
            c.skin(mid + V(-1.5, 0.0, 0.0), mid + V(1.5, 0.0, 0.0), tip, ramp);
            if layer > 0.0 {
                c.line(top + V(1.4, 0.0, 0.6), mid + V(1.0, 0.0, 0.6), 0.4, if i % 2 == 0 { 'e' } else { 'b' });
            }
        }
    }
    // What's left of him: a spine, a cage of ribs over nothing, a shirt
    // open on it.
    c.limb(hip, up(V(-0.6, 8.0, 0.0)), 2.7, 2.2, "abcd");
    c.limb(up(V(-0.8, 8.0, 0.0)), chest, 2.6, 4.4, "abcd");
    c.limb(chest, up(V(0.0, 16.5, 0.0)), 4.4, 3.0, RAGS);
    let hollow = if p.lit > 0.7 { "lmmn" } else if p.lit > 0.35 { "klm" } else if p.lit > 0.08 { "jkl" } else { "0" };
    c.limb(up(V(1.8, 8.5, 2.2)), up(V(1.6, 14.0, 2.6)), 1.7, 2.6, hollow);
    for j in 0..4 {
        let y = 15.2 - j as f32 * 2.0;
        let w = 3.6 - j as f32 * 0.35;
        let (a, m, b) = (up(V(1.6 - w, y + 0.6, 3.0)), up(V(1.8, y - 0.5, 5.6)), up(V(1.8 + w * 0.8, y + 0.3, 3.6)));
        let ink = if j == 0 { 's' } else if j < 3 { 'r' } else { 'q' };
        c.line(a, m, 1.6, ink);
        c.line(m, b, 1.6, ink);
    }
    // The shirt's edges, either side of them, and a rope or a chain at his
    // waist.
    c.skin(up(V(-4.2, 16.0, 2.0)), up(V(-0.8, 15.5, 5.4)), up(V(-2.8, 4.0, 4.6)), RAGS);
    c.skin(up(V(-4.2, 16.0, 2.0)), up(V(-2.8, 4.0, 4.6)), up(V(-4.4, 5.0, 1.0)), RAGS);
    c.line(up(V(-0.8, 15.5, 5.6)), up(V(-2.4, 5.0, 5.0)), 1.0, 'f');
    c.line(hip + V(-3.0, 1.6, 3.6), hip + V(3.0, 0.8, 3.6), 1.2, 'v');
    c.line(hip + V(-2.4, 0.8, 3.6), hip + V(2.2, 0.0, 3.6), 1.0, 'u');
    // His neck: out, and over: broken. The collar round the foot of it.
    let top = nape + V(6.6, 6.4, 0.0) + p.head;
    let bend = nape.to(top, 0.5) + V(-1.2, 2.4, 0.0);
    c.limb(nape, bend, 1.7, 1.4, FLESH);
    c.limb(bend, top, 1.4, 1.5, FLESH);
    c.line(nape + V(0.6, 0.0, 1.0), bend + V(0.6, -0.4, 1.0), 1.2, 'p');
    let along = (bend - nape).unit();
    let rim = V(-along.1, along.0, 0.0);
    c.limb(nape + along * 0.4 - rim * 2.4, nape + along * 0.4 + rim * 2.4, 1.8, 1.8, IRON);
    c.line(nape + along * 1.4 - rim * 3.2, nape + along * 1.4 + rim * 3.0, 2.4, 'x');
    let mouth = head(c, d, top, &p);
    // His arms, off narrow shoulders.
    let mut wrists = [chest; 2];
    for (i, side) in [1.0f32, -1.0].into_iter().enumerate() {
        let shoulder = up(V(-0.6 + side * 0.8, 16.0, side * 5.0));
        c.limb(up(V(-0.4, 16.8, side * 2.0)), shoulder, 2.4, 2.3, RAGS);
        let off = if i == 0 { p.near } else { p.far };
        wrists[i] = arm(c, d, shoulder, shoulder + off, side, &p);
        if d == Death::Drowned {
            // A plate of ice over each shoulder, frozen as it ran.
            c.limb(shoulder + V(-1.4, 1.6, 0.5), shoulder + V(1.6, 0.8, 0.5), 2.5, 1.9, "jklmn");
            for (x, l) in [(-2.6, 5.0), (-0.8, 3.4), (1.4, 4.4)] {
                c.line(shoulder + V(x, -0.4, 2.0), shoulder + V(x - 0.4, -l, 2.0), 1.4, 'm');
            }
        }
    }
    if d == Death::Drowned {
        // Its hem's stiff with it.
        for (x, l) in [(-3.2, 7.0), (-0.6, 4.6), (2.0, 6.0)] {
            let at = hip + V(x, -2.0, 3.6);
            c.line(at, at + V(-p.stream * 0.3, -l, 0.0), 1.4, 'l');
            c.dot(at + V(-p.stream * 0.3, -l, 1.6), 'n');
        }
    }
    [("wrist_f", wrists[0]), ("wrist_b", wrists[1]), ("mouth", mouth), ("mantle", hip + V(0.0, 3.0, 0.0)), ("crown", top + V(-3.0, 2.0, 0.0))]
}

/// Its pose, `t` through a clip.
fn pose(key: &str, t: f32) -> Pose {
    let wave = (TAU * t).sin();
    let slow = (TAU * t + 1.1).cos();
    let hang = Pose { lean: 2.0, head: V(-0.6, -7.4, 0.0), nod: -58.0, near: V(1.4 + wave * 0.5, -24.0, 1.0), far: V(-0.6 + wave * 0.4, -24.5, -1.0), claw: 0.0, jaw: 0.0, stream: 0.0, sway: wave * 0.8, ..Pose::default() };
    let watch = Pose {
        lean: 13.0 + slow * 1.5,
        head: V(wave * 0.5, slow * 0.7, 0.0),
        nod: -4.0 + wave * 3.0,
        near: V(9.0 + wave * 1.2, -15.0 + slow * 1.5, 2.0),
        far: V(5.0 - wave * 1.2, -17.0 - slow * 1.5, -2.0),
        point: V(0.6, -0.8, 0.0),
        claw: 0.55,
        jaw: 0.15 + 0.1 * slow,
        stream: 3.2 + wave * 0.8,
        sway: slow * 1.6,
        ..Pose::default()
    };
    let lashed = Pose { lean: 24.0, head: V(1.0, -1.0, 0.0), nod: 2.0, near: V(24.0, 1.0, 2.0), far: V(-10.0, -12.0, -2.0), point: V(1.0, 0.0, 0.0), claw: 0.3, jaw: 0.7, stream: 6.0, sway: wave, ..Pose::default() };
    let reach = Pose { lean: 26.0, head: V(2.0, -1.0, 0.0), nod: 4.0, near: V(23.0, -2.0, 2.0), far: V(22.0, 3.0, -2.0), point: V(1.0, 0.1, 0.0), claw: 1.0, jaw: 0.8, stream: 6.0, sway: wave, ..Pose::default() };
    let wide = Pose { lean: -8.0, head: V(-1.0, 2.0, 0.0), nod: 16.0, near: V(16.0, 12.0, 3.0), far: V(-17.0, 11.0, -3.0), point: V(0.2, 1.0, 0.0), claw: 1.0, jaw: 1.0, stream: 1.0, sway: wave * 1.4, rise: 1.5, ..Pose::default() };
    let hurt = Pose { lean: -20.0, head: V(-4.0, 1.5, 0.0), nod: 34.0, near: V(13.0, -5.0, 2.0), far: V(9.0, 4.0, -2.0), point: V(0.5, 0.8, 0.0), claw: 0.8, jaw: 0.9, stream: -4.0, sway: wave * 2.0, ..Pose::default() };
    match key {
        "idle" => hang,
        // Its head comes up last, and too far.
        "wake" => {
            let mut p = hang.to(watch, ease(0.0, 0.7, t));
            let k = ease(0.35, 0.78, t);
            p.head = hang.head.to(V(-1.0, 2.0, 0.0), k).to(watch.head, ease(0.84, 1.0, t));
            p.nod = -58.0 + 84.0 * k - 30.0 * ease(0.84, 1.0, t);
            p.jaw = k * (1.0 - ease(0.8, 1.0, t)) * 0.9 + watch.jaw * t;
            p
        }
        // An arm up, the chain going round over it.
        "raise" => {
            let a = t * TAU * 3.0;
            let up = Pose { lean: 2.0, head: V(-0.4, 0.6, 0.0), nod: -8.0, near: V(3.0 + a.cos() * 2.6, 23.0 + a.sin() * 1.6, 2.0), far: V(9.0, -13.0, -2.0), point: V(0.3, 1.0, 0.0), claw: 0.1, jaw: 0.35 + 0.2 * t, stream: 2.0, sway: a.sin(), ..Pose::default() };
            watch.to(up, ease(0.0, 0.3, t)).to(Pose { lean: -12.0, near: V(-12.0, 19.0, 2.0), ..up }, ease(0.78, 1.0, t))
        }
        "lash" => lashed,
        // Hand over hand.
        "haul" => {
            let (n, f) = (0.5 + 0.5 * wave, 0.5 - 0.5 * wave);
            Pose { lean: -10.0 + wave * 5.0, head: V(0.0, 0.0, 0.0), nod: 2.0, near: V(6.0 + 15.0 * n, -5.0 + n * 3.0, 2.0), far: V(6.0 + 15.0 * f, -4.0 + f * 3.0, -2.0), point: V(1.0, 0.0, 0.0), claw: 0.0, jaw: 0.6, stream: 3.0, sway: wave, ..Pose::default() }
        }
        // Flung out along its chain, drawn by it.
        "flung" => Pose { lean: 62.0, head: V(3.0, -5.0, 0.0), nod: 18.0, near: V(17.0, -9.0 - wave, 2.0), far: V(23.0, 6.0 + wave, -2.0), point: V(1.0, 0.2, 0.0), claw: 1.0, jaw: 1.0, stream: 13.0, sway: wave * 1.5, ..Pose::default() },
        // Both arms back and up; then the chains driven down into the floor.
        "drive" => {
            let up = Pose { lean: -14.0, head: V(-1.0, 1.5, 0.0), nod: 10.0, near: V(-6.0, 22.0, 2.0), far: V(-10.0, 20.0, -2.0), point: V(-0.2, 1.0, 0.0), claw: 0.0, jaw: 0.6, stream: 1.0, rise: 2.0, ..Pose::default() };
            let down = Pose { lean: 46.0, head: V(1.0, -5.0, 0.0), nod: -20.0, near: V(9.0, -22.0, 2.0), far: V(4.0, -23.0, -2.0), point: V(0.1, -1.0, 0.0), claw: 0.0, jaw: 0.9, stream: 7.0, ..Pose::default() };
            watch.to(up, ease(0.0, 0.55, t)).to(down, ease(0.72, 0.9, t))
        }
        "burst" => {
            let low = Pose { lean: 40.0, near: V(10.0, 8.0, 2.0), far: V(6.0, 10.0, -2.0), point: V(0.4, 1.0, 0.0), jaw: 1.0, claw: 0.6, nod: 10.0, stream: 9.0, ..Pose::default() };
            low.to(wide, ease(0.0, 0.45, t)).to(reach, ease(0.55, 1.0, t))
        }
        // Drawn back low, and thrown up and over.
        "cast" => {
            let back = Pose { lean: -16.0, head: V(-0.6, 1.0, 0.0), nod: 18.0, near: V(13.0, 5.0, 2.0), far: V(-19.0, -8.0, -2.0), point: V(-0.7, -0.6, 0.0), claw: 0.0, jaw: 0.4, stream: 1.0, ..Pose::default() };
            let out = Pose { lean: 20.0, head: V(1.0, 0.6, 0.0), nod: 20.0, near: V(-8.0, -15.0, 2.0), far: V(20.0, 13.0, -2.0), point: V(0.8, 0.7, 0.0), claw: 0.4, jaw: 0.8, stream: 5.0, ..Pose::default() };
            watch.to(back, ease(0.0, 0.62, t)).to(out, ease(0.76, 0.94, t))
        }
        "whirl" => Pose { near: V(18.0 + wave * 2.0, 7.0 + slow * 2.0, 3.0), far: V(-18.0 - wave * 2.0, 7.0 - slow * 2.0, -3.0), point: V(0.0, 0.6, 0.0), lean: wave * 8.0, nod: 8.0, jaw: 0.8, ..wide },
        "reach" => watch.to(Pose { lean: -6.0, near: V(-4.0, 8.0, 2.0), far: V(-7.0, 6.0, -2.0), point: V(0.4, 0.9, 0.0), claw: 1.0, jaw: 0.5, ..watch }, ease(0.0, 0.6, t)).to(reach, ease(0.74, 0.94, t)),
        "hold" => Pose { near: V(17.0 + wave, -4.0, 2.0), far: V(17.0 - wave, 1.0, -2.0), claw: 0.7, jaw: 0.7 + 0.3 * slow, nod: -10.0, lean: 18.0, stream: 3.0, ..reach },
        "rake" => {
            let up = Pose { lean: -12.0, near: V(-2.0, 22.0, 2.0), far: V(12.0, -4.0, -2.0), point: V(0.1, 1.0, 0.0), claw: 1.0, jaw: 1.0, nod: 10.0, ..reach };
            let down = Pose { lean: 32.0, near: V(16.0, -17.0, 2.0), far: V(-8.0, -10.0, -2.0), point: V(0.4, -1.0, 0.0), claw: 1.0, jaw: 0.8, ..reach };
            reach.to(up, ease(0.0, 0.26, t)).to(down, ease(0.3, 0.48, t)).to(watch, ease(0.72, 1.0, t))
        }
        // A chain gone from its cuff: spun half round by it.
        "snap" => {
            let gone = Pose { lean: -26.0, head: V(-4.0, 1.0, 0.0), nod: 40.0, near: V(-20.0, 9.0, 2.0), far: V(15.0, 7.0, -2.0), point: V(-0.8, 0.8, 0.0), claw: 1.0, jaw: 1.0, stream: -5.0, sway: (t * 22.0).sin() * 1.5, ..Pose::default() };
            watch.to(gone, ease(0.0, 0.2, t)).to(watch, ease(0.66, 1.0, t))
        }
        "hurt" => watch.to(hurt, ease(0.0, 0.18, t)).to(watch, ease(0.55, 1.0, t)),
        // With no irons on it: down on its hands, near enough.
        "loose" => Pose { lean: 50.0 + slow * 3.0, head: V(2.0, 2.4 + wave * 0.8, 0.0), nod: 22.0 + (t * TAU * 3.0).sin() * 4.0, near: V(9.0 + wave * 3.0, -17.0, 3.0), far: V(12.0 - wave * 3.0, -16.0, -3.0), point: V(0.5, -0.9, 0.0), claw: 1.0, jaw: 0.6 + 0.25 * slow, stream: 6.0, sway: wave * 2.0, ..Pose::default() },
        "crouch" => pose("loose", 0.0).to(Pose { lean: 64.0, head: V(-1.0, 0.0, 0.0), nod: 30.0, near: V(-13.0, -4.0, 3.0), far: V(-15.0, 2.0, -3.0), point: V(-0.6, 0.6, 0.0), claw: 1.0, jaw: 1.0, stream: 2.0, sway: (t * 40.0).sin(), rise: -5.0, ..Pose::default() }, ease(0.0, 0.7, t)),
        // Spent.
        "pant" => Pose { lean: 38.0 + wave * 5.0, head: V(0.6, -6.0 + wave * 1.5, 0.0), nod: -34.0 + wave * 6.0, near: V(6.0, -20.0 + wave, 2.0), far: V(3.0, -20.0 - wave, -2.0), point: V(0.2, -1.0, 0.0), claw: 0.2, jaw: 0.6 + 0.3 * wave, stream: 1.0, sway: slow, ..Pose::default() },
        // A breath in: its chest fills with light, its jaw comes down; and
        // its head goes to where it'll start: bowed, or thrown back.
        "inhale_up" | "inhale_down" => {
            let k = ease(0.0, 0.7, t);
            let full = Pose { lean: -17.0, head: V(-3.4, 2.4, 0.0), nod: 14.0, near: V(-10.0, -10.0, 3.0), far: V(-14.0, -7.0, -3.0), point: V(-0.5, -0.5, 0.0), claw: 0.9, jaw: 1.0, lit: 1.0, stream: 1.0, sway: (t * 34.0).sin() * k, rise: 2.0, ..Pose::default() };
            let turned = if key == "inhale_up" { Pose { lean: 16.0, head: V(2.0, -5.0, 0.0), nod: -42.0, ..full } } else { Pose { lean: -24.0, head: V(-4.0, 3.4, 0.0), nod: 44.0, ..full } };
            watch.to(full, k).to(turned, ease(0.42, 0.92, t))
        }
        // Out, its head turned slowly up, or down, the way the cone goes.
        "breathe_up" | "breathe_down" => {
            let k = if key == "breathe_up" { ease(0.0, 1.0, t) } else { 1.0 - ease(0.0, 1.0, t) };
            Pose { lean: 26.0 - 20.0 * k, head: V(3.0 - 2.0 * k, -5.0 + 8.0 * k, 0.0), nod: -42.0 + 74.0 * k, near: V(-6.0, -13.0, 3.0), far: V(-10.0, -10.0, -3.0), point: V(-0.6, -0.6, 0.0), claw: 1.0, jaw: 1.0, lit: 0.95 - 0.5 * t, stream: 7.0, sway: (t * 50.0).sin(), ..Pose::default() }
        }
        // It chokes on it.
        "choke" => {
            let bent = Pose { lean: 44.0, head: V(0.0, -5.0, 0.0), nod: -30.0, near: V(11.0, 3.0, 2.0), far: V(10.0, 4.0, -2.0), point: V(0.1, 1.0, 0.0), claw: 0.6, jaw: 1.0, lit: 0.9 * (1.0 - t), stream: 0.0, sway: (t * 44.0).sin() * 1.6, ..Pose::default() };
            hurt.to(bent, ease(0.1, 0.32, t)).to(watch, ease(0.82, 1.0, t))
        }
        // The chain drawn back, level, as it stiffens; and put through you.
        "aim" => watch.to(Pose { lean: -6.0, head: V(0.6, 0.0, 0.0), nod: -2.0, near: V(-15.0, -1.0, 2.0), far: V(17.0, 1.0, -2.0), point: V(1.0, 0.0, 0.0), claw: 0.0, jaw: 0.25, stream: 2.0, sway: wave * 0.4, ..Pose::default() }, ease(0.0, 0.6, t)),
        "thrust" => Pose { lean: 34.0, near: V(25.0, 0.0, 2.0), far: V(-14.0, -6.0, -2.0), claw: 0.0, stream: 8.0, ..lashed },
        _ => watch,
    }
}

/// Clips (frames, seconds, looping): every wraith's; the drowned one's own.
const ALL: [(&str, usize, f32, bool); 11] = [
    ("idle", 32, 3.4, true),
    ("wake", 24, 1.0, false),
    ("watch", 32, 2.4, true),
    ("lash", 8, 0.32, true),
    ("burst", 14, 0.42, false),
    ("reach", 15, 0.52, false),
    ("hold", 10, 0.5, true),
    ("rake", 14, 0.42, false),
    ("snap", 18, 0.62, false),
    ("hurt", 18, 0.65, false),
    ("pant", 24, 1.2, true),
];
const CHAINED: [(&str, usize, f32, bool); 8] = [
    ("raise", 28, 0.62, false),
    ("haul", 12, 0.4, true),
    ("flung", 8, 0.32, true),
    ("drive", 20, 0.62, false),
    ("cast", 20, 0.62, false),
    ("whirl", 12, 0.36, true),
    ("loose", 24, 1.1, true),
    ("crouch", 12, 0.34, false),
];
const DROWNED: [(&str, usize, f32, bool); 7] = [
    ("inhale_up", 26, 0.95, false),
    ("inhale_down", 26, 0.95, false),
    ("breathe_up", 24, 1.15, false),
    ("breathe_down", 24, 1.15, false),
    ("choke", 26, 1.3, false),
    ("aim", 20, 0.66, false),
    ("thrust", 8, 0.3, true),
];

pub fn prepare(name: &str, file: &mut crate::ArtFile) {
    let (death, own) = match name {
        "wraith_chained" => (Death::Chained, &CHAINED[..]),
        "wraith_drowned" => (Death::Drowned, &DROWNED[..]),
        _ => return,
    };
    let feet = file.feet;
    for &(clip, n, secs, looping) in ALL.iter().chain(own) {
        bake(file, clip, n, secs, looping, |t, c| {
            c.mid = feet;
            wraith(c, death, pose(clip, t));
        });
        // (Where its wrists and its mouth are, frame by frame.)
        for i in 0..n {
            let t = i as f32 / if looping { n } else { n - 1 } as f32;
            let mut c = Clay::new(file.size, feet);
            for (anchor, at) in wraith(&mut c, death, pose(clip, t)) {
                file.anchors.entry(anchor.into()).or_default().insert(format!("{clip}_{i:02}"), c.at(at));
            }
        }
    }
    for alias in ["fall", "jump"] {
        file.clips.insert(alias.into(), file.clips["watch"].clone());
    }
}

#[cfg(test)]
mod tests {
    /// Its chains are drawn from its wrists and its breath from its mouth:
    /// they're on it, in every frame, and nothing's cut off.
    #[test]
    fn irons_and_breath_stay_on_the_body() {
        for (name, text) in [("wraith_chained", include_str!("../../../../assets/art/wraith_chained.ron")), ("wraith_drowned", include_str!("../../../../assets/art/wraith_drowned.ron"))] {
            let mut file = crate::parse(text).unwrap();
            super::prepare(name, &mut file);
            for (id, rows) in &file.frames {
                let edge = rows[0].chars().chain(rows[rows.len() - 1].chars()).chain(rows.iter().flat_map(|r| [r.chars().next().unwrap(), r.chars().last().unwrap()]));
                assert!(edge.into_iter().all(|c| c == '.'), "{name}/{id}: cut off\n{}", rows.join("\n"));
                for key in ["wrist_f", "wrist_b", "mouth", "mantle"] {
                    let (x, y) = file.anchors[key][id];
                    assert_ne!(rows[y as usize].as_bytes()[x as usize], b'.', "{name}/{id}: its {key} is off it");
                }
            }
            // (Behind an arm for a frame; never for a whole clip.)
            for (clip, c) in &file.clips {
                assert!(c.frames.iter().any(|f| file.frames[f].iter().any(|r| r.contains('i'))), "{name}/{clip}: no eyes");
            }
            crate::compile(&file).unwrap();
        }
    }
}
