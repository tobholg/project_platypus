//! The people of the manor, modelled: one body, dressed as each was that
//! night (a guest in her gown, one in his tailcoat, a footman with the
//! long snuffer, the cook, the master of the house), all of them frozen,
//! candle wax down their chins: it's what they ate, at the end. And a dust
//! sheet, with nobody under it.
//!
//! Their hips are at 0, the ground 20 under, ahead x, their left z.

use std::f32::consts::TAU;

use super::{Clay, Ramp, V, bake, ease, joint, stride};

/// Their colours, the same letters in every one's file.
const COAT: Ramp = "abcde";
const TRIM: Ramp = "ABCD";
const LEGS: Ramp = "tuvw";
const SKIN: Ramp = "opqrs";
const HAIR: Ramp = "hij";
const METAL: Ramp = "yYz";

const GROUND: f32 = -20.0;

#[derive(Clone, Copy, PartialEq)]
enum Who {
    Lady,
    Lord,
    Footman,
    Cook,
    Master,
}

#[derive(Clone, Copy)]
struct Pose {
    lean: f32,
    head: f32,
    turn: f32,
    near: V,
    far: V,
    /// Their feet: how far ahead, how high.
    step: [(f32, f32); 2],
    /// Down on their knees, or a chair (cells).
    sink: f32,
    gape: f32,
    sway: f32,
    stream: f32,
    /// What's in their hand: which way it points (degrees, 0 ahead).
    held: f32,
    claw: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Pose {
            lean: 4.0,
            head: 4.0,
            turn: 0.0,
            near: V(2.0, -1.5, 4.6),
            far: V(2.6, -1.5, -4.2),
            step: [(1.6, 0.0), (-1.8, 0.0)],
            sink: 0.0,
            gape: 0.15,
            sway: 0.0,
            stream: 0.0,
            held: 80.0,
            claw: 0.2,
        }
    }
}

const YAW: f32 = 32.0;
const ROUND: usize = 30;

