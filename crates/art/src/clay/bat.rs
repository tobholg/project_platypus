//! Bats, modelled: a furred barrel of a body, a blunt snout full of
//! needles, tall ears, and wings that are hands: an upper arm, a long
//! forearm, three long fingers with skin stretched between them and back
//! to the hip. On the downstroke the hand's spread and pulls; on the
//! upstroke the wrist folds and the wing's drawn in and up, its fingers
//! trailing the beat. Seen from ahead and to one side.

use std::f32::consts::TAU;

use super::{Clay, V, bake, ease};

const FUR: &str = "abcdf";
const SKIN: &str = "stuvw";
const EAR: &str = "eEE";
const JAW: &str = "abb";

/// How it holds itself.
#[derive(Clone, Copy)]
struct Pose {
    /// Each wing's lift at the arm, and at the hand (degrees over level).
    arm: f32,
    hand: f32,
    /// How folded they are (0 spread, 1 drawn in), how swept back.
    fold: f32,
    sweep: f32,
    /// Its nose up (degrees), its head against its body, its mouth open
    /// (0..1), its ears laid back (0..1), its body's rise (cells).
    pitch: f32,
    head: f32,
    gape: f32,
    ears: f32,
    rise: f32,
    /// How much of the wings trembles (cells), and when.
    shiver: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Pose { arm: 0.0, hand: 0.0, fold: 0.0, sweep: 0.0, pitch: 12.0, head: 0.0, gape: 0.15, ears: 0.0, rise: 0.0, shiver: 0.0 }
    }
}

/// How big, and how it's turned to the viewer (degrees).
#[derive(Clone, Copy)]
struct Make {
    size: f32,
    yaw: f32,
    /// How much longer its ears and fangs are than a small bat's.
    ears: f32,
    fangs: f32,
}

