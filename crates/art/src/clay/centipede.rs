//! A centipede's head, modelled: flat armoured plates, a cluster of small
//! eyes, and under them the two great venom claws that are really its
//! first legs. Three looks: `body` (claws half open, working), `open` (flung
//! wide: a bite coming), `shut` (snapped to). Its body, its legs and its
//! antennae are its creature file's (`legs`: segments, chains).

use super::{Clay, V};

const PLATE: &str = "zdhHL";
const CLAW: &str = "zcCB";

fn head(clay: &mut Clay, grip: (f32, f32), wide: f32) {
    let mid = clay.mid;
    let at = |x: f32, y: f32, z: f32| V(x + grip.0 - mid.0, y + mid.1 - grip.1, z);
    // Its claws, the far one first: a thick base out from under its neck,
    // round ahead of its face, a black point.
    for side in [-1.0f32, 1.0] {
        let near = side > 0.0;
        let ramp = if near { CLAW } else { "zzcC" };
        // (The near one swings down and toward you, the far one up.)
        let out = if near { -1.0 } else { 0.62 };
        let base = at(1.0, -2.6, 2.4 * side);
        let elbow = at(6.2 - 0.8 * wide, -3.6 + (1.0 + 2.6 * wide) * out, 4.0 * side);
        let bend = at(10.6 - 1.2 * wide, -3.4 + (0.9 + 4.4 * wide) * out, 3.6 * side);
        let tip = at(12.8 + 0.4 * wide, -2.6 + (0.1 + 2.7 * wide) * out, 2.0 * side);
        clay.limb(base, elbow, 2.1, 1.9, ramp);
        clay.limb(elbow, bend, 1.9, 1.25, ramp);
        clay.limb(bend, tip, 1.15, 0.4, "kkc");
        clay.dot(tip + V(0.0, 0.0, 1.0), 'v');
    }
    // Its mouth, dark between them.
    clay.limb(at(4.6, -2.0, 0.0), at(6.4, -2.0, 0.0), 1.3, 0.9, "kkz");
    // Its plates: the collar, then the head, each lipped over the next.
    clay.limb(at(-6.6, -0.2, 0.0), at(-2.6, 0.2, 0.0), 3.6, 4.0, PLATE);
    clay.line(at(-0.6, 3.6, 4.0), at(-0.4, -2.6, 4.0), 1.0, 'z');
    clay.limb(at(1.6, 0.5, 0.4), at(6.2, -0.2, 0.4), 3.6, 2.3, PLATE);
    clay.line(at(-5.2, 2.0, 4.0), at(-3.4, 2.4, 4.0), 0.8, 'L');
    clay.line(at(2.0, 2.8, 4.0), at(4.0, 2.4, 4.0), 0.8, 'L');
    // Its eyes.
    clay.limb(at(5.0, 0.7, 2.6), at(6.0, 0.4, 2.6), 1.3, 1.1, "kz");
    for (x, y) in [(5.0, 1.2), (6.3, 0.9), (5.6, -0.1)] {
        clay.dot(at(x, y, 5.0), 'e');
    }
}

pub fn prepare(name: &str, file: &mut crate::ArtFile) {
    if !matches!(name, "centipede_head" | "venom_centipede_head") {
        return;
    }
    let grip = (13.5, 14.5);
    file.frames.clear();
    file.clips.clear();
    let mut grips = std::collections::BTreeMap::new();
    for (look, wide) in [("body", 0.28), ("open", 1.0), ("shut", 0.0)] {
        let mut clay = Clay::new(file.size, (file.size.0 as f32 / 2.0, file.size.1 as f32 / 2.0));
        head(&mut clay, grip, wide);
        file.frames.insert(look.into(), clay.rows());
        grips.insert(look.to_string(), (13, 14));
    }
    for look in ["open", "shut"] {
        file.clips.insert(look.into(), crate::Clip { frames: vec![look.into()], fps: 1.0, looping: true });
    }
    file.anchors.insert("grip".into(), grips);
    file.clips.insert("idle".into(), crate::Clip { frames: vec!["body".into()], fps: 1.0, looping: true });
}