fn person(clay: &mut Clay, who: Who, p: Pose) {
    let big = if who == Who::Cook { 1.28 } else { 1.0 };
    clay.grow(big, V(0.0, GROUND, 0.0));
    let wide = if who == Who::Cook { 1.45 } else { 1.0 };
    let view = |v: V| {
        let v = v.yaw(YAW + p.turn);
        let (s, c) = 5f32.to_radians().sin_cos();
        V(v.0, v.1 * c - v.2 * s, v.1 * s + v.2 * c)
    };
    let hips = V(0.0, -p.sink, 0.0);
    let up = |v: V| view(hips + v.pitch(-p.lean));

    // Legs, or a gown to the ground.
    if who == Who::Lady {
        let rings: [(f32, f32); 6] = [(1.6, 2.7), (-2.0, 4.4), (-6.5, 6.4), (-11.0, 8.0), (-15.5, 9.4), (-19.6, 10.8)];
        let ring = |r: usize, i: usize| {
            let (y, w) = rings[r];
            let down = r as f32 / 5.0;
            let a = TAU * i as f32 / ROUND as f32;
            let w = w * (1.0 + 0.16 * down * (a * 8.0 + (a * 2.0).sin() + p.sway * 0.5).sin());
            let drift = -p.stream * down * down + (p.sway - down * 2.0).sin() * 1.0 * down;
            let y = (y - p.sink * (1.0 - down)).max(GROUND + 0.4) + p.stream.abs() * 0.12 * down;
            view(V(a.cos() * w + drift, y, a.sin() * w * 0.9).pitch(-p.lean * (1.0 - down * 2.5).max(0.0)))
        };
        for r in 0..5 {
            let ramp = [COAT, COAT, "abcd", "aabcd", "aabc"][r];
            for i in 0..ROUND {
                let (a, b, c, d) = (ring(r, i), ring(r, i + 1), ring(r + 1, i + 1), ring(r + 1, i));
                clay.skin(a, b, c, ramp);
                clay.skin(a, c, d, ramp);
            }
            // (A band of trim, near the hem.)
            if r == 4 {
                for i in 0..ROUND * 2 {
                    let at = ring(4, i / 2).to(ring(4, i / 2 + 1), 0.5 * (i % 2) as f32);
                    clay.dot(at + V(0.0, 0.4, 0.2), 'C');
                }
            }
        }
    } else {
        for (n, side) in [(0, 1.0f32), (1, -1.0)] {
            let (ahead, high) = p.step[n];
            let hip = V(0.0, -0.6 - p.sink, 1.9 * side * wide);
            let foot = V(ahead, GROUND + 1.5 + high, 2.0 * side * wide);
            let (knee, ankle) = joint(hip, foot, 9.6, 9.8, V(1.0, 0.1, 0.15 * side));
            let fat = if who == Who::Cook { 1.3 } else { 1.0 };
            clay.limb(view(hip), view(knee), 2.3 * fat, 1.75 * fat, LEGS);
            // (Footmen: white stockings.)
            clay.limb(view(knee), view(ankle), 1.65 * fat, 1.15, if who == Who::Footman { TRIM } else { LEGS });
            clay.limb(view(ankle + V(-0.4, -0.6, 0.0)), view(ankle + V(2.9, -0.8, 0.0)), 1.15, 0.85, "xttu");
        }
    }

    // The trunk; and what's over it.
    let fat = if who == Who::Cook { 1.75 } else { 1.0 };
    let gown = who == Who::Lady;
    clay.limb(up(V(0.0, 0.0, 0.0)), up(V(0.3 * fat, 5.0, 0.0)), if gown { 2.8 } else { 3.1 * fat }, if gown { 2.4 } else { 3.2 * fat }, COAT);
    clay.limb(up(V(0.3 * fat, 5.0, 0.0)), up(V(0.4, 10.4, 0.0)), if gown { 2.4 } else { 3.2 * fat }, 3.3 * fat.sqrt(), COAT);
    clay.limb(up(V(0.2, 11.6, -2.8 * fat.sqrt())), up(V(0.2, 11.6, 2.8 * fat.sqrt())), 1.8, 1.8, if gown { SKIN } else { COAT });
    match who {
        Who::Lady => {
            for y in [2.5, 4.5, 6.5, 8.5] {
                clay.dot(up(V(2.8, y, 0.4)) + V(0.0, 0.0, 1.2), 'C');
            }
        }
        Who::Cook => {
            // His apron: from his chest to his knees, and what's on it.
            let edge = |y: f32, z: f32, out: f32| up(V(out, y, z));
            let mut last: Option<(V, V)> = None;
            for (y, w, out) in [(10.0, 2.2, 4.4), (5.0, 3.6, 6.4), (0.0, 4.4, 6.4), (-5.0, 4.8, 5.8), (-9.5, 5.0, 5.4)] {
                let (a, b) = (edge(y, -w, out - 0.8), edge(y, w, out - 0.8));
                if let Some((c, d)) = last {
                    clay.skin(c, d, b, TRIM);
                    clay.skin(c, b, a, TRIM);
                }
                last = Some((a, b));
            }
            for (y, z) in [(4.0, 1.0), (3.2, 1.6), (2.0, 0.6), (-2.0, 2.0), (-3.0, 2.2), (-6.0, -1.0), (6.5, -0.5), (0.5, -1.4)] {
                clay.dot(edge(y, z, 5.8) + V(0.0, 0.0, 1.0), 'l');
                clay.dot(edge(y - 0.8, z + 0.4, 5.8) + V(0.0, 0.0, 1.0), 'l');
            }
        }
        _ => {
            // A shirt front, a waistcoat, a stock at the neck; tails behind.
            for (y, w) in [(10.6, 1.2), (9.6, 1.5), (8.6, 1.3), (7.6, 1.0), (6.6, 0.8), (5.6, 0.7), (4.6, 0.7), (3.6, 0.8), (2.6, 1.0)] {
                for z in [-w, 0.0, w] {
                    let c = if y > 9.0 { 'D' } else if who == Who::Footman && ((y * 10.0) as i32 / 10) % 2 == 0 { 'A' } else { 'C' };
                    clay.dot(up(V(3.4, y, z)) + V(0.0, 0.0, 1.0), c);
                }
            }
            clay.dot(up(V(3.6, 5.2, 0.0)) + V(0.0, 0.0, 2.0), 'z');
            clay.dot(up(V(3.6, 3.2, 0.0)) + V(0.0, 0.0, 2.0), 'z');
            let long = if who == Who::Master { -13.0 } else { -9.5 };
            for z in [-1.0f32, 1.0] {
                let top = |k: f32| up(V(-2.2 - 0.4 * k, 1.0, z * (0.3 + 2.6 * k)));
                let low = |k: f32| view(hips + V(-3.8 - p.stream * (0.7 + 0.2 * k) + (p.sway + z).sin() * 0.7, long + p.stream.abs() * 0.35 + 1.5 * k, z * (0.6 + 2.6 * k)));
                clay.skin(top(0.0), top(1.0), low(1.0), "abcd");
                clay.skin(top(0.0), low(1.0), low(0.0), "abcd");
            }
        }
    }

    // The head.
    let neck = V(0.5, 12.4, 0.0);
    let head = |v: V| up(neck + v.pitch(p.head));
    clay.limb(up(V(0.3, 11.6, 0.0)), head(V(0.2, 2.4, 0.0)), 1.35, 1.2, SKIN);
    let skull = if who == Who::Cook { 1.12 } else { 1.0 };
    clay.limb(head(V(0.4, 5.6, 0.0)), head(V(0.9, 4.3, 0.0)), 2.95 * skull, 2.6 * skull, SKIN);
    let drop = 3.0 * p.gape;
    clay.limb(head(V(1.2, 2.9, 0.0)), head(V(1.5, 1.9 - drop, 0.0)), 1.8 * skull, 1.3 * skull, SKIN);
    for side in [-1.0f32, 1.0] {
        let eye = head(V(2.8 * skull, 5.0, 1.35 * side));
        for (dx, dy) in [(-0.4, 0.0), (-0.4, 0.9), (0.4, 0.0), (0.4, 0.9)] {
            clay.dot(eye + V(dx, dy, 1.0), 'x');
        }
        clay.dot(eye + V(0.2, 0.0, 2.2), 'k');
    }
    // (Its mouth, and the wax run from it, set.)
    let lip = head(V(2.7 * skull, 2.5, 0.1)) + V(0.0, 0.0, 1.2);
    clay.limb(lip, head(V(2.6 * skull, 2.2 - drop * 0.9, 0.1)) + V(0.0, 0.0, 1.2), 0.5 + 0.5 * p.gape, 0.4 + 0.5 * p.gape, "x");
    if who != Who::Master {
        for (dx, from, to) in [(-0.9, 1.6, -0.6), (0.3, 1.2, -1.6), (1.0, 1.5, 0.2)] {
            clay.line(head(V(2.6, from - drop, 0.1)) + V(dx, 0.0, 1.6), head(V(2.4, to - drop, 0.1)) + V(dx, 0.0, 1.6), 1.2, 'W');
        }
    }
    match who {
        Who::Lady => {
            // Hair up, and what's come down of it; a comb in it.
            clay.limb(head(V(-0.8, 6.4, 0.0)), head(V(-1.6, 4.6, 0.0)), 3.2, 2.6, HAIR);
            clay.limb(head(V(-2.0, 9.4, 0.0)), head(V(-2.6, 8.6, 0.0)), 2.0, 1.8, HAIR);
            for side in [-1.0f32, 1.0] {
                clay.limb(head(V(0.2, 6.6, 2.3 * side)), head(V(-0.2, 1.0, 2.9 * side)), 0.9, 0.5, HAIR);
            }
            clay.line(head(V(-1.0, 10.8, -1.0)), head(V(-1.0, 10.8, 1.6)), 2.0, 'z');
            clay.dot(head(V(1.6, 0.2, 2.0)) + V(0.0, 0.0, 1.0), 'z');
        }
        Who::Cook => {
            // A cap, fallen in on itself.
            clay.limb(head(V(-0.2, 7.6, 0.0)), head(V(-0.2, 8.4, 0.0)), 3.3, 3.3, TRIM);
            clay.limb(head(V(-1.2, 10.6, 0.0)), head(V(-2.4, 10.2, 0.8)), 3.6, 3.0, TRIM);
            clay.limb(head(V(-2.0, 5.0, 0.0)), head(V(-2.0, 3.4, 0.0)), 2.3, 1.9, HAIR);
        }
        Who::Master => {
            // Bald over, white round it; whiskers.
            for side in [-1.0f32, 1.0] {
                clay.limb(head(V(-1.0, 5.8, 2.0 * side)), head(V(-1.6, 2.6, 2.2 * side)), 1.5, 1.1, HAIR);
                clay.limb(head(V(0.6, 3.8, 2.4 * side)), head(V(1.2, 0.6, 1.9 * side)), 1.0, 0.7, HAIR);
            }
            clay.limb(head(V(-2.2, 5.4, 0.0)), head(V(-2.4, 2.6, 0.0)), 1.9, 1.5, HAIR);
            clay.line(head(V(2.7, 3.2, -1.0)) + V(0.0, 0.0, 1.4), head(V(2.7, 3.2, 1.2)) + V(0.0, 0.0, 1.4), 1.0, 'j');
        }
        _ => {
            // Swept back; a footman's, powdered and tied.
            clay.limb(head(V(-0.4, 7.4, 0.0)), head(V(-1.8, 5.0, 0.0)), 2.9, 2.3, HAIR);
            if who == Who::Footman {
                clay.limb(head(V(-2.6, 3.8, 0.0)), up(V(-3.6 - p.stream * 0.2, 9.0, 0.0)), 1.0, 0.7, HAIR);
                clay.dot(head(V(-3.0, 3.2, 0.6)) + V(0.0, 0.0, 1.0), 'a');
            }
        }
    }

    // The arms, the far one first.
    for side in [-1.0f32, 1.0] {
        let hand = if side > 0.0 { p.near } else { p.far };
        let sh = V(0.2, 11.2, 3.5 * side * fat.sqrt());
        let (elbow, wrist) = joint(sh, hand, 7.4 * fat.sqrt().min(1.15), 7.6 * fat.sqrt().min(1.15), V(-0.8, -0.7, 0.7 * side));
        let thick = if who == Who::Cook { 1.45 } else { 1.0 };
        let bare = matches!(who, Who::Lady | Who::Cook);
        clay.limb(up(sh), up(sh.to(elbow, if bare { 0.6 } else { 1.0 })), 1.65 * thick, 1.35 * thick, COAT);
        if bare {
            clay.limb(up(sh.to(elbow, 0.6)), up(elbow), 1.2 * thick, 1.0 * thick, SKIN);
        }
        clay.limb(up(elbow), up(wrist), 1.2 * thick, 0.9 * thick, if who == Who::Lady { TRIM } else if bare { SKIN } else { COAT });
        if !bare {
            clay.limb(up(elbow.to(wrist, 0.92)), up(wrist), 1.15, 1.15, "CD");
        }
        // Gloves, and fingers.
        let way = (wrist - elbow).unit();
        let across = way.cross(V(0.0, 0.0, 1.0)).unit();
        let gloved = matches!(who, Who::Footman | Who::Lady);
        clay.limb(up(wrist), up(wrist + way * 1.2), 1.0 * thick, 0.9 * thick, if gloved { TRIM } else { SKIN });
        for f in [-0.9f32, 0.0, 0.9] {
            let tip = wrist + way * 1.2 + (way + across * (f * (0.25 + 0.6 * p.claw))).unit() * (1.6 + 1.4 * p.claw);
            clay.line(up(wrist + way), up(tip), 0.7, if gloved { 'C' } else { 'r' });
        }
        if side < 0.0 {
            continue;
        }
        let grip = wrist + way * 1.1;
        let along = V(1.0, 0.0, 0.0).pitch(p.held);
        let at = |d: f32| up(grip + along * d);
        match who {
            Who::Footman => {
                // The snuffer: a long rod, a brass cone at its end.
                clay.limb(at(-9.0), at(17.0), 0.55, 0.55, METAL);
                clay.limb(at(17.0), at(21.0), 0.7, 2.0, METAL);
                clay.line(at(16.0), at(16.0) + V(0.0, 2.6, 0.0), 1.0, 'z');
            }
            Who::Cook => {
                // A butcher's knife, as long as his forearm: a riveted
                // handle, a broad blade bellied to its point, ground
                // bright along the edge; and it's been used.
                clay.limb(at(-2.6), at(3.0), 0.85, 0.75, "hhij");
                for d in [-1.4, 0.4, 2.0] {
                    clay.dot(at(d) + V(0.0, 0.0, 1.6), 'z');
                }
                let edge = along.cross(V(0.0, 0.0, 1.0)).unit();
                let c = |d: f32, e: f32| up(grip + along * d + edge * e) + V(0.0, 0.0, 1.5);
                clay.line(c(3.0, -1.6), c(3.0, 3.6), 1.4, 'Y');
                let blade: [(f32, f32); 7] = [(3.4, 3.4), (6.5, 4.2), (10.0, 4.9), (13.5, 5.2), (16.5, 4.4), (18.6, 2.6), (19.8, -0.4)];
                for w in blade.windows(2) {
                    let ((d0, e0), (d1, e1)) = (w[0], w[1]);
                    clay.skin(c(d0, -1.0), c(d1, -1.0), c(d1, e1), METAL);
                    clay.skin(c(d0, -1.0), c(d1, e1), c(d0, e0), METAL);
                    clay.line(c(d0, e0) + V(0.0, 0.0, 0.4), c(d1, e1) + V(0.0, 0.0, 0.4), 0.9, 'z');
                    clay.line(c(d0, -1.0) + V(0.0, 0.0, 0.3), c(d1, -1.0) + V(0.0, 0.0, 0.3), 0.7, 'Y');
                }
                for (d, e) in [(9.0, 3.4), (10.0, 4.2), (11.0, 3.0), (12.0, 4.4), (13.0, 3.6), (14.0, 4.4), (15.0, 3.2), (12.0, 2.2), (16.0, 3.4)] {
                    clay.dot(c(d, e) + V(0.0, 0.0, 0.8), 'l');
                }
            }
            Who::Master => {
                // His cane, silver at the top.
                clay.limb(at(-3.0), at(15.0), 0.6, 0.45, "hhi");
                clay.limb(at(-3.6), at(-3.2), 1.0, 1.0, METAL);
            }
            _ => {}
        }
    }
    clay.grow(1.0, V(0.0, 0.0, 0.0));
}