fn bat(clay: &mut Clay, m: Make, p: Pose) {
    // (Its own space to the viewer's: seen from a little over it.)
    let view = |v: V| (v * m.size).pitch(p.pitch).yaw(m.yaw) + V(0.0, p.rise, 0.0);
    let view = |v: V| {
        let v = view(v);
        // (Tipped toward you.)
        let (s, c) = 14f32.to_radians().sin_cos();
        V(v.0, v.1 * c - v.2 * s, v.1 * s + v.2 * c)
    };
    let k = m.size;
    // The wings, the far one first.
    for side in [-1.0f32, 1.0] {
        let out = |lift: f32| V(0.0, lift.to_radians().sin(), side * lift.to_radians().cos());
        let ahead = V(1.0, 0.0, 0.0);
        let (arm, hand) = (out(p.arm), out(p.hand));
        let sh = V(1.6, 1.2, 1.5 * side);
        let back = p.sweep;
        // (Folded, the elbow's back by the hip and the wrist up by the ear.)
        let elbow = sh + arm * (5.2 - 2.6 * p.fold) - ahead * (1.6 + 2.6 * p.fold + 1.4 * back);
        let wrist = elbow + arm * (4.0 - 2.4 * p.fold) + hand * (4.2 - 1.6 * p.fold) + ahead * (3.4 + 1.6 * p.fold - 5.0 * back);
        // Its fingers: from nearly straight on out, round to back.
        let finger = |deg: f32, long: f32| {
            let a = (deg + 46.0 * p.fold + 34.0 * back).to_radians();
            wrist + hand * (a.cos() * long) - ahead * (a.sin() * long)
        };
        let t = p.shiver * side;
        let tips = [finger(4.0, 11.5) + V(0.0, t, 0.0), finger(42.0, 13.6) - V(0.0, t, 0.0), finger(80.0, 12.4) + V(0.0, t, 0.0)];
        let hip = V(-5.6, -0.4, 1.0 * side);
        let [sh, elbow, wrist, hip] = [sh, elbow, wrist, hip].map(view);
        let tips = tips.map(view);
        // Skin: in the crook of the arm, between the fingers (its edge
        // drawn in between them), back to the hip.
        let slack = |a: V, b: V, by: f32| a.to(b, 0.5).to(wrist, by);
        let (m01, m12, m2h) = (slack(tips[0], tips[1], 0.3), slack(tips[1], tips[2], 0.3), tips[2].to(hip, 0.5).to(elbow, 0.3));
        clay.skin(sh, elbow, wrist, SKIN);
        for (a, b, c) in [(wrist, tips[0], m01), (wrist, m01, tips[1]), (wrist, tips[1], m12), (wrist, m12, tips[2]), (wrist, tips[2], elbow), (elbow, tips[2], m2h), (elbow, m2h, hip), (elbow, hip, sh)] {
            clay.skin(a, b, c, SKIN);
        }
        // Its bones, through the skin.
        for tip in tips {
            clay.line(wrist, tip, 0.5, 'o');
        }
        clay.limb(sh, elbow, 1.15 * k, 0.8 * k, FUR);
        clay.limb(elbow, wrist, 0.75 * k, 0.6 * k, "oOO");
        // (The thumb's claw, at the wrist.)
        clay.line(wrist, wrist + V(1.0, 1.6, 0.0) * k, 0.9, 'O');
    }
    // Its body: the rump, the barrel of its chest, a ruff at its neck.
    clay.limb(view(V(-3.4, -0.2, 0.0)), view(V(0.6, 0.3, 0.0)), 1.7 * k, 2.6 * k, FUR);
    clay.limb(view(V(0.6, 0.3, 0.0)), view(V(3.2, 1.1, 0.0)), 2.7 * k, 2.1 * k, FUR);
    for side in [-1.0, 1.0] {
        let hip = V(-4.0, -0.8, 0.9 * side);
        clay.line(view(hip), view(hip + V(-2.2, -1.2, 0.2 * side)), 0.4, 'o');
    }
    // Its head.
    let skull = V(4.9, 2.6, 0.0);
    let head = |v: V| view(skull + v.pitch(p.head));
    for side in [-1.0f32, 1.0] {
        // (An ear: a tall cup, its inside to you.)
        let tall = 7.4 * m.ears * (1.0 - 0.35 * p.ears);
        let lean = -0.6 - 3.4 * p.ears;
        let (root, tip) = (V(-0.5, 1.5, 1.5 * side), V(lean, 1.4 + tall, 3.5 * side));
        let (f, b) = (root + V(1.2, -0.4, 1.5 * side), root + V(0.2, 0.7, -1.0 * side));
        clay.skin(head(f), head(b), head(tip), "cdd");
        let mid = (f + b) * 0.5;
        clay.skin(head(f.to(mid, 0.2) + V(0.2, 0.0, 0.1)), head(b.to(mid, 0.35) + V(0.2, 0.0, 0.1)), head(tip.to(mid, 0.25) + V(0.2, 0.0, 0.1)), EAR);
    }
    clay.limb(head(V(0.0, 0.0, 0.0)), head(V(1.2, -0.1, 0.0)), 2.75 * k, 2.2 * k, FUR);
    // The upper jaw, the snout turned up at its end; the lower, dropped.
    clay.limb(head(V(1.8, -0.4, 0.0)), head(V(4.0, -0.2, 0.0)), 1.7 * k, 1.25 * k, FUR);
    clay.dot(head(V(5.0, 0.5, 0.0)) + V(0.0, 0.0, 1.0), 'E');
    let jaw = |v: V| head((v - V(0.6, -0.7, 0.0)).pitch(-42.0 * p.gape) + V(0.6, -0.7, 0.0));
    clay.limb(jaw(V(1.0, -1.7, 0.0)), jaw(V(3.6, -1.6, 0.0)), 1.15 * k, 0.8 * k, JAW);
    if p.gape > 0.3 {
        clay.limb(head(V(2.6, -1.5, 0.0)) + V(0.0, 0.0, 1.1), jaw(V(3.8, -0.9, 0.0)) + V(0.0, 0.0, 0.8), 1.0 * k, 0.8 * k, "rrR");
    }
    for side in [-1.0f32, 1.0] {
        // (A fang to each side of its snout, longer the wider it gapes.)
        let fang = head(V(4.4, -1.1, 0.95 * side)) + V(0.0, 0.0, 1.4);
        clay.line(fang, fang - V(0.0, (0.2 + 0.9 * p.gape) * m.fangs * k, 0.0), 0.4, 'x');
        if p.gape > 0.45 && m.fangs > 1.2 {
            clay.dot(jaw(V(3.6, -0.9, 0.7 * side)) + V(0.0, 0.0, 1.0), 'x');
        }
        // Its eyes: small, deep under its brow.
        let eye = head(V(1.9, 0.7, 2.05 * side));
        clay.dot(eye + V(0.0, 1.0, 0.8), 'a');
        clay.dot(eye + V(0.0, 0.0, 1.0), 'k');
    }
}

