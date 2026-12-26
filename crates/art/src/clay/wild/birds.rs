//! What flies: a songbird, a heron. Their wings are arms and hands with
//! feathers off them: open, a fan of them; shut, the same feathers laid
//! along the back. Between the two is only how far.

use std::f32::consts::TAU;

use super::super::{Ramp, V, ease, joint, stride};
use super::{Body, Pace, Pose, Wild, held, wave};

const BACK: Ramp = "abcdf";
const BREAST: Ramp = "uvw";
const WING: Ramp = "ghj";
const QUILL: Ramp = "GHI";

pub const SONG_FEET: [f32; 4] = [0.6, 0.2, 0.9, 0.1];
pub const HERON_FEET: [f32; 4] = [1.0, 0.0, 2.0, -1.6];

/// A heron's stride.
const STRIDE: (f32, f32, f32) = (5.0, 0.62, 5.4);

const SONG_CLIPS: &[&str] = &["stand", "look", "peck", "preen", "alert", "hop", "flap", "glide", "land", "hurt", "dead"];
const HERON_CLIPS: &[&str] = &["stand", "look", "peck", "preen", "strike", "alert", "walk", "hop", "flap", "glide", "land", "hurt", "dead"];

pub fn clips(w: Wild) -> &'static [&'static str] {
    if w == Wild::Bird { SONG_CLIPS } else { HERON_CLIPS }
}

pub fn pace(w: Wild, clip: &str) -> Pace {
    let song = w == Wild::Bird;
    match clip {
        "walk" | "run" | "trot" => Pace::Ground(2.0 * STRIDE.0 / STRIDE.1),
        "hop" => Pace::Arc,
        "flap" => Pace::Loop(if song { 0.115 } else { 0.62 }),
        "land" => Pace::Loop(if song { 0.10 } else { 0.42 }),
        "glide" => Pace::Loop(1.6),
        "peck" => Pace::Once(1.5),
        "preen" => Pace::Once(if song { 2.2 } else { 4.2 }),
        "strike" => Pace::Once(3.4),
        "look" => Pace::Once(if song { 1.8 } else { 4.6 }),
        "alert" => Pace::Loop(2.0),
        "hurt" => Pace::Once(0.3),
        "dead" => Pace::Once(0.35),
        _ => Pace::Loop(if song { 2.6 } else { 5.0 }),
    }
}

/// A wing's beat, down from the top and up again: the hand after the arm,
/// drawn in as it's lifted.
fn beat(p: f32, wide: f32, up: f32) -> Pose {
    let a = TAU * p;
    let lift = ease(0.48, 0.70, p) * (1.0 - ease(0.84, 1.0, p));
    Pose { arm: up + 42.0 * wide * a.cos(), hand: up * 0.6 + 56.0 * wide * (a - 0.85).cos(), fold: 0.34 * lift, sweep: 0.10 - 0.16 * a.sin(), lift: -1.0 * (a - 0.5).cos() * wide, ..Pose::default() }
}

/// Dead: down on its breast, its feet out behind it, a wing fallen open.
pub fn lying(w: Wild) -> Pose {
    if w == Wild::Bird {
        Pose { feet: [[0.0; 2], [0.0; 2], [-3.4, 0.2], [-4.4, 0.0]], lift: -2.9, pitch: -24.0, neck: -30.0, head: -14.0, fold: 0.72, arm: -14.0, hand: -8.0, fan: 0.3, shut: 1.0, ..Pose::default() }
    } else {
        Pose { feet: [[0.0; 2], [0.0; 2], [-14.0, 0.2], [-10.0, 0.0]], lift: -13.6, pitch: -14.0, neck: -70.0, head: 10.0, fold: 0.8, arm: -10.0, hand: -8.0, fan: 0.2, shut: 1.0, ..Pose::default() }
    }
}