/// Walking: their feet, `long` a stride.
fn walk(p: f32, long: f32, high: f32) -> [(f32, f32); 2] {
    [stride(p, 0.6, long, high), stride(p + 0.5, 0.6, long, high)]
}

/// A dust sheet off some chair, up in the air, and nobody under it: a
/// round of it over what would be a head, two corners that reach.
fn sheet(clay: &mut Clay, sway: f32, near: V, far: V, stream: f32, gape: f32) {
    const N: usize = 32;
    let rows = 8;
    let at = |r: usize, i: usize| {
        let down = r as f32 / rows as f32;
        let a = TAU * i as f32 / N as f32;
        let wide = 1.2 + 9.4 * (1.0 - (1.0 - down).powi(2)).sqrt() * (0.62 + 0.38 * down);
        let fold = 1.0 + 0.24 * down * down * (a * 7.0 + (a * 3.0).sin() + sway).sin();
        let y = 15.0 - 30.0 * down.powf(1.25) + if r == rows { ((i * 7919) % 11) as f32 * 0.45 } else { 0.0 };
        let mut v = V(a.cos() * wide * fold - stream * down * down + (sway - down * 2.6).sin() * 1.6 * down, y, a.sin() * wide * fold * 0.8);
        // (Drawn up over what reaches.)
        for (hand, side) in [(near, 1.0f32), (far, -1.0)] {
            let toward = (a - side * 0.6).cos().max(0.0).powi(6);
            let pull = toward * (1.0 - (down - 0.45).abs() * 2.6).max(0.0);
            v = v.to(hand, pull * 0.9);
        }
        v.yaw(24.0)
    };
    for r in 0..rows {
        clay.sieve(r + 1 == rows);
        for i in 0..N {
            let (a, b, c, d) = (at(r, i), at(r, i + 1), at(r + 1, i + 1), at(r + 1, i));
            let ramp: Ramp = if r > 5 { "aabcd" } else { COAT };
            clay.skin(a, b, c, ramp);
            clay.skin(a, c, d, ramp);
        }
    }
    clay.sieve(false);
    // Two hollows pressed in it, and one under that opens.
    for z in [-2.0f32, 2.2] {
        let eye = V(6.3, 9.2, z).yaw(24.0) + V(0.0, 0.0, 4.0);
        clay.limb(eye, eye + V(0.0, -1.0, 0.0), 1.35, 1.1, "x");
        clay.dot(eye + V(0.2, -0.3, 2.0), 'k');
    }
    let mouth = V(6.8, 4.6, 0.1).yaw(24.0) + V(0.0, 0.0, 4.0);
    clay.limb(mouth, mouth - V(0.0, 0.6 + 4.0 * gape, 0.0), 1.0 + gape * 0.6, 0.9 + gape * 0.8, "x");
}