/// Hanging from the roof by its feet (`top`: that far over the middle),
/// wrapped in its wings: `open` them this far, breathing, its eyes open.
fn hanging(clay: &mut Clay, m: Make, top: f32, breath: f32, open: f32, awake: bool) {
    let k = m.size;
    let at = |x: f32, y: f32, z: f32| V(x * k, top - y * k, z * k);
    for x in [-0.9, 0.9] {
        clay.line(at(x, -0.4, 0.0), at(x * 0.8, 2.4, 0.0), 0.5, 'o');
    }
    let wide = 2.9 + 0.22 * breath;
    clay.limb(at(0.0, 3.4, 0.0), at(0.0, 8.0, 0.0), 1.9 * k, wide * 0.86 * k, FUR);
    // Its wings folded round it, the wrists by its head, their bones down
    // over its front.
    for side in [-1.0f32, 1.0] {
        let (hip, wrist) = (at(1.1 * side, 2.6, 1.0), at((2.7 + 5.5 * open) * side, 9.2 - 2.2 * open, 1.4));
        let edge = at((0.25 + 3.0 * open) * side, 3.0, 2.9);
        let low = at((0.35 + 2.6 * open) * side, 8.8, 3.1);
        let out = at((wide + 0.5 + 4.2 * open) * side, 5.6, 0.6);
        clay.skin(hip, out, edge, SKIN);
        clay.skin(out, wrist, low, SKIN);
        clay.skin(out, low, edge, SKIN);
        for tip in [edge, edge.to(out, 0.45)] {
            clay.line(wrist, tip, 0.4, 'o');
        }
        clay.line(out, wrist, 0.5, 'O');
        clay.dot(wrist + V(0.4 * side, -0.9, 0.6), 'O');
    }
    // Its head, upside down.
    let skull = at(0.4, 11.4, 0.6);
    for side in [-1.0f32, 1.0] {
        let (a, b, tip) = (at(0.4 + 0.5 * side, 12.6, 0.8), at(0.4 + 2.6 * side, 11.6, 0.6), at(0.4 + 3.2 * side, 12.6 + 5.0 * m.ears, 0.8));
        clay.skin(a, b, tip, "cdd");
        clay.line(a.to(b, 0.5), tip.to(a, 0.3), 0.5, 'e');
    }
    clay.limb(skull, skull + V(0.1, -0.2, 0.3) * k, 2.6 * k, 2.4 * k, FUR);
    clay.limb(skull + V(0.2, 1.0, 1.6) * k, skull + V(0.3, 1.2, 2.0) * k, 1.4 * k, 1.1 * k, FUR);
    for side in [-1.0f32, 1.0] {
        let eye = skull + V(0.1 + 1.35 * side, -0.7, 2.8) * k;
        clay.dot(eye, if awake { 'k' } else { 'a' });
        clay.dot(skull + V(0.2 + 0.9 * side, 2.1, 3.0) * k, 'x');
    }
}

