//! One sound leg, one trailing leg. The skull stays on the quarry while
//! the shoulder falls through, then the loose wrist catches up.
use super::*;
use bevy::prelude::Vec2;

fn turn(p: Vec2, degrees: f32) -> Vec2 {
    Vec2::from_angle(-degrees.to_radians()).rotate(p)
}

pub(super) fn prepare(file: &mut ArtFile, crimson: bool) {
    let Some(base) = file.poses.get("stand").cloned() else { return };
    let pose = |x: f32, y: f32, spine: f32, skull: f32, reach: f32, rear: f32| {
        let mut layers = base.clone();
        let hip = Vec2::new(25., 27.);
        for l in &mut layers {
            let original = Vec2::new(l.at.0 as f32, l.at.1 as f32);
            let mut at = hip + Vec2::new(x, y) + turn(original - hip, spine);
            match l.part.as_str() {
                "torso" => l.turn = spine,
                "head" => {
                    // Hinge at the nape, not at the top left of the skull.
                    let neck = Vec2::new(2., if crimson { 9. } else { 7. });
                    at += turn(neck, spine) - turn(neck, skull);
                    l.turn = skull;
                }
                "arm_front" => {
                    l.turn = reach;
                    // Stop at the floor as the weight comes onto the wrist.
                    at.y = at.y.min(39. - turn(Vec2::new(7., 17.), reach).y);
                }
                "arm_back" => l.turn = rear,
                _ => continue,
            }
            l.at = (at.x.round() as i32, at.y.round() as i32);
        }
        layers
    };
    bake(file, "idle", 54, 3., true, |p| {
        let breath = (TAU * p).sin();
        let twitch = ease(0.65, 0.69, p) - ease(0.71, 0.81, p);
        let mut layers = pose(0., -0.6 * breath, 2. * breath, 12. * twitch - breath, 4. * (TAU * p - 0.8).sin() + 6. * twitch, -4. * breath);
        if (0.56..0.60).contains(&p) {
            for l in &mut layers {
                if l.part == "head" {
                    l.part = "blink".into();
                }
            }
        }
        layers
    });
    for (name, fast) in [("run", false), ("rush", true), ("drag", false)] {
        bake(file, name, 32, 0.45, true, |p| {
            let a = TAU * p;
            let load = (a - 0.55).cos();
            let drop = (2. * a - 1.15).cos();
            let swing = (a - 0.92).sin();
            if name == "drag" {
                return pose(-1.8 * swing, 0.7 * load, -6. + 5. * load, 5. - 6. * swing, 56. + 18. * swing, -23. * swing);
            }
            let drive = if fast { 1. } else { 0. };
            let lean = if crimson { 3. } else { 0. };
            pose(
                0.9 * swing + drive,
                0.9 * drop - 0.75 * load,
                3.5 * load - 2.5 * drop - lean,
                3. * (a - 1.1).cos() - 2. * drop + lean,
                3. + drive * 14. + (27. + 12. * drive) * swing + 6. * drop,
                -29. * swing,
            )
        });
    }
    let wind = if crimson { 0.30 } else { 0.25 };
    bake(file, "tell", 12, wind, false, |p| {
        let coil = ease(0., 0.82, p);
        pose(-3. * coil, 2. * coil, 4. * coil, 18. * ease(0.32, 1., p), -47. * coil, 26. * coil)
    });
    // Strike opens 40% into the 280ms lunge. Let the same clip run on
    // across recovery so the hand takes the weight before it rises.
    let duration = if crimson { 0.88 } else { 0.78 };
    bake(file, "lunge", 36, duration, false, |p| {
        let t = p * duration;
        let launch = ease(0., 0.112, t);
        let catch = ease(0.17, 0.36, t);
        let right = ease(0.39, duration, t);
        pose(
            -3. + 7. * launch - 2. * catch - 2. * right,
            2. - 3. * launch + 2. * catch - right,
            4. - 6. * launch - 5. * catch + 7. * right,
            18. - 26. * launch + 15. * catch - 7. * right,
            -47. + 113. * ease(0.018, 0.13, t) - 80. * catch + 14. * right,
            26. - 57. * launch + 31. * right,
        )
    });
    for (name, start, end) in [("jump", -12., 45.), ("fall", 45., 18.), ("hurt", 12., -24.)] {
        bake(file, name, 10, 0.28, false, |p| {
            let hit = if name == "hurt" { (1. - p).powi(2) } else { 0. };
            pose(-2. * hit, 0., 8. * hit, 15. * hit, start + (end - start) * ease(0., 1., p), -start * (1. - p))
        });
    }
}
