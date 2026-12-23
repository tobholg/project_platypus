//! Rats, modelled: a hunched back over big haunches, falling away to a
//! low wedge of a head, long yellow teeth, thin bare hands and long hind
//! feet. They bound: the hind feet land past where the hands were, the
//! back bows, then throws the whole length of it out ahead.
//!
//! In its art's pixels (x from the left, y up from the ground); a body
//! drawn by its spine (`body::spine`) is cut from its columns, so its
//! rump, its shoulders and its head stay where `spine` says they are.

use std::f32::consts::TAU;

use super::{Clay, V, bake, ease, joint, stride};

const FUR: &str = "abcdf";
const BACK: &str = "aabbcdf";
const HAUNCH: &str = "abccddf";
const BELLY: &str = "abbc";
const SKIN: &str = "ptP";
const EAR: &str = "peE";

#[derive(Clone, Copy, Default)]
struct Pose {
    /// Its feet, from where they stand (near hand, far hand, near foot, far
    /// foot): ahead, up.
    feet: [(f32, f32); 4],
    /// Its back bowed (+) or stretched (-), its rump and shoulders up.
    bow: f32,
    rump: f32,
    chest: f32,
    /// Its head: ahead, up, turned (nose up +, degrees); its jaws open.
    head: (f32, f32, f32),
    gape: f32,
    /// Its whiskers and nose, twitched; its ears laid back; a breath.
    sniff: f32,
    ears: f32,
    breath: f32,
    tail: f32,
}

/// How big it's drawn: its measures here are a smaller rat's.
const BIG: f32 = 1.2;