pub fn pose(w: Wild, clip: &str, p: f32) -> Pose {
    let song = w == Wild::Bird;
    let shut = Pose { fold: 1.0, ..Pose::default() };
    // (In the air: its legs drawn up, or trailing.)
    let legs = if song { [[0.0; 2], [0.0; 2], [-1.6, 1.8], [-2.0, 1.6]] } else { [[0.0; 2], [0.0; 2], [-15.0, 14.0], [-15.6, 13.2]] };
    let aloft = Pose { feet: legs, pitch: if song { -20.0 } else { -14.0 }, tuck: 1.0, fan: 0.25, ..Pose::default() };
    match clip {
        "flap" => {
            let b = beat(p, if song { 1.0 } else { 0.86 }, if song { 14.0 } else { 10.0 });
            Pose { arm: b.arm, hand: b.hand, fold: b.fold, sweep: b.sweep, lift: b.lift * if song { 0.8 } else { 1.8 }, ..aloft }
        }
        // Held out, giving with the air.
        "glide" => {
            let g = wave(p);
            Pose { arm: 14.0 + 2.5 * g, hand: 2.0 + 4.0 * g, sweep: 0.22, fan: 0.45, ..aloft }
        }
        // Reared back on wide wings, legs down for the ground.
        "land" => {
            let b = beat(p, 0.8, 26.0);
            Pose { feet: if song { [[0.0; 2], [0.0; 2], [1.6, 0.4], [1.2, 0.8]] } else { [[0.0; 2], [0.0; 2], [3.6, 1.6], [2.4, 3.0]] }, pitch: 24.0, fan: 1.0, tuck: 0.5, neck: -10.0, arm: b.arm, hand: b.hand, sweep: -0.1, fold: b.fold * 0.7, lift: 0.5 * b.lift, ..Pose::default() }
        }
        "dead" => shut.mix(lying(w), p * p),
        "hurt" => {
            let e = 1.0 - ease(0.2, 1.0, p);
            Pose { fold: 1.0 - 0.7 * e, arm: 40.0 * e, hand: 60.0 * e, pitch: 14.0 * e, gape: e, neck: 14.0 * e, ..shut }
        }
        _ if song => song_pose(clip, p, shut),
        _ => heron_pose(clip, p, shut),
    }
}

fn song_pose(clip: &str, p: f32, shut: Pose) -> Pose {
    match clip {
        // Its head's always somewhere, then somewhere else: no way between.
        "look" => {
            let to = |t: f32, over: f32| ease(t, t + over, p);
            Pose { look: 64.0 * (to(0.08, 0.05) - to(0.34, 0.05)) - 22.0 * (to(0.42, 0.05) - to(0.62, 0.05)), head: 9.0 * (to(0.20, 0.04) - to(0.30, 0.04)) - 8.0 * (to(0.66, 0.04) - to(0.86, 0.05)), tail: 12.0 * held(p, 0.44, 0.47, 0.50, 0.56), breath: wave(p * 5.0), ..shut }
        }
        "peck" => {
            let dip = held(p, 0.06, 0.13, 0.16, 0.26) + held(p, 0.32, 0.38, 0.41, 0.50) + 0.9 * held(p, 0.70, 0.76, 0.79, 0.90);
            Pose { pitch: -46.0 * dip, neck: -46.0 * dip, head: -14.0 * dip, tail: 20.0 * dip, gape: 0.5 * held(p, 0.52, 0.56, 0.62, 0.68), ..shut }
        }
        // A wing out, its beak along it.
        "preen" => {
            let e = held(p, 0.0, 0.14, 0.84, 1.0);
            Pose { fold: 1.0 - 0.34 * e, arm: -18.0 * e, hand: -40.0 * e, look: 118.0 * e, neck: -24.0 * e + 6.0 * e * wave(p * 9.0), head: -30.0 * e, fan: 0.6 * e, breath: 0.8 * e, shut: 0.0, ..shut }
        }
        "alert" => Pose { pitch: 10.0, neck: 14.0, lift: 0.5, tail: 5.0 + 9.0 * wave(p * 4.0).max(0.0), look: 8.0, breath: -0.6, ..shut },
        "hop" => {
            let e = (std::f32::consts::PI * p).sin();
            Pose { feet: [[0.0; 2], [0.0; 2], [-1.0 + 2.0 * p, 1.1 * e], [-1.2 + 2.0 * p, 0.9 * e]], pitch: 7.0 - 14.0 * p, fold: 1.0 - 0.10 * e, tail: -10.0 + 20.0 * p, ..shut }
        }
        _ => Pose { breath: wave(p * 3.0), tail: 9.0 * held(p, 0.52, 0.56, 0.60, 0.68), ..shut },
    }
}

