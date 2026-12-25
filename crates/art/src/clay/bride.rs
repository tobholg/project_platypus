//! The bride, modelled: a narrow bodice, a gown that falls from it in
//! folds to a torn hem, long bare arms with fingers too long, black hair,
//! a crown of dead roses, and a veil of gauze over a face that's better
//! covered. She hangs a little off the ground: no feet. Seen from ahead
//! and to one side. (Her train and the long veil behind her are cloth:
//! custom/bride.rs.)

use std::f32::consts::TAU;

use super::{Clay, V, bake, ease, joint};

const GOWN: &str = "abcdef";
const SKIN: &str = "opqrs";
const HAIR: &str = "hij";
const GAUZE: &str = "uvw";

/// How she holds herself (in her own space: x ahead of her, z her left,
/// toward you; her hips at 0, the ground 28 under).
#[derive(Clone, Copy)]
struct Pose {
    /// Leaning ahead (degrees), her head tipped back on top of that, turned.
    lean: f32,
    head: f32,
    turn: f32,
    /// Her hands (the near one, the far), and how spread their fingers are.
    near: V,
    far: V,
    claw: f32,
    /// The way her fingers point.
    point: V,
    /// Her veil (0 down over her face, 1 thrown back), her mouth (0..1).
    veil: f32,
    gape: f32,
    /// Her gown: streaming behind her (cells), flared, when it sways.
    stream: f32,
    flare: f32,
    sway: f32,
    rise: f32,
    /// She carries her flowers.
    flowers: bool,
    /// Her eyes, burning through her veil (0..1).
    burn: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Pose {
            lean: 2.0,
            head: -4.0,
            turn: 0.0,
            near: V(5.0, 4.6, 1.2),
            far: V(5.2, 4.2, -1.0),
            claw: 0.0,
            point: V(0.3, -1.0, 0.0),
            veil: 0.0,
            gape: 0.0,
            stream: 1.5,
            flare: 1.0,
            sway: 0.0,
            rise: 0.0,
            flowers: false,
            burn: 0.0,
        }
    }
}

/// How far round she's turned to you (degrees).
const YAW: f32 = 38.0;
/// Her gown's rings: how far down, how wide; and how many folds round it.
const RINGS: [(f32, f32); 7] = [(2.6, 2.6), (-1.0, 3.8), (-6.0, 5.5), (-11.5, 7.3), (-17.0, 9.3), (-22.5, 11.8), (-27.5, 14.4)];
const ROUND: usize = 36;
const FOLDS: f32 = 9.0;

