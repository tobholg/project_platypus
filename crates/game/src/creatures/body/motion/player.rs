//! The traveller. Contact distance, rather than a fixed playback rate,
//! sets the tempo. Shoulders lead the hands and the pack settles last.
use super::*;
use bevy::prelude::{Vec2, vec2};

fn point(p: Vec2) -> (i32, i32) {
    (p.x.round() as i32, p.y.round() as i32)
}

// Ankle goals and knee solve in artwork coordinates (positive y down).
// Always bend towards the toes. Clamp the square root at full extension.
fn leg(dst: &mut Vec<Layer>, hip: Vec2, ankle: Vec2, pitch: f32, near: bool) {
    leg_of(dst, 1., hip, ankle, pitch, near);
}

/// One of this share of a leg's length: held straighter.
pub(crate) fn leg_of(dst: &mut Vec<Layer>, share: f32, hip: Vec2, ankle: Vec2, pitch: f32, near: bool) {
    let (thigh, shin) = (7.6 * share, 7.2 * share);
    let d = ankle - hip;
    let length = d.length().max(0.01);
    let along = d / length;
    let a = (length * 0.5 + (thigh.powi(2) - shin.powi(2)) / (2. * length)).min(thigh);
    let knee = hip + a * along - along.perp() * (thigh.powi(2) - a * a).max(0.).sqrt();
    let angle = |v: Vec2| v.x.atan2(v.y).to_degrees();
    let mut draw = |part: &str, at: Vec2, turn: f32| {
        dst.push(Layer { part: part.into(), at: point(at), turn, shade: if near { 1. } else { 0.66 }, outline: false, flip: false, tag: None })
    };
    draw("legs_thigh", hip, angle(knee - hip));
    draw("legs_shin", knee, angle(ankle - knee));
    draw(if near { "legs_sole_near" } else { "legs_sole_far" }, ankle, pitch);
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Gait {
    Run,
    Sprint,
    Low,
    /// A blade or a shield up: short flat steps, never far off balance.
    Guard,
}
impl Gait {
    // Horizontal travel per cycle, contact fraction, heel lift.
    pub(crate) fn shape(self) -> (f32, f32, f32) {
        match self {
            Self::Run => (54., 0.28, 7.),
            Self::Sprint => (70., 0.25, 9.),
            Self::Low => (28., 0.53, 3.),
            Self::Guard => (32., 0.56, 3.),
        }
    }
    /// The stride a clip is, if it's one.
    pub(crate) fn of(clip: &str) -> Option<Self> {
        Some(match clip {
            "run" => Self::Run,
            "sprint" => Self::Sprint,
            "crouch_walk" => Self::Low,
            "guard_walk" => Self::Guard,
            _ => return None,
        })
    }
    pub(crate) fn foot(self, p: f32) -> (Vec2, f32) {
        let (travel, duty, lift) = self.shape();
        let reach = travel * duty * 0.5;
        if p < duty {
            return (vec2(reach - travel * p, 46.), 0.);
        }
        let u = (p - duty) / (1. - duty);
        // Back under the hips, kick up behind, then reach forward and
        // start travelling back just before touchdown.
        let x = reach * (2. * ease(0.13, 0.92, u) - 1.) - 2. * (TAU * u).sin();
        let h = lift * (u * TAU * 0.5).sin();
        (vec2(x, 46. - h), -32. * (TAU * u).sin())
    }
    fn pose(self, base: &[Layer], p: f32) -> Vec<Layer> {
        let low = matches!(self, Self::Low);
        let sprint = matches!(self, Self::Sprint);
        let a = p * TAU;
        let bounce = (a * 2.).sin();
        let hip = vec2(
            22.,
            if low {
                39.
            } else if sprint {
                32.9 + 1.35 * bounce
            } else {
                33.4 + bounce
            },
        );
        let lean = if low {
            -73.
        } else if sprint {
            -21.
        } else {
            -9.
        };
        let mut layers = Vec::new();
        for l in base {
            let mut l = l.clone();
            match l.part.as_str() {
                s if s.starts_with("legs_") => {
                    for (near, q, dx) in [(false, (p + 0.5).fract(), -1.), (true, p, 1.)] {
                        let (goal, pitch) = self.foot(q);
                        let root = hip + vec2(dx, 0.);
                        leg(&mut layers, root, vec2(root.x + goal.x, goal.y), pitch, near);
                    }
                    l.part = "legs_waist".into();
                    l.at = point(hip);
                    l.turn = -4. * a.cos();
                }
                "hero_torso_hip" => {
                    l.at = point(hip);
                    l.turn = lean + 1.8 * bounce;
                }
                "pack_hip" => {
                    l.at.1 = (if low { 41. } else { 33. } + (2. * a - 1.1).sin() * if low { 0.6 } else { 1.35 }).round() as i32;
                    l.turn = lean + 3. * (a * 2. - 1.).sin();
                }
                "hero_head" => {
                    l.at.1 += ((2. * a - 0.30).sin() * 0.85).round() as i32;
                }
                _ => {
                    let front = l.tag.as_deref() == Some("front_arm");
                    let swing = (a - 0.28).cos() * if front { -1. } else { 1. };
                    l.at.1 += bounce.round() as i32;
                    if low {
                        l.turn = if front { 16. + 16. * swing } else { 18. * swing };
                    } else {
                        // One bent elbow all the way through the arc. Swapping
                        // silhouettes here would teleport the weapon grip.
                        l.part = "arm_pump_back".into();
                        l.turn = 37. + swing * if sprint { 57. } else { 46. };
                        if sprint {
                            l.at.0 += 2;
                        }
                    }
                }
            }
            layers.push(l);
        }
        layers
    }
}

/// On guard: sunk on bent knees, leaning into it, `near` and `far` where
/// the ankles are (from the hips across), `sink` how far down it rides.
fn braced(base: &[Layer], sink: f32, sway: f32, near: (Vec2, f32), far: (Vec2, f32)) -> Vec<Layer> {
    let hip = vec2(21., 33. + sink);
    let down = sink.round() as i32;
    let mut layers = base.to_vec();
    for l in &mut layers {
        match l.part.as_str() {
            "hero_torso" => {
                l.part = "hero_torso_hip".into();
                l.at = point(hip);
                l.turn = -8. + sway;
            }
            "hero_head" => l.at = (19, 8 + down),
            "pack" => {
                l.at = (18, 19 + down);
                l.turn = -8. + 1.5 * sway;
            }
            "arm_near" => l.at = (19, 21 + down),
            "arm_lantern" => l.at = (26, 22 + down),
            _ => {}
        }
    }
    if let Some(i) = layers.iter().position(|l| l.part.starts_with("legs_")) {
        let mut legs = Vec::new();
        for (near, dx, (ankle, pitch)) in [(false, -1., far), (true, 1., near)] {
            leg(&mut legs, hip + vec2(dx, 0.), vec2(hip.x + dx + ankle.x, ankle.y), pitch, near);
        }
        layers[i].part = "legs_waist".into();
        layers[i].at = point(hip);
        layers.splice(i..i, legs);
    }
    layers
}

// Keep the authored silhouettes of swimming, kicking and airborne actions.
// Interpolate the tagged joints independently of the layer order.
fn between(a: &[Layer], b: &[Layer], t: f32) -> Vec<Layer> {
    let mut result = if t < 0.5 { a } else { b }.to_vec();
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    for l in &mut result {
        let same = |q: &&Layer| if l.tag.is_some() { q.tag == l.tag } else { q.part == l.part };
        if let (Some(x), Some(y)) = (a.iter().find(same), b.iter().find(same)) {
            l.at = (lerp(x.at.0 as f32, y.at.0 as f32).round() as i32, lerp(x.at.1 as f32, y.at.1 as f32).round() as i32);
            if x.part == y.part {
                l.turn = lerp(x.turn, y.turn);
            }
        }
    }
    result
}

fn articulate(layers: &mut Vec<Layer>, hip: Vec2, near: Vec2, far: Vec2, pitch: f32) {
    let Some(i) = layers.iter().position(|l| l.part.starts_with("legs_")) else { return };
    let mut parts = Vec::new();
    leg(&mut parts, hip - Vec2::X, far, 0., false);
    leg(&mut parts, hip + Vec2::X, near, pitch, true);
    layers[i].part = "legs_waist".into();
    layers[i].at = point(hip);
    layers.splice(i..i, parts);
}

pub(super) fn prepare(file: &mut ArtFile) {
    use Gait::*;
    let poses = file.poses.clone();
    if !file.parts.contains_key("legs_thigh") {
        return;
    }
    if let Some(base) = poses.get("stand")
        && file.parts.contains_key("legs_folded")
    {
        // Ease the pelvis down first, then fold the ankles under the knees.
        let seated = |p: f32| {
            let mut layers = base.clone();
            let breath = (TAU * p).sin();
            for l in &mut layers {
                match l.part.as_str() {
                    "legs_stand" => {
                        l.part = "legs_folded".into();
                        l.at = (15, 41);
                    }
                    "hero_head" => {
                        l.at = (19, 18 - (breath * 0.74).round() as i32);
                        if (0.73..0.765).contains(&p) {
                            l.part = "hero_head_blink".into();
                        }
                    }
                    "hero_torso" => {
                        l.part = "hero_torso_hip".into();
                        l.at = (22, 43);
                        l.turn = -8. + breath * 1.7;
                    }
                    "pack" => {
                        l.at = (17, 30);
                        l.turn = -7. + breath * 1.6;
                    }
                    "arm_near" => {
                        l.at = (19, 31);
                        l.turn = 49. + breath * 2.;
                    }
                    "arm_lantern" => {
                        l.at = (27, 32);
                        l.turn = -15. + breath * 3.;
                    }
                    _ => {}
                }
            }
            layers
        };
        let end = seated(0.);
        bake(file, "sit_down", 16, 0.55, false, |p| {
            let t = ease(0., 0.94, p);
            let mut layers = between(base, &end, t);
            if p < 0.78 {
                let hip = vec2(22., 33. + 10. * t);
                articulate(&mut layers, hip, vec2(21. + 4. * t, 46.), vec2(18. + 12. * t, 46.), 0.);
                for l in &mut layers {
                    if l.part == "hero_torso_hip" {
                        l.at = point(hip);
                    }
                    if l.tag.as_deref() == Some("front_arm") {
                        l.turn += 18. * (p * std::f32::consts::PI).sin();
                    }
                }
            }
            layers
        });
        bake(file, "fireside", 48, 3.6, true, seated);
    }
    for (name, style, key) in [("run", Run, "run_1"), ("sprint", Sprint, "sprint_1"), ("crouch_walk", Low, "crouch_a")] {
        let Some(base) = poses.get(key) else { continue };
        bake(file, name, 32, 0.4, true, |p| style.pose(base, p));
    }
    if let Some(base) = poses.get("stand") {
        bake(file, "guard", 24, 1.9, true, |p| {
            let breath = (TAU * p).sin();
            braced(base, 2.4 + 0.5 * breath, breath, (vec2(6., 46.), 0.), (vec2(-6., 46.), 0.))
        });
        bake(file, "guard_walk", 32, 0.4, true, |p| {
            let bob = (p * TAU * 2.).sin();
            braced(base, 2.2 + 0.6 * bob, bob, Guard.foot(p), Guard.foot((p + 0.5).fract()))
        });
    }
    let sequence = |file: &mut ArtFile, name: &str, keys: &[(f32, &str)], count, duration, looping| {
        if !keys.iter().all(|(_, key)| poses.contains_key(*key)) {
            return;
        }
        bake(file, name, count, duration, looping, |p| {
            let i = keys.partition_point(|(at, _)| *at < p).clamp(1, keys.len() - 1);
            let (start, x) = keys[i - 1];
            let (end, y) = keys[i];
            let mut layers = between(&poses[x], &poses[y], ease(start, end, p));
            match name {
                "tread" | "float" => {
                    let beat = (TAU * p).sin();
                    for l in &mut layers {
                        l.at.1 += beat.round() as i32;
                    }
                    let hip = vec2(22., 33. + beat);
                    articulate(&mut layers, hip, vec2(23. + 2. * beat, 43. - 2. * beat), vec2(17. - beat, 43. + 2. * beat), -16.);
                }
                "swim" => {
                    // The hands finish the pull before the heels gather.
                    let tuck = ease(0.25, 0.49, p) - ease(0.49, 0.65, p);
                    let kick = ease(0.49, 0.64, p) - ease(0.64, 0.81, p);
                    if let Some(i) = layers.iter().position(|l| l.part.starts_with("legs_")) {
                        let mut legs = Vec::new();
                        for (near, side) in [(false, -1.), (true, 1.)] {
                            let ankle = vec2(5. + 7. * tuck, 31. + side * (1. + 3. * kick) - 2. * tuck);
                            leg(&mut legs, vec2(17., 31. + side), ankle, 177. - 20. * tuck, near);
                        }
                        layers[i].part = "legs_waist".into();
                        layers[i].at = (17, 31);
                        layers[i].turn = -68.;
                        layers.splice(i..i, legs);
                    }
                }
                _ => {}
            }
            layers
        });
    };
    sequence(
        file,
        "swim",
        &[
            (0., "swim_glide"),
            (0.14, "swim_pull_1"),
            (0.29, "swim_pull_2"),
            (0.47, "swim_tuck"),
            (0.66, "swim_kick"),
            (0.79, "swim_glide"),
            (1., "swim_glide"),
        ],
        28,
        0.65,
        false,
    );
    sequence(file, "tread", &[(0., "tread_a"), (0.5, "tread_b"), (1., "tread_a")], 22, 1.05, true);
    sequence(file, "float", &[(0., "float_a"), (0.5, "float_c"), (1., "float_a")], 32, 2.1, true);
    if let Some(base) = poses.get("stand") {
        bake(file, "land", 8, 0.105, false, |p| {
            let load = ease(0., 0.27, p) - ease(0.27, 1., p);
            let mut layers = base.clone();
            for l in &mut layers {
                l.at.1 += (3. * load).round() as i32;
                match l.tag.as_deref() {
                    Some("pack") => l.turn -= 8. * (p * TAU * 0.5).sin(),
                    Some("front_arm") => l.turn += 18. * load,
                    _ => {}
                }
            }
            articulate(&mut layers, vec2(22., 34. + 3. * load), vec2(17., 46.), vec2(26., 46.), 0.);
            layers
        });
    }
    // A deer in headlights: it jolts back, and there it stays, its hands
    // half up, its knees knocking, all of it shaking.
    if let Some(base) = poses.get("stand")
        && file.parts.contains_key("hero_head_scared")
    {
        bake(file, "terrified", 36, 1.5, false, |p| {
            let jolt = ease(0., 0.05, p) + 0.5 * (ease(0.02, 0.06, p) - ease(0.06, 0.16, p));
            let shake = (TAU * p * 18.).sin();
            let knock = (TAU * p * 9.).sin();
            let hip = vec2(21. - jolt, 33.5 + 1.5 * jolt);
            let mut layers = base.clone();
            for l in &mut layers {
                match l.part.as_str() {
                    "hero_torso" => {
                        l.part = "hero_torso_hip".into();
                        l.at = point(hip);
                        l.turn = 9. * jolt + 0.8 * shake;
                    }
                    "hero_head" => {
                        l.part = "hero_head_scared".into();
                        l.at = (17 - (2.4 * jolt + 0.6 * shake).round() as i32, 8 + jolt.round() as i32);
                    }
                    "pack" => {
                        l.at = (17 - (2. * jolt).round() as i32, 20);
                        l.turn = 8. * jolt + 2. * knock;
                    }
                    "arm_near" => {
                        l.part = "arm_lantern".into();
                        l.at = (17 - (2. * jolt).round() as i32, 23);
                        l.turn = 14. * jolt + 5. * shake;
                    }
                    "arm_lantern" => {
                        l.at = (24 - (2.6 * jolt).round() as i32, 23);
                        l.turn = 28. * jolt - 6. * shake;
                    }
                    _ => {}
                }
            }
            articulate(&mut layers, hip, vec2(25. - 0.9 * knock, 46.), vec2(17. + 0.9 * knock, 46.), 0.);
            layers
        });
    }
    // The striking boot arrives at 1/16s and the planted one never moves.
    if let (Some(wind), Some(out)) = (poses.get("kick_wind"), poses.get("kick_out")) {
        bake(file, "kick", 16, 0.25, false, |p| {
            let contact = ease(0., 0.26, p) - ease(0.5, 1., p);
            let mut layers = between(wind, out, contact);
            articulate(&mut layers, vec2(21., 33.), vec2(25. + 8. * contact, 43. - 11. * contact), vec2(19., 46.), 68. * contact);
            layers
        });
    }
    if let (Some(up), Some(down)) = (poses.get("rise"), poses.get("drop")) {
        for (name, offset) in [("jump", 0.), ("fall", 0.5)] {
            bake(file, name, 16, 0.32, false, |p| {
                let t = offset + p * 0.5;
                let apex = (t * TAU * 0.5).sin();
                let mut layers = between(up, down, ease(0.1, 0.93, t));
                articulate(&mut layers, vec2(22., 33.), vec2(23. + 2. * apex, 46. - 5. * apex), vec2(17. - 2. * apex, 44. - 3. * apex), -16. * apex);
                for l in &mut layers {
                    match l.tag.as_deref() {
                        Some("pack") => l.at.1 += (1.5 - 3. * t).round() as i32,
                        Some("front_arm") => l.turn += 22. * apex - 14. * (TAU * t).sin(),
                        _ => {}
                    }
                }
                layers
            });
        }
    }
    for (name, key, n, secs, looping, swing) in [
        ("idle", "stand", 40, 2.8, true, 4.),
        ("crouch", "crouch_pose", 20, 1.65, true, 5.),
        ("dash", "dash", 10, 0.15, false, -22.),
        ("wall", "wall", 14, 0.75, true, 6.),
        ("rocket", "fly", 14, 0.65, true, 8.),
        ("brake", "brake", 14, 0.6, true, 10.),
        ("plunge", "plunge_pose", 12, 0.26, false, 22.),
        ("strike_down", "strike_down", 12, 0.24, false, -26.),
        ("hurt", "drop", 12, 0.26, false, 34.),
    ] {
        let Some(base) = poses.get(key) else { continue };
        bake(file, name, n, secs, looping, |p| {
            let mut layers = base.clone();
            let beat = if looping { (TAU * p).sin() } else { (1. - p).powi(2) };
            for l in &mut layers {
                if l.part.starts_with("legs_") {
                    continue;
                }
                if name == "idle" && l.part == "hero_head" && (0.81..0.86).contains(&p) {
                    l.part = "hero_head_blink".into();
                }
                if name == "hurt" {
                    l.at.0 -= (beat * 2.).round() as i32;
                }
                if name == "idle" || name == "crouch" {
                    l.at.1 -= beat.max(0.).round() as i32;
                }
                match l.tag.as_deref() {
                    Some("pack") => l.turn += if looping { 2. * (TAU * p - 0.85).sin() } else { 6. * beat },
                    Some("front_arm") => l.turn += swing * beat,
                    Some("back_arm") => l.turn -= 0.7 * swing * beat,
                    _ => {}
                }
            }
            layers
        });
    }
    // When the back is almost horizontal, the collar lies flat across
    // the shoulder blades. Keep the same tunic and armour underneath.
    if let Some(mut low) = file.parts.get("hero_torso_hip").cloned() {
        low.points.insert("cape_outer".into(), (-3, 13));
        low.points.insert("cape_inner".into(), (0, 6));
        file.parts.insert("hero_torso_low".into(), low);
        for layer in file.poses.values_mut().flatten() {
            if layer.part == "hero_torso_hip" && layer.turn < -50. {
                layer.part = "hero_torso_low".into();
            }
        }
    }
}

pub(crate) fn frame(clip: &str, vel: Vec2, facing: f32, dt: f32, stride: &mut f32, stroke: Option<f32>, n: usize) -> Option<usize> {
    let p = match clip {
        "run" | "sprint" | "crouch_walk" | "guard_walk" => {
            let gait = Gait::of(clip)?;
            *stride = (*stride + vel.x * facing * dt / gait.shape().0).rem_euclid(1.);
            *stride
        }
        "swim" => stroke.unwrap_or(0.),
        "jump" => (1. - vel.y / 550.).clamp(0., 1.),
        "fall" => (-vel.y / 530.).clamp(0., 1.),
        _ => return None,
    };
    Some(((p * n as f32) as usize).min(n.saturating_sub(1)))
}