fn heron_pose(clip: &str, p: f32, shut: Pose) -> Pose {
    let one = |e: f32| [[0.0; 2], [0.0; 2], [0.0; 2], [1.8 * e, 9.0 * e]];
    match clip {
        "walk" | "run" | "trot" | "hop" => {
            let foot = |o: f32| {
                let (x, y) = stride(p - o, STRIDE.1, STRIDE.0, STRIDE.2);
                [x, y]
            };
            // (Its head goes on in jerks: held where it is, then thrown
            // ahead of the next step.)
            let a = 2.0 * TAU * p;
            Pose { feet: [[0.0; 2], [0.0; 2], foot(0.0), foot(0.5)], neck: 8.0 * (a - 0.6).sin() - 4.0, tuck: 0.16 + 0.12 * a.cos(), lift: 0.4 * a.cos(), pitch: 1.5 * a.sin(), ..shut }
        }
        // Still; its neck drawn slowly back; gone, and back with it.
        "strike" => {
            let aim = held(p, 0.05, 0.34, 0.44, 0.47);
            let hit = held(p, 0.45, 0.485, 0.53, 0.62);
            let gulp = held(p, 0.62, 0.68, 0.84, 1.0);
            Pose { pitch: -10.0 * aim - 34.0 * hit + 4.0 * gulp, tuck: 0.75 * aim, neck: -26.0 * aim - 104.0 * hit + 16.0 * gulp, head: -18.0 * aim - 40.0 * hit + 34.0 * gulp, gape: 0.3 * hit + 0.5 * gulp * wave(p * 14.0).max(0.0), feet: [[0.0; 2], [0.0; 2], [1.4 * (aim + hit).min(1.0), 0.0], [0.0; 2]], ..shut }
        }
        "look" => {
            let e = held(p, 0.0, 0.1, 0.9, 1.0);
            Pose { tuck: -0.0, neck: 12.0 * e, look: 58.0 * held(p, 0.14, 0.20, 0.42, 0.50) - 24.0 * held(p, 0.56, 0.62, 0.80, 0.88), breath: wave(p * 2.0), ..shut }
        }
        // On one leg, its neck down in its shoulders, its feathers up.
        "stand" => Pose { breath: wave(p * 2.0), tuck: 0.12, look: 0.0, ..shut },
        "peck" => {
            let e = held(p, 0.0, 0.2, 0.7, 1.0);
            Pose { feet: one(e), tuck: 0.9 * e, neck: -8.0 * e, breath: wave(p), ..shut }
        }
        "preen" => {
            let e = held(p, 0.0, 0.14, 0.84, 1.0);
            Pose { fold: 1.0 - 0.16 * e, arm: -10.0 * e, hand: -24.0 * e, neck: -34.0 * e + 5.0 * e * wave(p * 8.0), tuck: 0.5 * e, head: -50.0 * e, look: 130.0 * e, breath: 0.8 * e, ..shut }
        }
        "alert" => Pose { neck: 22.0, head: 6.0, tuck: -0.12, lift: 0.4, breath: 0.4 * wave(p), ..shut },
        _ => shut,
    }
}

/// A wing: its shoulder; how long its arm, its hand's feathers, how deep
/// those off its arm; where it lies shut (its wrist, its tip).
struct Wing {
    root: V,
    arm: f32,
    hand: f32,
    deep: f32,
    wrist: V,
    tip: V,
    /// Shut, how deep it lies along its side.
    side: f32,
}

