//! Dry bones on no muscle: everything over the hips hangs and is thrown
//! about by the step under it. Its art draws a stride in eight; here it's
//! read as keys, sampled between, and on top of it the spine gives as the
//! bad leg takes its weight, the skull stays on you, the arms come after.
//! Its legs are its own (`body::legs`, in step with these same frames).
use super::*;
use bevy::prelude::Vec2;

/// Where its spine hinges, and its skull on its neck (from the skull's
/// corner), in its art's pixels.
const HIP: Vec2 = Vec2::new(22.5, 37.);
const NAPE: Vec2 = Vec2::new(2., 11.);

fn turn(p: Vec2, degrees: f32) -> Vec2 {
    Vec2::from_angle(-degrees.to_radians()).rotate(p)
}

/// How a frame of it's thrown (degrees, + back and up): its spine, its
/// skull (against the world, not its spine), its near arm and its far.
#[derive(Clone, Copy, Default)]
struct Throw {
    spine: f32,
    skull: f32,
    near: f32,
    far: f32,
    /// Its whole upper body, moved.
    by: Vec2,
}

fn thrown(layers: &mut [Layer], at: &[Vec2], t: Throw) {
    // (A mage's two-handed on its staff: that hand's staff stays in it.)
    let staff = layers.iter().any(|l| l.part.starts_with("staff"));
    for (l, at) in layers.iter_mut().zip(at) {
        let mut p = HIP + t.by + turn(*at - HIP, t.spine);
        let extra = if l.part.starts_with("head") || l.part == "blink" {
            p += turn(NAPE, t.spine) - turn(NAPE, t.skull);
            t.skull - t.spine
        } else {
            match l.tag.as_deref() {
                Some("front_arm") if !staff => t.near,
                Some("back_arm") => t.far,
                _ => 0.,
            }
        };
        l.turn += t.spine + extra;
        l.at = (p.x.round() as i32, p.y.round() as i32);
    }
}

/// A clip's frames as keys: its layers at `p` of the way round (each
/// where it'd be between two; an arm drawn in two takes the first, and
/// swings instead), and how far round its body's lowest.
struct Keys {
    poses: Vec<Vec<Layer>>,
    low: f32,
}

impl Keys {
    fn of(file: &ArtFile, clip: &str) -> Option<Self> {
        let poses: Vec<Vec<Layer>> = file.clips.get(clip)?.frames.iter().map(|f| file.poses.get(f).cloned()).collect::<Option<_>>()?;
        let n = poses.len() as f32;
        let (mut c, mut s) = (0., 0.);
        for (i, layers) in poses.iter().enumerate() {
            let y = layers.iter().find(|l| l.part.starts_with("torso"))?.at.1 as f32;
            let a = TAU * i as f32 / n;
            c += y * a.cos();
            s += y * a.sin();
        }
        poses.iter().all(|p| p.len() == poses[0].len()).then(|| Keys { low: s.atan2(c), poses })
    }

    fn at(&self, p: f32) -> (Vec<Layer>, Vec<Vec2>) {
        let n = self.poses.len();
        let x = p.rem_euclid(1.) * n as f32;
        let (i, f) = (x as usize % n, x.fract());
        let key = |k: usize, l: usize| {
            let at = self.poses[k % n][l].at;
            Vec2::new(at.0 as f32, at.1 as f32)
        };
        let mut layers = self.poses[i].clone();
        let at = (0..layers.len())
            .map(|l| {
                let (a, b, c, d) = (key(i + n - 1, l), key(i, l), key(i + 1, l), key(i + 2, l));
                b + (c - a) * 0.5 * f + (a * 2. - b * 5. + c * 4. - d) * 0.5 * f * f + ((b - c) * 3. + d - a) * 0.5 * f * f * f
            })
            .collect();
        for l in &mut layers {
            if let Some(one) = l.part.strip_suffix("_b") {
                l.part = one.into();
            }
        }
        (layers, at)
    }
}

fn head(layers: &mut [Layer], part: &str) {
    for l in layers {
        if l.part.starts_with("head") || l.part == "blink" {
            l.part = part.into();
        }
    }
}