fn bride(clay: &mut Clay, p: Pose) {
    let view = |v: V| {
        let v = v.yaw(YAW + p.turn) + V(0.0, p.rise, 0.0);
        // (Tipped toward you a little.)
        let (s, c) = 6f32.to_radians().sin_cos();
        V(v.0, v.1 * c - v.2 * s, v.1 * s + v.2 * c)
    };
    // (What's over her waist leans.)
    let up = |v: V| view(v.pitch(-p.lean));
    // Her gown: rings of cloth, folded, each further down swaying more.
    let ring = |r: usize, i: usize| {
        let (y, wide) = RINGS[r];
        let down = r as f32 / (RINGS.len() - 1) as f32;
        let a = TAU * i as f32 / ROUND as f32;
        let fold = 1.0 + 0.22 * down * (a * FOLDS + (a * 2.0).sin() * 1.4 + p.sway * 0.6).sin();
        let wide = wide * fold * (1.0 + (p.flare - 1.0) * down);
        // (Its hem in tatters.)
        let torn = if r + 1 == RINGS.len() { ((i * 7919) % 13) as f32 / 13.0 * 6.0 } else { 0.0 };
        let lag = down * down;
        let drift = -p.stream * lag + (p.sway - down * 2.2).sin() * 1.1 * lag;
        let lift = (p.stream.abs() * 0.32 + (p.flare - 1.0) * 5.0) * lag;
        let hang = V(a.cos() * wide + drift, y + torn + lift, a.sin() * wide * 0.9);
        // (Its top goes with her waist.)
        let lean = -p.lean * (1.0 - down * 2.5).max(0.0);
        view(hang.pitch(lean))
    };
    for r in 0..RINGS.len() - 1 {
        // (Darker toward the ground, and there going to nothing.)
        let ramp = [GOWN, GOWN, GOWN, "abcde", "aabcde", "aabcd"][r];
        clay.sieve(r + 2 == RINGS.len());
        for i in 0..ROUND {
            let (a, b, c, d) = (ring(r, i), ring(r, i + 1), ring(r + 1, i + 1), ring(r + 1, i));
            clay.skin(a, b, c, ramp);
            clay.skin(a, c, d, ramp);
        }
    }
    clay.sieve(false);
    // Her bodice: a waist drawn in tight, her ribs, her shoulders bare.
    clay.limb(up(V(0.0, 1.6, 0.0)), up(V(0.2, 5.2, 0.0)), 2.7, 2.3, GOWN);
    clay.limb(up(V(0.2, 5.2, 0.0)), up(V(0.5, 10.2, 0.0)), 2.3, 3.1, GOWN);
    clay.limb(up(V(0.3, 12.4, -2.6)), up(V(0.3, 12.4, 2.6)), 1.5, 1.5, SKIN);
    clay.limb(up(V(0.3, 12.4, 0.0)), up(V(0.7, 16.6, 0.0)), 1.3, 1.15, SKIN);
    // (Its lacing.)
    for y in [3.6, 5.6, 7.6, 9.6] {
        clay.dot(up(V(2.9, y, 0.6)) + V(0.0, 0.0, 1.2), 'b');
    }
    // Her head, on her neck.
    let neck = V(0.7, 16.0, 0.0);
    let head = |v: V| up(neck + v.pitch(p.head));
    // Hair, down her back and over her far shoulder.
    clay.limb(head(V(-1.0, 5.4, 0.0)), head(V(-2.4, 0.5, 0.0)), 3.1, 2.6, HAIR);
    clay.limb(head(V(-2.4, 0.5, 0.0)), up(V(-3.8 - p.stream * 0.25, 7.0, 0.4)), 2.5, 1.2, HAIR);
    for side in [-1.0f32, 1.0] {
        clay.limb(head(V(0.0, 5.6, 2.3 * side)), head(V(-0.4, -1.4, 2.8 * side)), 1.1, 0.8, HAIR);
        clay.limb(head(V(-0.4, -1.4, 2.8 * side)), up(V(0.4 - p.stream * 0.1, 8.0, 3.1 * side)), 0.9, 0.5, HAIR);
    }
    // Her face: a skull with skin on it. The jaw drops, and goes on dropping.
    clay.limb(head(V(0.5, 4.7, 0.0)), head(V(0.8, 3.6, 0.0)), 2.95, 2.6, SKIN);
    let drop = 3.4 * p.gape;
    clay.limb(head(V(1.2, 2.0, 0.0)), head(V(1.5, 1.0 - drop, 0.0)), 1.75, 1.25, SKIN);
    if p.veil > 0.25 {
        for side in [-1.0f32, 1.0] {
            let eye = head(V(2.75, 4.3, 1.45 * side));
            for (dx, dy) in [(0.0, 0.0), (0.0, -1.0), (0.0, 0.9)] {
                clay.dot(eye + V(dx - 0.4, dy, 0.9), 'x');
            }
            clay.dot(eye + V(0.1, -0.2, 1.8), 'k');
            // (Black, run down her cheeks.)
            clay.line(eye + V(0.1, -2.0, 0.6), eye + V(0.0, -3.4 - drop * 0.4, 0.6), 1.0, 'y');
        }
        let lip = head(V(2.6, 1.7, 0.2));
        clay.limb(lip + V(0.0, 0.0, 1.2), head(V(2.5, 1.5 - drop * 0.95, 0.2)) + V(0.0, 0.0, 1.2), 0.45 + 0.6 * p.gape, 0.35 + 0.65 * p.gape, "x");
    }
    // Her crown: roses, long dead.
    for i in 0..13 {
        let a = TAU * i as f32 / 13.0;
        let at = head(V(0.0 + a.cos() * 3.1, 6.3 + 0.35 * (a * 3.0).sin(), a.sin() * 3.1));
        if i % 2 == 0 {
            clay.limb(at + V(0.0, 0.5, 0.0), at + V(0.0, 0.5, 0.0), 1.25, 1.25, "llmn");
        } else {
            clay.line(at, at + V(0.0, 1.8, 0.0), 0.6, 'G');
            clay.dot(at, 'g');
        }
    }
    // Her arms.
    for side in [1.0f32, -1.0] {
        let hand = if side > 0.0 { p.near } else { p.far };
        let sh = V(0.3, 12.2, 3.3 * side);
        let (elbow, wrist) = joint(sh, hand, 8.8, 9.2, V(-0.7, -0.8, 0.9 * side));
        clay.limb(up(sh), up(sh.to(elbow, 0.55)), 1.5, 1.35, GOWN);
        clay.limb(up(sh.to(elbow, 0.55)), up(elbow), 1.0, 0.9, SKIN);
        clay.limb(up(elbow), up(wrist), 0.95, 0.7, SKIN);
        // (Lace, hanging in rags off her elbow.)
        let rag = up(elbow);
        for (n, dx) in [(5.0, -1.2), (3.6, 0.2), (4.4, 1.2)] {
            clay.line(rag + V(dx, 0.0, 0.4), rag + V(dx - p.stream * 0.35, -n + p.stream * 0.2, 0.4), 0.5, if dx > 0.0 { 'd' } else { 'c' });
        }
        // Her fingers: long, and spread, claws.
        let way = p.point.unit();
        let across = way.cross(V(0.0, 0.0, 1.0)).unit();
        let long = 3.2 + 1.8 * p.claw;
        for (n, f) in [-1.0f32, -0.3, 0.35, 1.0].into_iter().enumerate() {
            let tip = wrist + (way + across * (f * (0.18 + 0.62 * p.claw)) + V(0.0, 0.0, f * 0.25)).unit() * (long - 0.4 * (n as f32 - 1.5).abs());
            clay.line(up(wrist), up(tip), 0.8, if n % 2 == 0 { 'r' } else { 'q' });
            if p.claw > 0.4 {
                clay.dot(up(tip), 's');
            }
        }
    }
    // Her flowers: a bunch of the same roses, in her near hand.
    if p.flowers {
        let (_, wrist) = joint(V(0.3, 12.2, 3.3), p.near, 8.8, 9.2, V(-0.7, -0.8, 0.9));
        let at = up(wrist + V(0.8, 1.4, 0.4));
        for (x, y) in [(-0.6, -3.2), (0.3, -3.8), (0.9, -3.0)] {
            clay.line(at, at + V(x, y, 1.4), 1.4, 'g');
        }
        for (i, (x, y)) in [(-1.7, 0.4), (0.0, 1.3), (1.7, 0.6), (-0.8, -0.8), (1.0, -0.7)].into_iter().enumerate() {
            let b = at + V(x, y, 1.6);
            clay.limb(b, b, 1.15, 1.15, if i == 1 { "mnn" } else { "llmn" });
        }
    }
    // Her veil's front: gauze (every other pixel) from her crown down over
    // her face to her breast; thrown back, it stands up off her brow.
    clay.sieve(true);
    let brow = |a: f32| head(V(a.cos() * 3.3, 6.2, a.sin() * 3.3));
    let edge = |a: f32| {
        let down = up(V(1.6 + a.cos() * 4.0 - p.stream * 0.1, 8.4 + 0.5 * (a * 5.0 + p.sway).sin(), a.sin() * 4.6));
        let back = head(V(-3.0 + a.cos() * 1.0, 12.5, a.sin() * 5.2));
        // (Up and over, not through her.)
        down.to(back, p.veil) + V(5.0 * (p.veil * std::f32::consts::PI).sin(), 0.0, 1.0)
    };
    let n = 10;
    for i in 0..n {
        let at = |i: usize| (-100.0 + 200.0 * i as f32 / n as f32).to_radians();
        let (a, b) = (at(i), at(i + 1));
        // (Out over her nose, then down.)
        let mid = |a: f32| brow(a).to(edge(a), 0.45) + V(a.cos() * 1.3 * (1.0 - p.veil), 0.0, 0.8);
        for (p0, p1, q1, q0) in [(brow(a), brow(b), mid(b), mid(a)), (mid(a), mid(b), edge(b), edge(a))] {
            clay.skin(p0, p1, q1, GAUZE);
            clay.skin(p0, q1, q0, GAUZE);
        }
    }
    clay.sieve(false);
    // Behind it, all you see of her: two lights.
    if p.veil <= 0.25 {
        for side in [-1.0f32, 1.0] {
            let eye = head(V(2.8, 4.3 - 1.2 * p.burn, (1.2 + 0.9 * p.burn) * side)) + V(0.0, 0.0, 5.0);
            // (Burning: in the dark of their holes, and running up off them.)
            if p.burn > 0.3 {
                for (dx, dy) in [(-1.0, 0.0), (0.0, -1.0), (1.0, 0.0), (-1.0, 1.0), (1.0, 1.0), (0.0, 2.0)] {
                    clay.dot(eye + V(dx, dy, -0.3), 'x');
                }
            }
            clay.dot(eye, 'K');
            for (from, dy) in [(0.3, 1.0), (0.7, 2.0), (0.9, 3.0)] {
                if p.burn > from {
                    clay.dot(eye + V(0.0, dy, 0.0), 'K');
                }
            }
        }
    }
}