fn wing(b: &mut Body, w: &Wing, far: bool, p: &Pose, tilt: f32) {
    let side = if far { -1.0 } else { 1.0 };
    // (Seen a little from over it: never both its wings edge-on.)
    let out = |lift: f32| {
        let l = (lift - 17.0 * side).to_radians();
        V(0.0, l.sin(), side * l.cos())
    };
    let on = |v: V| v.pitch(tilt);
    let (ahead, f) = (V(1.0, 0.0, 0.0), p.fold.clamp(0.0, 1.0));
    // Open.
    let wrist = w.root + on(out(p.arm) * w.arm + ahead * (1.4 - 5.0 * p.sweep));
    let quill = |deg: f32, long: f32| {
        let a = (deg + 38.0 * p.sweep).to_radians();
        wrist + on(out(p.hand) * (a.cos() * long) - ahead * (a.sin() * long))
    };
    let open = [wrist, quill(6.0, w.hand), quill(30.0, w.hand * 0.97), quill(56.0, w.hand * 0.86), quill(82.0, w.deep * 1.04), w.root.to(wrist, 0.45) - on(ahead * w.deep * 1.02), w.root - on(ahead * w.deep * 1.0)];
    // Shut: the same, laid back along it.
    let z = |v: V| V(v.0, v.1, v.2 * side);
    let (sw, st) = (w.root + on(z(w.wrist)), w.root + on(z(w.tip)));
    let low = on(V(0.0, -w.side, 0.0));
    let shut = [sw, st, st + low * 0.35, sw.to(st, 0.62) + low, sw.to(st, 0.40) + low * 1.1, sw.to(st, 0.2) + low * 1.0, sw + low * 0.6];
    let at: [V; 7] = std::array::from_fn(|i| open[i].to(shut[i], f));
    let [wr, t0, t1, t2, t3, m, r] = at;
    let (cover, flight): (Ramp, Ramp) = if far { ("ggh", "GGH") } else { (WING, QUILL) };
    b.skin(wr, t0, t1, flight);
    b.skin(wr, t1, t2, flight);
    b.skin(wr, t2, t3, flight);
    b.skin(wr, t3, m, flight);
    b.skin(wr, m, w.root, flight);
    b.skin(w.root, m, r, flight);
    // The coverts: the same again, half as deep, over them.
    let half = |v: V, by: f32| wr.to(v, by) + V(0.0, 0.0, 0.35 * side.max(0.0));
    b.skin(half(wr, 0.0), half(t1, 0.42), half(t2, 0.46), cover);
    b.skin(half(wr, 0.0), half(t2, 0.46), half(t3, 0.52), cover);
    b.skin(half(wr, 0.0), half(t3, 0.52), half(m, 0.62), cover);
    b.skin(half(wr, 0.0), half(m, 0.62), w.root + V(0.0, 0.0, 0.35 * side.max(0.0)), cover);
    b.skin(w.root, half(m, 0.62), w.root.to(r, 0.6), cover);
    // Between its long feathers.
    if w.hand > 9.0 {
        for t in [t1, t2, t3, m] {
            b.line(wr.to(t, 0.62), wr.to(t, 0.96), 0.3, 'G');
        }
    }
    b.line(w.root, wr, 0.5, if far { 'h' } else { 'j' });
}