fn rat(clay: &mut Clay, feet: (f32, f32), tail: bool, sick: bool, p: Pose) {
    let mid = clay.mid;
    clay.grow(BIG, V(feet.0 - mid.0, mid.1 - feet.1, 0.0));
    // (Its box's middle is its body's, or its head's: x is counted from
    // where that puts it.)
    let shift = feet.0 - if tail { 22.0 } else { 32.0 };
    let at = |x: f32, y: f32, z: f32| V(x + shift - mid.0, y + mid.1 - feet.1, z);
    let turn = |v: V| V(v.0, v.1, v.2);
    let hip = at(13.6 + 0.8 * p.bow, 7.0 + p.rump, 0.0);
    let shoulder = at(25.4 - 0.8 * p.bow, 6.6 + p.chest, 0.0);
    let hump = at(18.2, 8.6 + 1.7 * p.bow + 0.5 * (p.rump + p.chest) + 0.25 * p.breath, 0.0);
    // Its legs, the far ones first.
    for (i, z) in [(1usize, -2.4f32), (3, -2.8), (0, 2.6), (2, 3.0)] {
        let far = z < 0.0;
        let (fur, skin) = if far { ("aab", "ppt") } else { (FUR, SKIN) };
        let (dx, dy) = p.feet[i];
        if i < 2 {
            // A hand: a short arm, its elbow back, long thin fingers.
            let from = shoulder + V(0.3, -1.6, z);
            let hand = at(27.2 + dx, 0.9 + dy, z);
            let (elbow, hand) = joint(from, hand, 3.4, 3.9, V(-1.0, -0.2, 0.0));
            clay.limb(from, elbow, 1.6, 1.1, fur);
            clay.limb(elbow, hand, 0.95, 0.6, skin);
            let droop = if dy > 0.6 { -0.9 } else { 0.0 };
            clay.line(hand, hand + V(2.0, droop, 0.0), 0.5, if far { 't' } else { 'P' });
        } else {
            // A foot: a great haunch, a shin, the long foot flat (its heel
            // up as it pushes off).
            let from = hip + V(0.4, -0.6, z);
            let toe = at(16.2 + dx, 0.6 + dy, z);
            let push = ease(0.0, 5.0, -dx) + 0.25 * dy.min(2.0);
            let heel = toe + V(-3.6 + 1.3 * push, 0.5 + 2.4 * push, 0.0);
            let (knee, heel) = joint(from, heel, 4.4, 4.2, V(1.0, 0.35, 0.0));
            clay.limb(from, knee, if far { 2.6 } else { 3.3 }, 1.7, if far { fur } else { HAUNCH });
            clay.limb(knee, heel, 1.35, 0.8, fur);
            clay.limb(heel, heel.to(toe, 0.9), 0.7, 0.6, skin);
            clay.line(toe - V(1.0, 0.0, 0.0), toe + V(0.8, -0.1, 0.0), 0.7, if far { 't' } else { 'P' });
        }
    }
    // Its body.
    let deep = 0.22 * p.breath;
    clay.limb(hip, hump, 3.9, 4.1 + deep, BACK);
    clay.limb(hump, shoulder, 4.1 + deep, 3.1, BACK);
    clay.limb(hip + V(1.5, -2.2, 0.6), shoulder + V(-1.0, -1.6, 0.6), 2.2, 2.0 + deep, BELLY);
    // (Its hair in spikes along its back, clumped and wet; ribs; bare
    // sores.)
    for (i, x) in [0.0f32, 0.17, 0.33, 0.5, 0.68, 0.86].iter().enumerate() {
        let on = if *x < 0.4 { hip.to(hump, x / 0.4) } else { hump.to(shoulder, (x - 0.4) / 0.6) };
        let top = on + V(-0.4, 3.7 - 0.6 * x, 0.0);
        clay.line(top, top + V(-1.5, 0.75 + 0.35 * (i % 2) as f32, 0.0), 0.2, if i % 2 == 0 { 'c' } else { 'b' });
    }
    for i in 0..3 {
        let rib = shoulder + V(-3.0 - 1.9 * i as f32, 0.4 + 0.2 * i as f32, 4.2);
        clay.line(rib, rib + V(-0.5, -2.2, 0.0), 0.4, 'b');
    }
    let sores: &[(f32, f32)] = if sick { &[(2.0, 0.6), (8.6, 1.6)] } else { &[(3.2, 1.8)] };
    for (x, y) in sores {
        clay.dot(turn(hip + V(*x, *y, 4.6)), 's');
        clay.dot(turn(hip + V(*x + 1.0, *y, 4.6)), 'S');
    }
    // Its neck and its head: a wedge, carried low.
    let skull = at(30.6 + p.head.0, 7.4 + p.chest * 0.7 + p.head.1, 0.6);
    clay.limb(shoulder + V(0.4, 0.5, 0.0), skull, 3.0, 2.5, BACK);
    let head = |v: V| skull + v.pitch(p.head.2);
    for z in [-1.7f32, 1.7] {
        let root = head(V(-0.9, 1.7, z));
        let tip = head(V(-1.9 - 1.3 * p.ears, 5.0 - 1.6 * p.ears, z * 1.3));
        clay.limb(root, tip, 1.1, 1.25, if z < 0.0 { "ppe" } else { EAR });
        clay.dot(tip + V(-0.9, 0.5, 1.6), 'a');
    }
    clay.limb(head(V(0.0, 0.0, 0.0)), head(V(2.6, -0.3, 0.0)), 2.7, 2.1, FUR);
    let nose = V(7.0, -1.0 + 0.3 * p.sniff, 0.0);
    clay.limb(head(V(2.6, -0.4, 0.0)), head(nose), 2.0, 0.85, FUR);
    clay.dot(head(nose + V(0.9, 0.3, 1.0)), 'P');
    let jaw = |v: V| head((v - V(1.4, -1.6, 0.0)).pitch(-46.0 * p.gape) + V(1.4, -1.6, 0.0));
    clay.limb(jaw(V(1.6, -1.8, 0.0)), jaw(V(5.0, -2.2, 0.0)), 0.95, 0.5, BELLY);
    if p.gape > 0.25 {
        clay.limb(head(V(3.2, -1.5, 0.6)), jaw(V(3.6, -1.6, 0.6)), 0.9, 0.7, "rrs");
        clay.line(jaw(V(4.9, -1.7, 1.2)), jaw(V(5.0, -0.4, 1.2)), 0.6, 'w');
    }
    // (Its teeth: long, yellow, always showing.)
    let tooth = head(V(6.3, -1.7, 1.4));
    clay.line(tooth, tooth - V(0.1, 1.4, 0.0), 0.6, 'w');
    let eye = head(V(2.3, 0.7, 2.6));
    clay.dot(eye, 'k');
    clay.dot(eye + V(-1.0, 0.0, 0.0), 'a');
    clay.dot(eye + V(0.0, 1.0, 0.0), 'a');
    // Its whiskers (dark, along its cheek: longer, they'd be outlined).
    for (i, up) in [0.9f32, -0.5].iter().enumerate() {
        let from = head(V(6.0, -0.6, 1.6));
        let w = V(-1.6, up * 0.6 + 0.6 * p.sniff * if i == 0 { 1.0 } else { -1.0 }, 1.0);
        clay.dot(from + w, 'a');
    }
    if tail {
        // (Not drawn by a spine: its tail with the rest, in a wave.)
        let mut a = hip + V(-3.4, 0.2, 0.0);
        for i in 0..7 {
            let k = i as f32 / 6.0;
            let b = a + V(-1.7, -0.9 + 1.3 * k + 0.9 * (p.tail - 2.2 * k).sin(), 0.0);
            clay.limb(a, b, 1.05 - 0.55 * k, 0.95 - 0.55 * k, if i % 2 == 0 { "tPP" } else { "ptt" });
            a = b;
        }
    }
}