fn poltergeist(file: &mut crate::ArtFile) {
    let (near, far) = (V(8.0, 0.0, 6.0), V(8.0, 0.0, -6.0));
    bake(file, "idle", 16, 2.4, true, |p, c| sheet(c, TAU * p, near, far, 0.0, 0.1));
    bake(file, "run", 12, 0.9, true, |p, c| sheet(c, TAU * p, V(10.0, 3.0, 6.0), V(10.0, 2.0, -6.0), 9.0, 0.2));
    // Gathering up what it'll throw; and thrown.
    bake(file, "gather", 12, 0.7, false, |p, c| {
        let k = ease(0.0, 0.8, p);
        sheet(c, p * 6.0, near.to(V(4.0, 19.0, 11.0), k), far.to(V(6.0, 19.0, -11.0), k), 0.0, 0.8 * k);
    });
    bake(file, "fling", 10, 0.4, false, |p, c| {
        let k = ease(0.0, 0.4, p);
        sheet(c, p * 6.0, V(4.0, 19.0, 11.0).to(V(19.0, 2.0, 5.0), k), V(6.0, 19.0, -11.0).to(V(19.0, 4.0, -5.0), k), 4.0 * k, 1.0 - 0.6 * k);
    });
    bake(file, "hurt", 8, 0.35, false, |p, c| sheet(c, p * 9.0, near, far, -7.0 * (1.0 - p), 0.9));
}