pub fn song(b: &mut Body, p: &Pose) {
    let mid = V(0.0, 5.7 + p.lift, 0.0);
    let at = |v: V| mid + v.pitch(22.0 + p.pitch);
    let puff = 0.22 * p.breath;
    // Its tail: under its wings, spread to land.
    let root = at(V(-2.4, 0.2, 0.0));
    let way = (22.0 + p.pitch) * 0.7 + p.tail - 10.0;
    for z in [-1.0f32, 1.0] {
        let wide = 0.5 + 2.6 * p.fan;
        b.skin(root + V(0.3, 0.6, 0.0), root + V(-6.2, 0.4, wide * z).pitch(way), root + V(-5.6, -0.8, 0.0).pitch(way), "GTt");
    }
    b.line(root, root + V(-5.6, 0.2, 0.4).pitch(way), 0.4, 't');
    for (i, z) in [(3usize, -0.8f32), (2, 0.9)] {
        let [dx, dy] = p.feet[i];
        let from = at(V(-0.2, -1.7, z));
        let foot = V(SONG_FEET[i] + dx, dy + p.ground[i] + 0.5, z);
        let c = if i == 3 { 'L' } else { 'l' };
        b.line(from, foot, 0.2, c);
        if dy < 1.2 {
            b.line(foot, foot + V(1.4, 0.0, 0.0), 0.4, c);
        }
    }
    let shoulder = at(V(1.4, 1.1, 0.0));
    let w = |z: f32| Wing { root: shoulder + V(0.0, 0.0, 1.4 * z), arm: 4.0, hand: 7.4, deep: 4.6, wrist: V(0.7, -0.7, 1.2), tip: V(-6.6, -0.5, 0.7), side: 2.4 };
    wing(b, &w(-1.0), true, p, 16.0 + p.pitch);
    b.limb(at(V(-1.9, 0.0, 0.0)), at(V(1.2, 0.2, 0.0)), 2.0 + puff, 2.55 + puff, BACK);
    b.limb(at(V(-0.6, -0.8, 0.5)), at(V(1.7, -0.6, 0.6)), 1.6 + puff, 2.0 + puff, BREAST);
    let skull = at(V(1.9, 0.4, 0.0)) + V(2.4, 0.0, 0.0).pitch(52.0 + p.neck + p.pitch * 0.4);
    let turn = p.look + 10.0;
    let head = |v: V| skull + v.pitch(p.head + p.pitch * 0.25 + p.neck * 0.25).yaw(turn);
    b.limb(at(V(1.4, 0.5, 0.0)), skull, 2.1, 2.05, BACK);
    b.limb(head(V(0.0, 0.0, 0.0)), head(V(0.3, 0.0, 0.0)), 2.15, 2.0, "bcdf");
    // (Its bib, up to its eye.)
    b.limb(head(V(0.9, -0.8, 0.0)), at(V(1.9, -0.7, 0.6)), 1.6, 1.9, "RrQ");
    let jaw = 26.0 * p.gape;
    b.line(head(V(2.0, -0.1, 0.2)), head(V(3.4, -0.2, 0.2)), 0.8, 'o');
    b.line(head(V(2.0, -0.9, 0.2)), head(V(2.9, -0.9, 0.2).pitch(-jaw)), 0.6, 'O');
    for side in [-1.0f32, 1.0] {
        b.eye(head(V(0.9, 0.4, 1.7 * side)), V(0.5, 0.0, side).yaw(turn), p.shut, false);
    }
    wing(b, &w(1.0), false, p, 16.0 + p.pitch);
}