/// Bounding, at `p` of a stride.
fn bound(p: f32) -> Pose {
    let a = TAU * p;
    // (Hands down from 0, feet from 0.46; each pair's a little apart.)
    let hand = |o: f32| stride(p - o, 0.30, 5.0, 3.2);
    let foot = |o: f32| {
        let (x, y) = stride(p - o, 0.34, 5.6, 3.0);
        (x + 0.6, y)
    };
    Pose {
        feet: [hand(0.0), hand(0.09), foot(0.47), foot(0.55)],
        // (Bowed as the feet come through under it, long as they push off.)
        bow: 0.35 + 0.95 * (a - TAU * 0.40).cos(),
        rump: 1.3 * (a - TAU * 0.18).cos(),
        chest: 1.2 * (a - TAU * 0.76).cos(),
        head: (0.6 * (a - TAU * 0.9).cos(), 0.0, 5.0 * (a - TAU * 0.80).cos()),
        gape: 0.12,
        ears: 0.6,
        sniff: 0.0,
        breath: 0.0,
        tail: a,
    }
}

/// Creeping: one foot, then another, belly low.
fn creep(p: f32) -> Pose {
    let step = |o: f32| stride(p - o, 0.62, 2.6, 1.6);
    let a = TAU * p;
    Pose {
        feet: [step(0.0), step(0.5), step(0.72), step(0.22)],
        bow: 0.25 + 0.12 * (a * 2.0).cos(),
        rump: -0.6 + 0.3 * (a * 2.0).cos(),
        chest: -0.9 + 0.3 * (a * 2.0 + 1.2).cos(),
        head: (0.5 * a.sin(), -0.4, -3.0 + 3.0 * a.cos()),
        sniff: (a * 3.0).sin(),
        ears: 0.2,
        tail: a,
        ..Pose::default()
    }
}

pub fn prepare(name: &str, file: &mut crate::ArtFile) {
    let (tail, sick) = match name {
        "rat_lithe" => (false, false),
        "rat" => (true, false),
        "plague_rat" => (true, true),
        _ => return,
    };
    let feet = file.feet;
    file.frames.clear();
    file.clips.clear();
    let mut clip = |clip: &str, n: usize, secs: f32, looping: bool, pose: &dyn Fn(f32) -> Pose| {
        bake(file, clip, n, secs, looping, |p, c| rat(c, feet, tail, sick, pose(p)));
    };
    clip("run", 15, 0.25, true, &bound);
    clip("stalk", 18, 0.5, true, &creep);
    // Still, but never quite: breathing fast, sniffing, its head up to
    // look and down again.
    clip("idle", 36, 2.4, true, &|p| {
        let look = ease(0.45, 0.52, p) * (1.0 - ease(0.82, 0.90, p));
        let sniffs = if (0.1..0.4).contains(&p) || look > 0.9 { (TAU * p * 14.0).sin() } else { 0.0 };
        Pose { bow: 0.45, breath: (TAU * p * 5.0).sin(), head: (0.5 * look, 1.8 * look, 14.0 * look - 4.0), chest: 0.5 * look, sniff: sniffs, tail: TAU * p, ..Pose::default() }
    });
    // Leaping: thrown out long, hands reaching, jaws wide.
    clip("jump", 8, 0.2, false, &|p| {
        let e = ease(0.0, 0.7, p);
        Pose {
            feet: [(3.0 + 2.6 * e, 3.0 + 2.6 * e), (2.0 + 2.4 * e, 2.2 + 2.2 * e), (-4.0 - 3.0 * e, 0.4 + 1.4 * e), (-3.0 - 3.0 * e, 0.8 + 1.4 * e)],
            bow: 0.4 - 0.9 * e,
            chest: 1.4 * e,
            head: (1.0 * e, 0.4, 9.0 * e),
            gape: e,
            ears: 1.0,
            tail: 1.0,
            ..Pose::default()
        }
    });
    clip("fall", 10, 0.3, true, &|p| {
        let w = (TAU * p).sin();
        Pose { feet: [(2.6 + 0.8 * w, 1.6), (1.4 - 0.8 * w, 1.9), (-0.6 - 0.9 * w, 1.6), (0.6 + 0.9 * w, 2.0)], bow: 0.5, head: (0.0, 0.0, -10.0), gape: 0.4, ears: 0.8, tail: TAU * p, ..Pose::default() }
    });
    clip("hurt", 8, 0.2, false, &|p| {
        let e = 1.0 - ease(0.2, 1.0, p);
        Pose { feet: [(2.0 * e, 2.0 * e), (0.0, 0.6 * e), (1.0 * e, 0.0), (0.0, 0.0)], bow: 0.4 + 1.1 * e, head: (-1.2 * e, 1.6 * e, 26.0 * e), gape: e, ears: 1.0, ..Pose::default() }
    });
    // Gnawing: head down in it, tearing.
    clip("nibble", 20, 0.9, true, &|p| {
        let tug = ease(0.62, 0.72, p) * (1.0 - ease(0.84, 1.0, p));
        let chew = (TAU * p * 5.0).sin();
        Pose { bow: 0.75, rump: 0.4, chest: -1.2, head: (-0.4 - 1.4 * tug, -2.4 + 1.2 * tug, -22.0 + 16.0 * tug), gape: 0.35 + 0.3 * chew * (1.0 - tug), ears: 0.3, breath: chew, tail: TAU * p, ..Pose::default() }
    });
}