/// A wing's beat at `p` (0..1: down from the top, then up).
fn beat(p: f32, wide: f32) -> Pose {
    let a = TAU * p;
    // (The hand follows the arm; the wing's drawn in as it comes up.)
    let up = ease(0.46, 0.68, p) * (1.0 - ease(0.82, 1.0, p));
    Pose {
        arm: 12.0 + 44.0 * wide * a.cos(),
        hand: 6.0 + 58.0 * wide * (a - 0.85).cos(),
        fold: 0.72 * up,
        sweep: 0.12 - 0.12 * a.sin(),
        pitch: 14.0 + 4.0 * (a + 0.4).sin(),
        head: -8.0 - 3.0 * (a + 0.4).sin(),
        rise: -1.3 * (a - 0.5).cos() * wide,
        ..Pose::default()
    }
}

/// A bat's frames, from its art's name: every clip it flies by.
pub fn prepare(name: &str, file: &mut crate::ArtFile) {
    let m = match name {
        "cave_bat" => Make { size: 1.0, yaw: 52.0, ears: 1.0, fangs: 1.0 },
        "vampire_bat" => Make { size: 1.28, yaw: 50.0, ears: 0.86, fangs: 1.7 },
        "ember_bat" => Make { size: 1.14, yaw: 52.0, ears: 1.15, fangs: 1.3 },
        _ => return,
    };
    file.frames.clear();
    file.clips.clear();
    let top = file.size.1 as f32 / 2.0 - (file.feet.1 - 2.0 * (file.feet.1 - file.size.1 as f32 / 2.0));
    for (clip, n, secs, wide) in [("fly", 18, 0.30, 1.0), ("climb", 12, 0.2, 1.15)] {
        bake(file, clip, n, secs, true, |p, c| bat(c, m, beat(p, wide)));
    }
    // Gliding: wings held out, giving a little.
    bake(file, "glide", 12, 0.5, true, |p, c| {
        let w = (TAU * p).sin();
        bat(c, m, Pose { arm: 20.0 + 3.0 * w, hand: 8.0 + 5.0 * w, sweep: 0.15, pitch: 2.0, head: 2.0, ..Pose::default() })
    });
    // About to dive: reared up, wings high and wide, shivering, screaming.
    bake(file, "tell", 12, 0.24, true, |p, c| {
        let w = (TAU * p).sin();
        bat(c, m, Pose { arm: 46.0 + 3.0 * w, hand: 40.0 + 6.0 * w, pitch: 34.0, head: -26.0, gape: 1.0, ears: 0.0, shiver: 0.7 * w, ..Pose::default() })
    });
    // Diving: wings half shut, swept, its jaws ahead of it.
    bake(file, "dive", 9, 0.16, true, |p, c| {
        let w = (TAU * p).sin();
        bat(c, m, Pose { arm: 34.0 + 5.0 * w, hand: 22.0 + 9.0 * w, fold: 0.42, sweep: 0.75, pitch: 0.0, head: 4.0, gape: 0.9, ears: 1.0, ..Pose::default() })
    });
    bake(file, "bite", 8, 0.16, false, |p, c| {
        bat(c, m, Pose { arm: 50.0 - 60.0 * p, hand: 46.0 - 40.0 * p, pitch: 20.0, head: -14.0 + 20.0 * p, gape: 1.0 - ease(0.0, 0.5, p), ..Pose::default() })
    });
    // Knocked senseless: wings trailing up after it as it drops.
    bake(file, "limp", 12, 0.4, true, |p, c| {
        let w = (TAU * p).sin();
        bat(c, m, Pose { arm: 58.0 + 8.0 * w, hand: 74.0 + 10.0 * w, fold: 0.35, pitch: -18.0, head: -24.0, gape: 0.5, ears: 0.7, shiver: 0.5 * w, ..Pose::default() })
    });
    bake(file, "hang", 30, 3.4, true, |p, c| hanging(c, m, top, (TAU * p).sin(), 0.0, false));
    bake(file, "stir", 10, 0.5, false, |p, c| hanging(c, m, top, (TAU * p * 3.0).sin(), ease(0.25, 1.0, p), true));
    for (name, of) in [("idle", "fly"), ("run", "fly"), ("jump", "fly"), ("fall", "fly"), ("hurt", "limp"), ("dash", "dive")] {
        let of = file.clips[of].clone();
        file.clips.insert(name.into(), of);
    }
}