pub fn heron(b: &mut Body, p: &Pose) {
    let mid = V(0.0, 17.6 + p.lift, 0.0);
    let at = |v: V| mid + v.pitch(16.0 + p.pitch);
    let puff = 0.25 * p.breath;
    for (i, z) in [(3usize, -1.0f32), (2, 1.1)] {
        let [dx, dy] = p.feet[i];
        let from = at(V(-0.8, -2.2, z));
        let foot = V(HERON_FEET[i] + dx, dy + p.ground[i] + 0.6 + p.lift * ease(2.0, 8.0, dy), z);
        // (Its ankle, halfway up, bends back.)
        let (ankle, foot) = joint(from, foot, 7.4, 8.4, V(-1.0, 0.0, 0.0));
        let c = if i == 3 { 'L' } else { 'l' };
        b.limb(from, from.to(ankle, 0.42), 1.25, 0.7, if i == 3 { "abb" } else { "bcd" });
        b.line(from, ankle, 0.2, c);
        b.line(ankle, foot, 0.2, c);
        b.dot(ankle + V(-0.6, 0.0, 0.3), c);
        // (Toes: spread on the ground, trailing together off it.)
        let up = ease(0.6, 3.0, dy);
        let drop = (foot - ankle).unit();
        let toe = V(3.0, -0.2, 0.0).to(drop * 2.8, up);
        b.line(foot, foot + toe, 0.4, c);
        b.line(foot, foot + V(-1.6, -0.1, 0.0).to(drop * 1.6, up), 0.3, c);
    }
    let root = at(V(-5.4, 0.2, 0.0));
    let way = 10.0 + p.pitch + p.tail;
    for z in [-1.0f32, 1.0] {
        b.skin(root + V(0.4, 0.8, 0.0), root + V(-4.6, 0.6, (0.6 + 2.6 * p.fan) * z).pitch(way), root + V(-4.0, -1.2, 0.0).pitch(way), "GHh");
    }
    let shoulder = at(V(3.2, 1.2, 0.0));
    let w = |z: f32| Wing { root: shoulder + V(0.0, 0.0, 1.9 * z), arm: 9.6, hand: 14.6, deep: 8.6, wrist: V(1.0, -1.0, 1.7), tip: V(-11.0, -0.9, 0.9), side: 4.2 };
    wing(b, &w(-1.0), true, p, 10.0 + p.pitch);
    b.limb(at(V(-4.2, 0.0, 0.0)), at(V(0.8, 0.0, 0.0)), 2.2 + puff, 3.4 + puff, BACK);
    b.limb(at(V(0.8, 0.0, 0.0)), at(V(3.6, 0.6, 0.0)), 3.4 + puff, 2.5 + puff, BACK);
    b.limb(at(V(-1.4, -1.5, 0.6)), at(V(3.4, -0.6, 0.7)), 1.7 + puff, 2.0 + puff, BREAST);
    // Its neck: a kink in it, that shuts up like a knife and opens.
    let base = at(V(4.4, 0.8, 0.0));
    let up = 72.0 + p.neck + p.pitch * 0.5;
    let long = 12.6 * (1.0 - 0.72 * p.tuck);
    let skull = base + V(long, 0.0, 0.0).pitch(up - 26.0 * p.tuck.max(0.0));
    let (lower, _) = joint(base, skull, 7.2, 7.4, V(1.0, -0.35, 0.0).pitch(p.neck * 0.8));
    let bulge = base.to(lower, 0.55) + V(-0.9, 0.0, 0.0).pitch(p.neck);
    b.limb(base, bulge, 2.1, 1.45, "vwV");
    b.limb(bulge, lower, 1.45, 1.2, "vwV");
    b.limb(lower, skull, 1.2, 1.15, "vwV");
    for t in [0.2f32, 0.5, 0.8] {
        b.dot(bulge.to(lower, t) + V(0.9, 0.0, 0.8), 'A');
    }
    let turn = p.look + 8.0;
    let head = |v: V| skull + v.pitch(-8.0 + p.head + p.neck * 0.45 + p.pitch * 0.4).yaw(turn);
    b.limb(head(V(-0.4, 0.3, 0.0)), head(V(1.6, 0.0, 0.0)), 1.6, 1.25, "vwV");
    // (The black over its eye, and the plume off the back of it.)
    b.limb(head(V(-0.6, 1.1, 0.0)), head(V(1.0, 1.0, 0.0)), 0.85, 0.6, "AAB");
    b.line(head(V(-1.4, 0.9, 0.0)), head(V(-5.2, -0.5, 0.0)), 0.5, 'A');
    let jaw = -24.0 * p.gape;
    b.limb(head(V(2.4, -0.1, 0.0)), head(V(8.6, -0.7, 0.0)), 0.85, 0.3, "Ooo");
    b.line(head(V(2.4, -0.8, 0.0)), head(V(7.6, -1.1, 0.0).pitch(jaw)), 0.3, 'O');
    for side in [-1.0f32, 1.0] {
        b.eye(head(V(1.5, 0.3, 1.1 * side)), V(0.5, 0.0, side).yaw(turn), p.shut, false);
    }
    wing(b, &w(1.0), false, p, 10.0 + p.pitch);
}