/// Their frames.
pub fn prepare(name: &str, file: &mut crate::ArtFile) {
    let who = match name {
        "guest_lady" | "guest_dowager" => Who::Lady,
        "guest_lord" => Who::Lord,
        "footman" => Who::Footman,
        "manor_cook" => Who::Cook,
        "manor_father" => Who::Master,
        "poltergeist" => {
            file.frames.clear();
            file.clips.clear();
            poltergeist(file);
            alias(file, &[("jump", "idle"), ("fall", "idle"), ("dash", "run")]);
            return;
        }
        _ => return,
    };
    file.frames.clear();
    file.clips.clear();
    let wave = |p: f32| (TAU * p).sin();
    let rest = match who {
        // (To attention: his snuffer upright beside him.)
        Who::Footman => Pose { lean: 0.0, head: 0.0, near: V(4.6, 2.4, 4.6), far: V(-1.6, 1.0, -3.0), held: 88.0, claw: 0.0, ..Pose::default() },
        Who::Cook => Pose { lean: 9.0, head: -4.0, near: V(4.0, -1.0, 6.4), far: V(3.0, -2.0, -6.0), held: -40.0, ..Pose::default() },
        Who::Master => Pose { lean: 9.0, head: -6.0, near: V(6.6, 1.2, 4.2), far: V(0.0, -1.0, -4.0), held: -82.0, claw: 0.0, ..Pose::default() },
        _ => Pose::default(),
    };
    bake(file, "idle", 14, 2.6, true, |p, c| {
        let w = wave(p);
        person(c, who, Pose { sway: TAU * p, lean: rest.lean + 1.0 * w, head: rest.head - 1.5 * w, near: rest.near + V(0.0, 0.25 * w, 0.0), far: rest.far + V(0.0, 0.25 * w, 0.0), ..rest })
    });
    // They walk as if their joints had to be broken loose each step.
    let (long, high, secs) = match who {
        Who::Footman => (4.6, 2.4, 0.86),
        Who::Cook => (5.0, 2.2, 0.95),
        Who::Master => (3.6, 1.6, 1.0),
        _ => (4.8, 2.4, 0.9),
    };
    bake(file, "run", 14, secs, true, |p, c| {
        let w = wave(p);
        let jerk = (TAU * p * 2.0).sin().powi(3);
        let near = if matches!(who, Who::Footman | Who::Master | Who::Cook) { rest.near + V(0.8 * w, 0.4 * jerk, 0.0) } else { V(7.5 + 1.2 * w, 5.0 + 0.8 * jerk, 4.0) };
        let far = if matches!(who, Who::Lady | Who::Lord) { V(8.0 - 1.2 * w, 6.0 - 0.8 * jerk, -3.4) } else { rest.far + V(-2.0 * w, 0.0, 0.0) };
        person(c, who, Pose { sway: TAU * p, lean: rest.lean + 9.0 + 2.0 * jerk, head: rest.head - 8.0 + 4.0 * w, near, far, step: walk(p, long, high), stream: 3.0, gape: 0.35, claw: 0.7, ..rest })
    });
    bake(file, "hurt", 8, 0.34, false, |p, c| {
        let k = 1.0 - ease(0.1, 1.0, p);
        person(c, who, Pose { lean: rest.lean - 20.0 * k, head: rest.head + 16.0 * k, near: rest.near + V(-2.0, 3.0, 2.0) * k, far: rest.far + V(4.0, 5.0, -1.0) * k, gape: 0.15 + 0.6 * k, stream: -3.0 * k, sway: p * 3.0, ..rest })
    });
    match who {
        Who::Lady | Who::Lord => {
            // Round and round: a hand out to the other's hand, one at their
            // back; a rise and a fall to it, three to the bar.
            let hold = if who == Who::Lady { V(6.6, 11.0, -3.0) } else { V(7.4, 6.4, 3.0) };
            bake(file, "waltz", 18, 1.8, true, |p, c| {
                let w = wave(p);
                let beat = (p * 3.0).fract();
                let lift = 0.8 * (std::f32::consts::PI * beat).sin();
                person(c, who, Pose {
                    sway: TAU * p,
                    lean: 1.0 + 2.0 * w,
                    head: 6.0 - 3.0 * w,
                    turn: 8.0 * w,
                    near: V(8.4, 10.6 + 0.6 * w, 5.0),
                    far: hold,
                    sink: -lift * 0.4,
                    step: walk(p, 2.6, 1.4),
                    stream: 2.0 * w,
                    gape: 0.1,
                    ..rest
                })
            });
        }
        _ => {}
    }
    match who {
        Who::Lady => {
            // Sat, her hands out to a fire.
            bake(file, "sit", 14, 3.4, true, |p, c| {
                let w = wave(p);
                person(c, who, Pose { sink: 8.0, lean: 7.0 + w, head: 2.0 - w, near: V(8.6, 4.6 + 0.3 * w, 2.6), far: V(8.8, 4.2 - 0.3 * w, -2.6), claw: 0.5, sway: TAU * p, stream: -3.0, ..rest })
            });
            // Her arms opened to you; round you.
            bake(file, "tell", 12, 0.5, false, |p, c| {
                let k = ease(0.0, 0.8, p);
                person(c, who, Pose { lean: 4.0 - 10.0 * k, head: 4.0 + 10.0 * k, near: rest.near.to(V(2.0, 15.0, 12.0), k), far: rest.far.to(V(12.0, 14.0, -9.0), k), claw: k, gape: 0.15 + 0.7 * k, stream: -2.0 * k, sway: p * 3.0, ..rest })
            });
            bake(file, "lunge", 10, 0.3, false, |p, c| {
                let k = ease(0.0, 0.5, p);
                person(c, who, Pose { lean: -6.0 + 34.0 * k, head: 14.0 - 24.0 * k, near: V(2.0, 15.0, 12.0).to(V(13.0, 9.0, 2.0), k), far: V(12.0, 14.0, -9.0).to(V(13.0, 12.0, -2.0), k), claw: 1.0, gape: 1.0, stream: 8.0 * k, sway: p * 3.0, ..rest })
            });
            bake(file, "clasp", 10, 0.7, true, |p, c| {
                let w = wave(p);
                person(c, who, Pose { lean: 20.0 + w, head: -10.0 + 3.0 * w, near: V(10.0, 8.0, 1.4), far: V(9.6, 11.0, -1.4), claw: 0.8, gape: 0.7, stream: 4.0, sway: TAU * p, ..rest })
            });
        }
        Who::Lord => {
            // He bows, first. Then he's at you.
            bake(file, "tell", 14, 0.55, false, |p, c| {
                let k = ease(0.0, 0.75, p);
                person(c, who, Pose { lean: 4.0 + 44.0 * k, head: 4.0 - 6.0 * k, near: rest.near.to(V(4.0, 4.0, 2.0), k), far: rest.far.to(V(-9.0, 13.0, -6.0), k), step: [(3.4, 0.0), (-3.4, 0.0)], claw: k, sway: p * 2.0, ..rest })
            });
            bake(file, "lunge", 10, 0.3, false, |p, c| {
                let k = ease(0.0, 0.45, p);
                person(c, who, Pose { lean: 48.0 - 24.0 * k, head: -2.0 - 10.0 * k, near: V(-4.0, 10.0, 6.0).to(V(15.0, 8.0, 1.0), k), far: V(-9.0, 13.0, -6.0).to(V(12.0, 12.0, -2.0), k), step: [(7.0 * k, 0.0), (-7.0 * k, 0.6)], sink: 2.2 * k, claw: 1.0, gape: 1.0, stream: 9.0 * k, sway: p * 3.0, ..rest })
            });
        }
        Who::Footman => {
            // The rod drawn back along his shoulder; put out.
            bake(file, "tell", 12, 0.45, false, |p, c| {
                let k = ease(0.0, 0.8, p);
                person(c, who, Pose { lean: -8.0 * k, head: 6.0 * k, near: rest.near.to(V(-3.0, 9.0, 5.0), k), far: rest.far.to(V(7.0, 9.0, 0.0), k), held: 88.0 - 86.0 * k, step: [(3.0 * k + 1.6, 0.0), (-1.8 - 2.4 * k, 0.0)], sway: p, ..rest })
            });
            bake(file, "thrust", 10, 0.3, false, |p, c| {
                let k = ease(0.0, 0.35, p);
                person(c, who, Pose { lean: -8.0 + 30.0 * k, head: 6.0 - 12.0 * k, near: V(-3.0, 9.0, 5.0).to(V(12.0, 9.0, 3.0), k), far: V(7.0, 9.0, 0.0).to(V(9.0, 7.0, 0.0), k), held: 2.0 + 22.0 * k, step: [(4.6 + 3.4 * k, 0.0), (-4.2 - 2.6 * k, 0.4 * k)], sink: 1.8 * k, gape: 0.6 * k, stream: 6.0 * k, sway: p, ..rest })
            });
            // Reaching up with it, to a flame.
            bake(file, "snuff", 14, 0.8, false, |p, c| {
                let k = ease(0.0, 0.45, p) * (1.0 - ease(0.8, 1.0, p));
                person(c, who, Pose { lean: 6.0 * k, head: 18.0 * k, near: rest.near.to(V(7.0, 14.0, 3.0), k), far: rest.far.to(V(6.0, 9.0, 0.0), k), held: 88.0 - 34.0 * k, sway: p, ..rest })
            });
        }
        Who::Cook => {
            // The cleaver, up over his head, and down through the table.
            bake(file, "tell", 14, 0.6, false, |p, c| {
                let k = ease(0.0, 0.8, p);
                person(c, who, Pose { lean: 9.0 - 22.0 * k, head: -4.0 + 14.0 * k, near: rest.near.to(V(-7.0, 20.0, 9.0), k), far: rest.far.to(V(9.0, 8.0, -4.0), k), held: -40.0 + 150.0 * k, gape: 0.15 + 0.8 * k, step: [(1.6 + 2.6 * k, 0.0), (-1.8 - 2.6 * k, 0.0)], sway: p * 2.0, ..rest })
            });
            bake(file, "chop", 10, 0.32, false, |p, c| {
                let k = ease(0.0, 0.4, p);
                person(c, who, Pose { lean: -13.0 + 47.0 * k, head: 10.0 - 24.0 * k, near: V(-7.0, 20.0, 9.0).to(V(12.0, -1.0, 2.0), k), far: V(9.0, 8.0, -4.0).to(V(3.0, 0.0, -6.0), k), held: 110.0 - 145.0 * k, gape: 1.0, step: [(4.2 + 2.6 * k, 0.0), (-4.4 - 1.6 * k, 0.0)], sink: 1.6 * k, sway: p * 2.0, ..rest })
            });
            // His charge: down over his knife, ground along the floor behind
            // him, his head coming up to bellow; and down to it.
            bake(file, "bellow", 24, 0.85, false, |p, c| {
                let back = ease(0.0, 0.28, p);
                let low = ease(0.72, 0.95, p);
                let shake = (p * 90.0).sin() * back * (1.0 - low);
                person(c, who, Pose {
                    lean: 9.0 - 24.0 * back + 50.0 * low,
                    head: -4.0 + 32.0 * back - 44.0 * low + 1.6 * shake,
                    near: rest.near.to(V(-9.0, -3.0, 8.0), back).to(V(-11.0, 1.0, 7.0), low) + V(4.0 * ease(0.3, 0.7, p) * (1.0 - low), 0.0, 0.0),
                    far: rest.far.to(V(8.0, 9.0 + shake, -10.0), back).to(V(11.0, 3.0, -7.0), low),
                    held: -40.0 - 98.0 * back - 6.0 * low,
                    gape: 0.15 + 1.1 * back,
                    claw: back,
                    step: [(1.6 + 4.0 * back, 0.0), (-1.8 - 3.6 * back, 0.0)],
                    sink: 1.0 * back + 2.0 * low,
                    stream: -3.0 * back + 5.0 * low,
                    sway: p * 9.0,
                    ..rest
                })
            });
            // The run: the knife round and round in front of him, over his
            // head and through the floor (a turn: `cook.rs` `HACK`); a
            // stride to a turn.
            bake(file, "frenzy", 12, 0.24, true, |p, c| {
                let w = wave(p);
                let hand = |t: f32| (115.0 - 360.0 * t).to_radians();
                let at = |t: f32| V(4.0 + 9.5 * hand(t).cos(), 9.5 + 10.0 * hand(t).sin(), 7.0);
                person(c, who, Pose {
                    lean: 27.0 - 7.0 * w,
                    head: -20.0 + 10.0 * w,
                    turn: 9.0 * w,
                    near: at(p),
                    far: V(7.0 - 8.0 * w, 9.0 + 5.0 * w, -9.0),
                    held: 115.0 - 360.0 * p,
                    gape: 1.2,
                    claw: 1.0,
                    step: walk(p, 8.4, 4.6),
                    sink: 1.4 + 0.8 * w,
                    stream: 9.0,
                    sway: TAU * p,
                    ..rest
                });
            });
            // The knife in the wall to its handle: a foot up against it, and
            // he hauls, and hauls.
            let caught = Pose { lean: 14.0, head: -8.0, near: V(13.0, 8.0, 4.0), far: V(12.0, 6.0, -2.0), held: 4.0, gape: 0.5, claw: 1.0, step: [(8.0, 0.0), (-3.4, 0.0)], sink: 0.8, ..rest };
            let hauls = |k: f32, p: f32| Pose { lean: 14.0 - 32.0 * k, head: -8.0 + 22.0 * k, sink: 0.8 + 2.4 * k, gape: 0.5 + 0.6 * k, stream: -3.0 * k, sway: p * 6.0, ..caught };
            bake(file, "stuck", 26, 1.4, false, |p, c| {
                let pull = (p * 3.1).fract();
                person(c, who, hauls(ease(0.1, 0.5, pull) * (1.0 - ease(0.75, 1.0, pull)), p))
            });
            // Out, in one.
            bake(file, "wrench", 14, 0.5, false, |p, c| {
                let k = ease(0.1, 0.5, p);
                let out = ease(0.55, 0.85, p);
                let hauled = hauls(k, p);
                person(c, who, Pose { near: hauled.near.to(V(-8.0, 17.0, 8.0), out) + V(0.0, 7.0 * (std::f32::consts::PI * out).sin(), 0.0), far: hauled.far.to(V(-6.0, 9.0, -8.0), out), held: 4.0 + 130.0 * out, turn: 30.0 * out, gape: 1.2, ..hauled })
            });
            // Parried: the knife flung back over his shoulder, and him after
            // it; his arms come down by the end.
            bake(file, "reel", 26, 1.5, false, |p, c| {
                let k = ease(0.0, 0.08, p) * (1.0 - ease(0.72, 1.0, p));
                let w = (p * 16.0).sin() * k * (1.0 - p);
                person(c, who, Pose { lean: 9.0 - 34.0 * k + 6.0 * w, head: -4.0 + 26.0 * k - 6.0 * w, near: rest.near.to(V(-13.0, 6.0, 9.0), k), far: rest.far.to(V(-4.0, 15.0, -11.0), k) + V(0.0, 3.0 * w, 0.0), held: -40.0 - 120.0 * k, gape: 0.15 + 0.9 * k, claw: k, step: [(1.6 + 5.0 * k, 1.4 * k * (1.0 - p)), (-1.8 - 4.0 * k, 0.0)], sink: 1.4 * k, stream: -4.0 * k, sway: p * 6.0, ..rest })
            });
            // A ladle of it out of the pot, and slung.
            bake(file, "scoop", 14, 0.7, false, |p, c| {
                let k = ease(0.0, 0.8, p);
                person(c, who, Pose { lean: 9.0 + 12.0 * k, head: -4.0, near: rest.near.to(V(2.0, -3.0, 7.0), k), far: rest.far.to(V(-7.0, 1.0, -7.0), k), turn: 18.0 * k, held: -40.0, gape: 0.4, sway: p * 2.0, ..rest })
            });
            bake(file, "sling", 10, 0.34, false, |p, c| {
                let k = ease(0.0, 0.45, p);
                person(c, who, Pose { lean: 21.0 - 14.0 * k, head: 0.0, near: V(2.0, -3.0, 7.0), far: V(-7.0, 1.0, -7.0).to(V(11.0, 15.0, -4.0), k), turn: 18.0 - 30.0 * k, held: -40.0, gape: 0.9, sway: p * 2.0, ..rest })
            });
        }
        Who::Master => {
            // At his desk: writing, and stopped, looking at you.
            let sat = Pose { sink: 8.6, lean: 12.0, head: -12.0, step: [(8.4, 0.0), (7.4, 0.0)], near: V(8.0, 4.6, 2.0), far: V(6.6, 4.4, -4.4), held: -90.0, ..rest };
            bake(file, "write", 16, 2.2, true, |p, c| {
                let w = wave(p);
                let nib = (TAU * p * 6.0).sin();
                person(c, who, Pose { near: sat.near + V(1.0 * (p * 2.0 - 1.0) + 0.35 * nib, 0.2 * nib, 0.0), head: sat.head + w, sway: TAU * p, ..sat })
            });
            bake(file, "sit", 12, 3.0, true, |p, c| {
                let w = wave(p);
                person(c, who, Pose { lean: 4.0 + 0.8 * w, head: 6.0 - w, sway: TAU * p, ..sat })
            });
            bake(file, "tell", 12, 0.55, false, |p, c| {
                let k = ease(0.0, 0.8, p);
                person(c, who, Pose { lean: 9.0 - 16.0 * k, head: -6.0 + 8.0 * k, near: rest.near.to(V(-5.0, 16.0, 5.0), k), far: rest.far.to(V(8.0, 6.0, -3.0), k), held: -82.0 + 216.0 * k, gape: 0.15 + 0.4 * k, step: [(1.6 + 2.0 * k, 0.0), (-1.8 - 2.0 * k, 0.0)], sway: p * 2.0, ..rest })
            });
            bake(file, "swing", 10, 0.3, false, |p, c| {
                let k = ease(0.0, 0.4, p);
                person(c, who, Pose { lean: -7.0 + 30.0 * k, head: 2.0 - 12.0 * k, near: V(-5.0, 16.0, 5.0).to(V(12.0, 5.0, 2.0), k), far: V(8.0, 6.0, -3.0).to(V(-2.0, 2.0, -6.0), k), held: 134.0 - 150.0 * k, gape: 0.8, step: [(3.6 + 3.0 * k, 0.0), (-3.8 - 2.0 * k, 0.3 * k)], sink: 1.2 * k, stream: 5.0 * k, sway: p * 2.0, ..rest })
            });
            // The bell he rings for the servants.
            bake(file, "ring", 14, 0.7, true, |p, c| {
                let shake = (TAU * p * 3.0).sin();
                person(c, who, Pose { lean: -2.0, head: 14.0, far: V(5.0 + 1.6 * shake, 19.0, -4.0), gape: 0.5, sway: TAU * p, ..rest })
            });
        }
    }
    alias(file, &[("jump", "idle"), ("fall", "idle"), ("dash", "run")]);
}

fn alias(file: &mut crate::ArtFile, names: &[(&str, &str)]) {
    for (name, of) in names {
        let of = file.clips[*of].clone();
        file.clips.insert((*name).into(), of);
    }
}