pub(super) fn prepare(file: &mut ArtFile) {
    let Some(stand) = file.poses.get("stand").cloned() else { return };
    // (Room ahead of it for a hand thrown out, a staff leant forward. Its
    // poses are placed from the left: nothing else moves.)
    if file.frames.is_empty() {
        file.size.0 += 10;
    }
    let still = |layers: &[Layer]| -> Vec<Vec2> { layers.iter().map(|l| Vec2::new(l.at.0 as f32, l.at.1 as f32)).collect() };
    let pose = |base: &[Layer], t: Throw| {
        let mut layers = base.to_vec();
        thrown(&mut layers, &still(base), t);
        layers
    };
    // Standing: a dead thing's stillness. It hangs off its spine, the
    // skull sinking; then its head snaps up and round, its jaw clacks, and
    // it sinks again.
    let clack = file.parts.contains_key("head_roar");
    bake(file, "idle", 90, 4.5, true, |p| {
        let a = TAU * p;
        let sink = ease(0.05, 0.55, p) * (1. - ease(0.60, 0.625, p));
        let snap = ease(0.60, 0.625, p) * (1. - ease(0.66, 0.92, p));
        let shake = if (0.60..0.70).contains(&p) { (TAU * p * 45.).sin() * (0.70 - p) * 22. } else { 0. };
        let mut layers = pose(
            &stand,
            Throw {
                spine: 1.1 * a.sin() - 2.6 * sink + 1.8 * snap + 0.4 * shake,
                skull: -13. * sink + 7. * snap + shake,
                near: 2.5 * (a - 0.9).sin() + 3. * sink - 1.5 * shake,
                far: -2.5 * (a - 1.2).sin() + 2. * sink + 1.5 * shake,
                by: Vec2::new(0., 0.9 * sink),
            },
        );
        if (0.30..0.33).contains(&p) || (0.44..0.46).contains(&p) {
            head(&mut layers, "blink");
        } else if clack && ((0.61..0.635).contains(&p) || (0.65..0.67).contains(&p)) {
            head(&mut layers, "head_roar");
        }
        layers
    });
    // Coming on, and running at you.
    for (name, n, seconds) in [("stalk", 40, 0.8), ("run", 32, 0.4)] {
        let Some(keys) = Keys::of(file, name) else { continue };
        bake(file, name, n, seconds, true, |p| {
            let a = TAU * p - keys.low;
            let (mut layers, at) = keys.at(p);
            let t = if name == "stalk" {
                // (It drops onto the bad leg, shoulders first, and hauls
                // itself up off it.)
                let fall = a.cos() + 0.35 * (2. * a - 0.6).cos();
                Throw {
                    spine: -3.4 * fall - 1.5,
                    skull: 4.5 * (a - 1.0).cos() - 3.,
                    near: 8. * (a - 1.3).sin() - 2.,
                    far: -13. * (a - 0.9).sin() + 3. * (2. * a).sin(),
                    by: Vec2::new(-0.8 * (a - 0.5).sin(), 0.),
                }
            } else {
                // (Both feet drive: twice a stride its back pumps, once its
                // shoulders swing round; the hand it holds out claws.)
                let pump = (2. * a).cos();
                Throw {
                    spine: -5. - 2.6 * pump + 2. * (a - 0.4).sin(),
                    skull: -2. + 3. * (2. * a - 1.1).cos(),
                    near: 13. * (a - 0.8).sin() + 4. * pump,
                    far: -11. * (a - 0.5).sin() + 5. * (2. * a - 0.7).cos(),
                    by: Vec2::new(0.7 * pump, 0.),
                }
            };
            thrown(&mut layers, &at, t);
            layers
        });
    }
    // Its threat: it rears back, every bone of it shaking, its jaw wide;
    // then drops its weight forward, and comes.
    if let Some(rattle) = file.poses.get("rattle_a").cloned() {
        bake(file, "rattle", 28, 0.45, false, |p| {
            let rear = ease(0., 0.26, p) * (1. - ease(0.74, 1., p));
            let coil = ease(0.74, 1., p);
            let shake = (TAU * p * 8.).sin() * rear;
            pose(
                &rattle,
                Throw {
                    spine: 8. * rear - 7. * coil + 1.6 * shake,
                    skull: 17. * rear - 4. * coil - 3.4 * shake,
                    near: 20. * rear - 12. * coil + 5. * shake,
                    far: -14. * rear + 8. * coil - 5. * shake,
                    by: Vec2::new(-1.2 * rear + 1.6 * coil, 1.2 * coil),
                },
            )
        });
    }
    let (rise, drop) = (file.poses.get("rise").cloned(), file.poses.get("drop").cloned());
    if let Some(rise) = rise {
        bake(file, "jump", 12, 0.25, false, |p| {
            let e = 1. - ease(0., 1., p);
            pose(&rise, Throw { spine: -7. * e, skull: 6. * (1. - e), near: -26. * e, far: 22. * e, by: Vec2::new(0., 1.5 * e) })
        });
    }
    if let Some(drop) = drop {
        bake(file, "fall", 24, 0.6, true, |p| {
            let a = TAU * p;
            pose(&drop, Throw { spine: 2. * a.sin(), skull: -8. + 3. * (a - 0.8).sin(), near: 9. * (a - 0.5).sin(), far: -11. * a.sin(), by: Vec2::ZERO })
        });
        bake(file, "hurt", 14, 0.28, false, |p| {
            let hit = (1. - p).powi(2);
            let whip = hit * (TAU * p * 1.5).cos();
            pose(&drop, Throw { spine: 13. * hit, skull: 26. * whip, near: 30. * whip, far: -34. * whip, by: Vec2::new(-2.4 * hit, 0.) })
        });
    }
    // Its aim, every five degrees: the nearest arm drawn, turned to it.
    if let Some(fan) = file.fans.get_mut("front_arm")
        && !fan.is_empty()
        && fan.iter().all(|f| f.from.is_none())
    {
        let drawn = fan.clone();
        *fan = (-18..=18)
            .map(|i| {
                let angle = 5.0 * i as f32;
                let near = drawn.iter().min_by(|a, b| (a.angle - angle).abs().total_cmp(&(b.angle - angle).abs())).unwrap();
                platypus_art::FanArm { angle, from: Some(near.angle), ..near.clone() }
            })
            .collect();
    }
}