/// Her frames: every clip she moves by.
pub fn prepare(name: &str, file: &mut crate::ArtFile) {
    if name != "ghost_bride" {
        return;
    }
    file.frames.clear();
    file.clips.clear();
    let swing = |p: f32| TAU * p;
    // Waiting, drifting: her hands together, her flowers in them.
    bake(file, "float", 18, 2.6, true, |p, c| {
        let w = swing(p).sin();
        bride(c, Pose { sway: swing(p), rise: 0.5 * w, head: -6.0 + 2.0 * w, flowers: true, ..Pose::default() })
    });
    bake(file, "glide", 12, 0.9, true, |p, c| {
        let w = swing(p).sin();
        bride(c, Pose { lean: 13.0, head: 8.0, stream: 7.0, sway: swing(p), near: V(3.4, 4.0 + w, 4.0), far: V(4.2, 4.4 - w, -3.0), point: V(-0.2, -1.0, 0.0), claw: 0.25, ..Pose::default() })
    });
    // Drawn back to strike, one hand high behind her, her claws out.
    bake(file, "draw", 12, 0.36, false, |p, c| {
        let k = ease(0.0, 0.8, p);
        let rest = Pose::default();
        bride(c, Pose { lean: 4.0 - 20.0 * k, head: -4.0 + 16.0 * k, turn: 14.0 * k, near: rest.near.to(V(-10.0, 21.0, 8.0), k), far: rest.far.to(V(11.0, 9.0, -6.0), k), point: V(0.5, 1.0 - 0.3 * k, 0.0), claw: k, stream: 1.5 - 3.5 * k, sway: p * 2.0, gape: 0.0, ..rest })
    });
    bake(file, "poise", 8, 0.2, true, |p, c| {
        let w = swing(p).sin();
        bride(c, Pose { lean: -16.0, head: 12.0, turn: 14.0, near: V(-10.0 + 0.3 * w, 21.0, 8.0), far: V(11.0, 9.0 + 0.3 * w, -6.0), point: V(0.5, 0.7, 0.0), claw: 1.0, stream: -2.0, sway: 2.0 + w * 0.3, ..Pose::default() })
    });
    bake(file, "rake", 10, 0.3, true, |p, c| {
        let w = swing(p).sin();
        bride(c, Pose { lean: 46.0, head: 30.0, stream: 17.0, sway: swing(p), near: V(12.0, 19.0 + 0.6 * w, 3.0), far: V(14.0, 15.0 - 0.6 * w, -3.0), point: V(1.0, 0.25, 0.0), claw: 1.0, veil: 0.0, ..Pose::default() })
    });
    // Her veil, lifted: slowly, both hands.
    bake(file, "lift", 22, 1.0, false, |p, c| {
        let (reach, k) = (ease(0.0, 0.28, p), ease(0.28, 0.92, p));
        let at = |z: f32| V(5.0, 4.6, z).to(V(4.8, 9.6, 3.6 * z), reach).to(V(1.8, 25.0, 4.4 * z), k);
        bride(c, Pose { lean: 2.0 - 6.0 * k, head: -4.0 + 8.0 * k, near: at(1.2), far: at(-1.2), point: V(0.1, 1.0, 0.0), claw: 0.2, veil: k, gape: 0.15 * k, sway: p * 4.0, ..Pose::default() })
    });
    bake(file, "wail", 10, 0.18, true, |p, c| {
        let w = swing(p).sin();
        bride(c, Pose { lean: -9.0 + 1.2 * w, head: 20.0 + 1.5 * w, near: V(-6.0, 2.0 + 0.4 * w, 12.0), far: V(11.0, 2.0 - 0.4 * w, -9.0), point: V(0.3, -0.7, 0.0), claw: 1.0, veil: 1.0, gape: 1.0, flare: 1.18 + 0.03 * w, sway: swing(p), stream: 3.0, ..Pose::default() })
    });
    // Her flowers, thrown up.
    bake(file, "toss", 14, 0.55, false, |p, c| {
        let (down, k) = (ease(0.0, 0.35, p), ease(0.45, 0.8, p));
        let near = V(5.0, 4.6, 1.2).to(V(1.0, -1.0, 6.0), down).to(V(4.0, 26.0, 4.0), k);
        bride(c, Pose { lean: 6.0 * down - 14.0 * k, head: 14.0 * k, near, far: V(5.0, 4.6, -1.2).to(V(-3.0, 4.0, -6.0), down), point: V(0.2, 1.0, 0.0), claw: 0.5 * k, sway: p * 3.0, flowers: p < 0.72, ..Pose::default() })
    });
    // Winding up, her train gathered round her; then round and round.
    bake(file, "coil", 12, 0.5, false, |p, c| {
        let k = ease(0.0, 0.9, p);
        bride(c, Pose { lean: 10.0 * k, turn: -70.0 * k, head: -8.0 * k, near: V(5.0, 4.6, 1.2).to(V(4.0, 9.0, -5.0), k), far: V(5.2, 4.2, -1.0).to(V(5.0, 7.0, -6.0), k), flare: 1.0 - 0.22 * k, claw: 0.3, sway: p * 3.0, rise: -1.5 * k, ..Pose::default() })
    });
    bake(file, "whirl", 14, 0.42, true, |p, c| {
        bride(c, Pose { lean: 0.0, turn: 360.0 * p, head: 6.0, near: V(1.0, 13.0, 11.0), far: V(1.0, 13.0, -11.0), point: V(-1.0, 0.0, 0.0), flare: 1.5, claw: 0.6, sway: swing(p), rise: 1.0, ..Pose::default() })
    });
    // Her arms opened to you.
    bake(file, "open", 16, 0.6, false, |p, c| {
        let k = ease(0.0, 0.85, p);
        bride(c, Pose { lean: 2.0 + 5.0 * k, head: -4.0 - 12.0 * k, near: V(5.0, 4.6, 1.2).to(V(-5.0, 15.0, 15.0), k), far: V(5.2, 4.2, -1.0).to(V(15.0, 14.0, -7.0), k), point: V(0.4, 0.9, 0.0), claw: 0.7 * k, sway: p * 3.0, ..Pose::default() })
    });
    bake(file, "clasp", 10, 0.7, true, |p, c| {
        let w = swing(p).sin();
        bride(c, Pose { lean: 20.0, head: 2.0 + 2.0 * w, near: V(11.0, 9.0, 2.6), far: V(10.0, 13.0, -2.4), point: V(-0.4, -0.6, 0.0), claw: 0.8, stream: 6.0, sway: swing(p), veil: 0.6, gape: 0.35, ..Pose::default() })
    });
    // Doubled up, her hands to her face.
    bake(file, "reel", 16, 1.2, true, |p, c| {
        let w = swing(p).sin();
        bride(c, Pose { lean: 34.0 + 3.0 * w, head: -26.0 + 3.0 * w, near: V(5.4, 14.4 + 0.4 * w, 1.8), far: V(5.4, 13.6 + 0.4 * w, -1.6), point: V(0.0, 1.0, 0.0), claw: 0.5, stream: -3.0, sway: swing(p), rise: -2.0 + 0.4 * w, ..Pose::default() })
    });
    // Calling the others in, her face bare to the roof.
    bake(file, "call", 14, 1.1, true, |p, c| {
        let w = swing(p).sin();
        bride(c, Pose { lean: -8.0, head: 26.0 + 2.0 * w, near: V(-4.0, 24.0 + 0.7 * w, 10.0), far: V(9.0, 24.0 - 0.7 * w, -8.0), point: V(0.2, 1.0, 0.0), claw: 0.7, veil: 1.0, gape: 0.55, flare: 1.08, sway: swing(p), ..Pose::default() })
    });
    // Her look: her arms let fall, her head going down on her breast; and,
    // when it's quite still, up, and her eyes with it, burning.
    let look = |down: f32, up: f32, w: f32, sway: f32| Pose {
        lean: 2.0 + 9.0 * down - 3.0 * up,
        head: -4.0 - 32.0 * down + 36.0 * up,
        turn: 26.0 * up,
        near: V(5.0, 4.6, 1.2).to(V(2.0, -5.0 + 0.3 * w, 5.6), down),
        far: V(5.2, 4.2, -1.0).to(V(3.4, -5.0 - 0.3 * w, -5.0), down),
        point: V(0.1, -1.0, 0.0),
        claw: 0.25 * down + 0.6 * up,
        burn: up,
        stream: 1.5 - 1.2 * down,
        flare: 1.0 + 0.12 * up,
        sway,
        rise: -1.0 * down + 2.2 * up,
        ..Pose::default()
    };
    bake(file, "look", 24, 1.05, false, |p, c| bride(c, look(ease(0.0, 0.34, p), ease(0.66, 0.96, p), 0.0, p * 1.4)));
    bake(file, "stare", 12, 0.8, true, |p, c| bride(c, look(1.0, 1.0, swing(p).sin(), 1.4 + swing(p))));
    // One hand up, flat, to what's coming: it stops there. The other drawn
    // in at her heart; her head down, looking out from under her crown. (Up
    // it goes, then it's held, shivering.)
    let ward = |k: f32, w: f32, sway: f32| Pose {
        lean: 2.0 - 9.0 * k,
        head: -4.0 - 6.0 * k,
        turn: -8.0 * k,
        near: V(5.0, 4.6, 1.2).to(V(16.2, 17.5 + 0.25 * w, 1.5), k),
        far: V(5.2, 4.2, -1.0).to(V(1.5, 8.0, -4.4), k),
        point: V(0.3, -1.0, 0.0).to(V(0.25, 1.0, 0.0), k),
        claw: 0.9 * k,
        stream: 1.5 + 6.0 * k,
        flare: 1.0 + 0.1 * k,
        sway,
        rise: 1.2 * k,
        ..Pose::default()
    };
    bake(file, "ward", 8, 0.14, false, |p, c| bride(c, ward(ease(0.0, 0.8, p), 0.0, p * 2.0)));
    bake(file, "warding", 12, 0.5, true, |p, c| bride(c, ward(1.0, swing(p).sin(), 2.0 + swing(p))));
    // Spent, after she's struck: hung there by the shoulders, her arms
    // down, getting her breath.
    bake(file, "spent", 16, 1.1, true, |p, c| {
        let w = swing(p).sin();
        bride(c, Pose { lean: 24.0 + 3.0 * w, head: -20.0 - 3.0 * w, near: V(7.0, -4.0 + 0.8 * w, 3.0), far: V(8.0, -3.0 + 0.8 * w, -3.0), point: V(0.1, -1.0, 0.0), claw: 0.35, stream: -1.0, sway: swing(p), rise: -1.6 + 0.7 * w, ..Pose::default() })
    });
    // Crying, by herself: her face in her hands, her shoulders going.
    bake(file, "weep", 24, 2.8, true, |p, c| {
        // (Four catches of it, dying away; then a long breath up.)
        let catch = if p < 0.6 { (TAU * p / 0.15).sin().max(0.0) * (1.0 - 0.9 * p) } else { 0.0 };
        let up = ease(0.6, 0.8, p) - ease(0.82, 1.0, p);
        bride(c, Pose { lean: 17.0 - 4.0 * up + 2.2 * catch, head: -30.0 + 9.0 * up - 3.0 * catch, near: V(5.6, 14.0 + 0.8 * catch + 0.8 * up, 1.7), far: V(5.6, 13.4 + 0.8 * catch + 0.8 * up, -1.5), point: V(0.0, 1.0, 0.0), claw: 0.1, stream: 0.8, sway: swing(p), rise: 0.5 * up - 0.5 * catch, ..Pose::default() })
    });
    // Free: her veil back, her face bare, her hands easy; looking at you.
    bake(file, "freed", 18, 3.4, true, |p, c| {
        let w = swing(p).sin();
        bride(c, Pose { lean: 0.0, head: 2.0 + 1.5 * w, turn: 12.0, near: V(4.0, 2.2 + 0.3 * w, 5.0), far: V(6.0, 3.0 - 0.3 * w, -4.0), point: V(0.4, -0.8, 0.2), veil: 1.0, stream: 1.0, sway: swing(p), rise: 0.4 * w, ..Pose::default() })
    });
    for (name, of) in [("idle", "float"), ("run", "glide"), ("jump", "float"), ("fall", "float"), ("hurt", "reel"), ("dash", "rake")] {
        let of = file.clips[of].clone();
        file.clips.insert(name.into(), of);
    }
}
