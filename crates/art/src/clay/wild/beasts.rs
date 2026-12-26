//! What goes on four feet: hares, frogs, deer, foxes.

use std::f32::consts::TAU;

use super::super::{Ramp, V, ease, joint, stride};
use super::{Body, Pace, Pose, Wild, held, wave};

const FUR: Ramp = "abcdf";
const FAR: Ramp = "aabbc";
const BELLY: Ramp = "uvw";
const WHITE: Ramp = "WVV";

pub const DEER_FEET: [f32; 4] = [9.0, 6.4, -10.2, -7.4];
pub const FOX_FEET: [f32; 4] = [6.4, 4.4, -6.6, -4.4];
pub const HARE_FEET: [f32; 4] = [3.8, 3.4, -1.2, -1.6];
pub const FROG_FEET: [f32; 4] = [3.6, 3.2, -1.6, -2.0];

/// A stride of each gait: how far ahead a foot comes down, the share of the
/// cycle it's down, how high it's lifted.
struct Step {
    reach: f32,
    down: f32,
    high: f32,
}

fn step(w: Wild, gait: &str) -> Step {
    let (reach, down, high) = match (w, gait) {
        (Wild::Fox, "walk") => (4.0, 0.62, 1.8),
        (Wild::Fox, "trot") => (5.4, 0.46, 2.6),
        (Wild::Fox, _) => (7.0, 0.20, 3.6),
        (Wild::Fawn, "walk") => (4.4, 0.62, 2.0),
        (Wild::Fawn, "trot") => (5.6, 0.46, 3.0),
        (Wild::Fawn, _) => (7.0, 0.20, 4.4),
        (_, "walk") => (7.2, 0.62, 3.0),
        (_, "trot") => (9.4, 0.46, 4.4),
        _ => (11.5, 0.20, 6.4),
    };
    Step { reach, down, high }
}

const DEER_CLIPS: &[&str] = &["stand", "graze", "alert", "look", "scratch", "walk", "trot", "run", "leap", "fall", "hurt", "dead"];
const FOX_CLIPS: &[&str] = &["stand", "look", "sniff", "sit", "stalk", "pounce", "alert", "walk", "trot", "run", "leap", "fall", "hurt", "dead"];
const HARE_CLIPS: &[&str] = &["stand", "groom", "nibble", "look", "alert", "hop", "fall", "hurt", "dead"];
const FROG_CLIPS: &[&str] = &["stand", "croak", "look", "alert", "hop", "fall", "hurt", "dead"];

pub fn clips(w: Wild) -> &'static [&'static str] {
    match w {
        Wild::Fox => FOX_CLIPS,
        Wild::Hare => HARE_CLIPS,
        Wild::Frog => FROG_CLIPS,
        _ => DEER_CLIPS,
    }
}

pub fn pace(w: Wild, clip: &str) -> Pace {
    match clip {
        "walk" | "trot" | "run" => {
            let s = step(w, clip);
            Pace::Ground(2.0 * s.reach / s.down)
        }
        "stalk" => Pace::Ground(2.0 * 3.0 / 0.7),
        "hop" | "leap" | "pounce" => Pace::Arc,
        "graze" => Pace::Once(7.0),
        "scratch" => Pace::Once(2.2),
        "groom" => Pace::Once(3.4),
        "nibble" => Pace::Once(3.0),
        "sniff" => Pace::Once(2.6),
        "sit" => Pace::Once(7.5),
        "look" => Pace::Once(3.2),
        "croak" => Pace::Once(2.4),
        "alert" => Pace::Loop(2.4),
        "fall" => Pace::Loop(0.6),
        "hurt" => Pace::Once(0.3),
        "dead" => Pace::Once(0.45),
        _ => Pace::Loop(3.6),
    }
}

/// A gait's feet and how the body goes over them (`k`: how much of it).
fn going(w: Wild, gait: &str, p: f32) -> Pose {
    let s = step(w, gait);
    let k = s.reach / 11.5;
    let foot = |o: f32| {
        let (x, y) = stride(p - o, s.down, s.reach, s.high);
        [x, y]
    };
    let a = TAU * p;
    match gait {
        // One foot after another: hind, then the hand on its side.
        "walk" => Pose {
            feet: [foot(0.25), foot(0.75), foot(0.0), foot(0.5)],
            lift: 0.35 * (2.0 * a).cos() * k * 2.0,
            pitch: 0.8 * (2.0 * a + 0.8).sin(),
            neck: 2.6 * (2.0 * a + 0.4).cos(),
            head: 1.4 * (2.0 * a + 1.2).cos(),
            swish: 9.0 * a.sin(),
            ..Pose::default()
        },
        // Hand and other foot together, a moment off the ground between.
        "trot" => Pose {
            feet: [foot(0.0), foot(0.5), foot(0.5), foot(0.0)],
            lift: 1.6 * k * (1.0 - (2.0 * a + 0.5).cos()),
            pitch: 1.2 * (2.0 * a).sin(),
            neck: 3.0 * (2.0 * a + 0.9).cos() + 4.0,
            tail: 14.0,
            swish: 6.0 * (2.0 * a).sin(),
            ears: 0.2,
            ..Pose::default()
        },
        // Bounding: gathered under itself, then thrown out long.
        _ => Pose {
            feet: [foot(0.0), foot(0.09), foot(0.50), foot(0.58)],
            bow: 2.6 * k * (a - TAU * 0.40).cos(),
            lift: 1.4 * k + 2.6 * k * (a - TAU * 0.86).cos() + 1.0 * k * (2.0 * a - TAU * 0.7).cos(),
            pitch: 7.5 * (a - TAU * 0.74).cos(),
            neck: -14.0 - 9.0 * (a - TAU * 0.74).cos(),
            head: 10.0 - 4.0 * (a - TAU * 0.80).cos(),
            tail: 70.0 + 8.0 * a.cos(),
            ears: -0.7,
            ..Pose::default()
        },
    }
}

/// Stood still, never quite: breathing, an ear, the tail.
fn still(p: f32) -> Pose {
    Pose { breath: wave(p * 2.0), ears: 0.35 * held(p, 0.30, 0.34, 0.42, 0.48), swish: 16.0 * held(p, 0.62, 0.66, 0.70, 0.80) * wave(p * 9.0), neck: 0.8 * wave(p), ..Pose::default() }
}

pub fn pose(w: Wild, clip: &str, p: f32) -> Pose {
    if clip == "dead" {
        return Pose::default().mix(lying(w), p * p);
    }
    match w {
        Wild::Hare => hare_pose(clip, p),
        Wild::Frog => frog_pose(clip, p),
        Wild::Fox => fox_pose(clip, p),
        _ => deer_pose(w, clip, p),
    }
}

/// Dead: down on its side, its legs out from under it, its head on the
/// ground.
pub fn lying(w: Wild) -> Pose {
    let shut = Pose { shut: 1.0, ears: -1.0, ..Pose::default() };
    match w {
        Wild::Hare => Pose { feet: [[3.4, 0.2], [1.6, 0.0], [-6.4, 0.2], [-3.6, 0.0]], lift: -1.6, pitch: -4.0, bow: -0.8, neck: -52.0, head: 26.0, ..shut },
        Wild::Frog => Pose { feet: [[1.6, 0.0], [0.4, 0.0], [-6.0, 0.0], [-3.0, 0.0]], lift: -1.4, pitch: -22.0, head: -4.0, ..shut },
        Wild::Fox => Pose { feet: [[5.6, 0.2], [2.8, 0.0], [-7.6, 0.2], [-5.0, 0.0]], lift: -6.6, neck: -56.0, head: 10.0, tail: -14.0, fold: 1.0, ..shut },
        _ => {
            let k = deer(w).size;
            Pose { feet: [[11.4 * k, 0.4], [7.0 * k, 0.0], [-13.6 * k, 0.4], [-9.0 * k, 0.0]], lift: -14.4 * k, bow: -0.4, neck: -80.0, head: 20.0, tail: 4.0, fold: 1.0, ..shut }
        }
    }
}

/// Knocked about: thrown back from it, its feet under it still.
fn struck(p: f32) -> Pose {
    let e = 1.0 - ease(0.2, 1.0, p);
    Pose { feet: [[1.2 * e, 1.6 * e], [0.0, 0.8 * e], [0.0, 0.0], [0.0, 0.0]], pitch: 7.0 * e, bow: 1.2 * e, neck: 12.0 * e, head: 18.0 * e, gape: 0.6 * e, ears: -e, tail: 30.0 * e, ..Pose::default() }
}

fn deer_pose(w: Wild, clip: &str, p: f32) -> Pose {
    match clip {
        "walk" | "trot" | "run" => going(w, clip, p),
        // Its head down in the grass, tearing at it a step at a time; up
        // now and then to chew and look, down again; up at the end.
        "graze" => {
            let down = held(p, 0.0, 0.13, 0.46, 0.55) + held(p, 0.66, 0.76, 0.90, 1.0);
            let tear = down * wave(p * 13.0).max(0.0);
            let chew = held(p, 0.52, 0.57, 0.63, 0.68);
            Pose {
                feet: [[2.2 * down, 0.0], [-0.8 * down, 0.0], [0.0; 2], [0.0; 2]],
                lift: -1.4 * down,
                pitch: -8.0 * down,
                neck: -119.0 * down + 3.0 * tear,
                head: -44.0 * down - 7.0 * tear,
                gape: 0.25 * tear + 0.25 * chew * wave(p * 22.0).abs(),
                ears: -0.1 * down + 0.8 * chew,
                look: 14.0 * chew,
                swish: 18.0 * held(p, 0.30, 0.33, 0.38, 0.42) * wave(p * 24.0),
                breath: wave(p * 4.0),
                ..Pose::default()
            }
        }
        // Heard something: up to its full height, ears at it, not a hair
        // moving but its flanks.
        "alert" => Pose { neck: 14.0, head: 6.0, lift: 0.7, pitch: 1.5, ears: 1.0 - 0.25 * held(p, 0.55, 0.58, 0.62, 0.66), tail: 28.0, breath: wave(p * 3.0), ..Pose::default() },
        "look" => {
            let up = held(p, 0.0, 0.12, 0.88, 1.0);
            let there = held(p, 0.16, 0.26, 0.74, 0.86);
            Pose { neck: 7.0 * up, head: 3.0 * up, look: 62.0 * there, ears: 0.8 * up - 0.7 * held(p, 0.45, 0.49, 0.53, 0.57), breath: wave(p * 2.0), ..Pose::default() }
        }
        // A hind foot up to its ear.
        "scratch" => {
            let e = held(p, 0.0, 0.2, 0.8, 1.0);
            let rub = wave(p * 11.0);
            Pose { feet: [[0.6 * e, 0.0], [0.0; 2], [11.5 * e + 0.8 * e * rub, 12.0 * e + 1.6 * e * rub], [1.4 * e, 0.0]], bow: 1.6 * e, pitch: -3.0 * e, neck: -48.0 * e, head: -6.0 * e, look: 30.0 * e, ears: -0.6 * e, shut: e, breath: wave(p * 3.0), ..Pose::default() }
        }
        // Over something: hands folded up to its chest, then feet thrown
        // out behind; coming down, hands reaching.
        "leap" => {
            let up = 1.0 - ease(0.15, 0.55, p);
            let down = ease(0.45, 0.95, p);
            Pose {
                feet: [[3.0 + 6.0 * down - 1.0 * up, 6.0 - 5.0 * down], [2.0 + 6.0 * down, 7.0 - 5.0 * down], [-7.0 + 2.0 * down, 1.0 + 5.0 * down], [-8.0 + 2.0 * down, 0.0 + 6.0 * down]],
                pitch: 20.0 * up - 15.0 * down,
                bow: -0.8 + 0.8 * down,
                neck: -8.0 * up + 6.0 * down,
                head: 4.0,
                tail: 76.0,
                ears: -0.6,
                ..Pose::default()
            }
        }
        "fall" => Pose { feet: [[4.0 + wave(p), 2.0], [2.6 - wave(p), 2.8], [-2.0 - wave(p), 2.4], [-3.0 + wave(p), 1.6]], pitch: -6.0, neck: 4.0, tail: 60.0, ears: -0.5, ..Pose::default() },
        "hurt" => struck(p),
        _ => still(p),
    }
}

fn fox_pose(clip: &str, p: f32) -> Pose {
    match clip {
        "walk" | "trot" | "run" => {
            let g = going(Wild::Fox, clip, p);
            // (Its tail streams level behind it, in a wave.)
            Pose { tail: if clip == "run" { 34.0 + 10.0 * (TAU * p).cos() } else { 16.0 + 4.0 * (2.0 * TAU * p).cos() }, neck: g.neck * 0.8 - if clip == "trot" { 6.0 } else { 0.0 }, ..g }
        }
        // Low, a foot at a time, its eyes on it.
        "stalk" => {
            let foot = |o: f32| {
                let (x, y) = stride(p - o, 0.7, 3.0, 1.4);
                [x, y]
            };
            Pose { feet: [foot(0.25), foot(0.75), foot(0.0), foot(0.5)], lift: -2.6 + 0.2 * wave(2.0 * p), pitch: -3.0, neck: -34.0, head: 8.0, ears: 1.0, tail: 10.0, swish: 5.0 * wave(p), ..Pose::default() }
        }
        "sniff" => {
            let e = held(p, 0.0, 0.16, 0.84, 1.0);
            Pose { feet: [[1.2 * e, 0.0], [-0.4 * e, 0.0], [0.0; 2], [0.0; 2]], pitch: -8.0 * e, lift: -0.8 * e, neck: -66.0 * e + 4.0 * e * wave(p * 3.0), head: -24.0 * e + 3.0 * e * wave(p * 16.0), ears: 0.3 * e, tail: 12.0 * e, swish: 14.0 * e * wave(p * 3.0), breath: wave(p * 9.0) * e, ..Pose::default() }
        }
        // Down on its haunches, its tail round its feet; a look, a yawn.
        "sit" => {
            let e = held(p, 0.0, 0.08, 0.93, 1.0);
            let yawn = held(p, 0.60, 0.65, 0.71, 0.76);
            Pose {
                feet: [[-1.6 * e, 0.0], [-2.0 * e, 0.0], [2.4 * e, 0.0], [2.2 * e, 0.0]],
                rear: e,
                neck: 16.0 * e + 12.0 * yawn,
                head: -2.0 * e + 24.0 * yawn,
                gape: yawn,
                shut: yawn,
                ears: 0.6 * e - 1.3 * yawn,
                look: 58.0 * held(p, 0.20, 0.25, 0.42, 0.47) - 24.0 * held(p, 0.80, 0.83, 0.88, 0.92),
                tail: -8.0 * e,
                swish: 22.0 * e * held(p, 0.45, 0.48, 0.54, 0.58),
                breath: wave(p * 6.0),
                ..Pose::default()
            }
        }
        "look" => {
            let up = held(p, 0.0, 0.10, 0.9, 1.0);
            Pose { neck: 12.0 * up, head: 2.0 * up, look: 60.0 * held(p, 0.14, 0.22, 0.44, 0.54) - 20.0 * held(p, 0.58, 0.64, 0.80, 0.88), ears: 0.9 * up, breath: wave(p * 2.0), swish: 10.0 * wave(p * 2.0) * up, ..Pose::default() }
        }
        "alert" => Pose { feet: [[0.6, 2.2], [0.0; 2], [0.0; 2], [0.0; 2]], neck: 14.0, head: 2.0, ears: 1.0, lift: 0.3, tail: 14.0, breath: wave(p * 2.0), ..Pose::default() },
        // A mouse under the snow: straight up, then nose first down on it.
        "pounce" => {
            let (up, down) = (1.0 - ease(0.10, 0.5, p), ease(0.40, 0.85, p));
            let over = 1.0 - up;
            Pose {
                feet: [[2.0 + 3.6 * down, 3.4 - 2.4 * down], [1.0 + 3.6 * down, 4.2 - 2.4 * down], [-3.4 + 1.0 * over, 0.6 + 4.6 * down], [-4.4 + 1.0 * over, 5.0 * down]],
                pitch: 34.0 * up - 46.0 * down,
                bow: 0.4 + 1.5 * over * (1.0 - down),
                neck: -10.0 * up - 24.0 * over,
                head: -20.0 * over,
                ears: 1.0,
                tail: 20.0 + 50.0 * down,
                ..Pose::default()
            }
        }
        "leap" => {
            let d = deer_pose(Wild::Doe, "leap", p);
            Pose { feet: d.feet.map(|[x, y]| [x * 0.62, y * 0.55]), tail: 30.0, ..d }
        }
        "fall" => Pose { feet: [[2.6 + wave(p), 1.2], [1.4 - wave(p), 1.8], [-1.0 - wave(p), 1.4], [-2.0 + wave(p), 1.0]], pitch: -6.0, tail: 44.0 + 8.0 * wave(p), ears: -0.4, ..Pose::default() },
        "hurt" => Pose { tail: 10.0, ..struck(p) },
        _ => Pose { swish: 9.0 * wave(p), ..still(p) },
    }
}

fn hare_pose(clip: &str, p: f32) -> Pose {
    // (Its nose never stops.)
    let nose = |of: f32| 0.5 * wave(p * of);
    match clip {
        // Off its hind feet, long; its hands come down; then its feet are
        // thrown through past them, its back bowed, to push off again.
        "hop" => {
            let throw = 1.0 - ease(0.0, 0.30, p);
            let tuck = ease(0.50, 0.95, p);
            let reach = ease(0.05, 0.40, p) * (1.0 - ease(0.72, 1.0, p));
            Pose {
                feet: [
                    [-0.6 + 4.2 * reach - 2.6 * tuck, 2.2 * (1.0 - tuck) + 0.4 * reach],
                    [-1.4 + 4.2 * reach - 2.0 * tuck, 1.6 * (1.0 - tuck) + 0.6 * reach],
                    [-3.6 - 2.2 * reach * (1.0 - tuck) + 7.0 * tuck, 1.4 * reach],
                    [-4.4 - 2.2 * reach * (1.0 - tuck) + 7.0 * tuck, 1.0 * reach],
                ],
                pitch: 19.0 * throw + 6.0 * reach - 13.0 * tuck,
                bow: -0.9 * reach * (1.0 - tuck) + 1.5 * tuck,
                neck: -6.0 * throw + 6.0 * tuck,
                ears: -0.75 - 0.25 * wave(p * 0.5),
                tail: 20.0,
                ..Pose::default()
            }
        }
        // Sat up, washing its face with both hands, an ear drawn down.
        "groom" => {
            let e = held(p, 0.0, 0.10, 0.88, 1.0);
            let ear = held(p, 0.52, 0.58, 0.78, 0.84);
            let rub = wave(p * 12.0) * e;
            Pose { rear: 0.86 * e, feet: [[-0.6 * e, (3.2 + 1.3 * rub) * e], [-0.9 * e, (3.2 - 1.3 * rub * (1.0 - ear)) * e], [0.0; 2], [0.0; 2]], neck: -16.0 * e, head: -26.0 * e + 5.0 * rub, ears: -0.35 * e - 0.6 * ear, look: 26.0 * e, shut: held(p, 0.2, 0.24, 0.46, 0.5), breath: nose(20.0), ..Pose::default() }
        }
        "nibble" => {
            let e = held(p, 0.0, 0.12, 0.86, 1.0);
            Pose { pitch: -5.0 * e, neck: -34.0 * e, head: -22.0 * e + 2.6 * e * wave(p * 18.0), gape: 0.3 * e * wave(p * 18.0).abs(), feet: [[0.8 * e, 0.0], [0.2 * e, 0.0], [0.0; 2], [0.0; 2]], ears: -0.2 * e + 0.8 * held(p, 0.44, 0.47, 0.54, 0.58), breath: nose(18.0), ..Pose::default() }
        }
        "look" => {
            let e = held(p, 0.0, 0.10, 0.88, 1.0);
            Pose { rear: e, feet: [[-0.4 * e, 0.4 * e], [-0.8 * e, 0.1 * e], [0.0; 2], [0.0; 2]], neck: 10.0 * e, ears: e, look: 55.0 * held(p, 0.24, 0.30, 0.48, 0.56) - 15.0 * held(p, 0.60, 0.65, 0.76, 0.82), breath: nose(22.0), ..Pose::default() }
        }
        // Flat to the ground, ears down: it hasn't been seen.
        "alert" => Pose { lift: -0.9, pitch: -3.0, bow: -0.5, neck: 6.0, ears: 1.0, breath: wave(p * 9.0) * 0.8, ..Pose::default() },
        "fall" => Pose { feet: [[2.2, 1.2 + 0.4 * wave(p)], [1.6, 1.8 - 0.4 * wave(p)], [-0.6, 0.6], [-1.4, 0.8]], pitch: -9.0, ears: 0.2, ..Pose::default() },
        "hurt" => struck(p),
        _ => Pose { ears: 0.5 * held(p, 0.40, 0.43, 0.50, 0.55), breath: nose(17.0), ..Pose::default() },
    }
}

fn frog_pose(clip: &str, p: f32) -> Pose {
    match clip {
        // Thrown out straight, legs trailing; drawn up again to land.
        "hop" => {
            let long = ease(0.0, 0.16, p) * (1.0 - ease(0.52, 0.92, p));
            let reach = ease(0.45, 0.9, p);
            Pose {
                feet: [[-2.6 * long + 1.8 * reach, 1.6 * long + 0.5 * reach], [-3.0 * long + 1.8 * reach, 1.8 * long + 0.7 * reach], [-8.6 * long, 1.8 * long], [-9.4 * long, 1.2 * long]],
                pitch: 6.0 * (1.0 - ease(0.0, 0.4, p)) - 22.0 * reach * (1.0 - ease(0.85, 1.0, p)),
                lift: 0.8 * long,
                shut: 0.0,
                ..Pose::default()
            }
        }
        // Its throat blown up like a bladder, twice.
        "croak" => {
            let e = held(p, 0.08, 0.20, 0.34, 0.44) + held(p, 0.52, 0.64, 0.78, 0.92);
            Pose { breath: 1.0 * e, pitch: 5.0 * e, gape: 0.0, lift: 0.3 * e, ..Pose::default() }
        }
        "look" => Pose { pitch: 7.0 * held(p, 0.0, 0.1, 0.9, 1.0), feet: [[-0.8 * held(p, 0.0, 0.1, 0.9, 1.0), 0.0], [0.0; 2], [0.0; 2], [0.0; 2]], shut: held(p, 0.40, 0.43, 0.47, 0.50), breath: 0.25 * wave(p * 5.0), ..Pose::default() },
        "alert" => Pose { lift: -0.7, pitch: -4.0, breath: 0.2 * wave(p * 6.0), ..Pose::default() },
        "fall" => Pose { feet: [[1.4, 0.8 + 0.5 * wave(p)], [0.8, 1.2 - 0.5 * wave(p)], [-3.4, 0.6], [-4.0, 1.0]], pitch: -12.0, ..Pose::default() },
        "hurt" => Pose { neck: 0.0, head: 0.0, ..struck(p) },
        _ => Pose { breath: 0.3 * wave(p * 5.0), shut: held(p, 0.70, 0.72, 0.75, 0.77), ..Pose::default() },
    }
}

/// How a deer's made.
#[derive(Clone, Copy)]
pub struct Deer {
    pub size: f32,
    /// How deep its body is, how long its neck, how big its head.
    deep: f32,
    neck: f32,
    head: f32,
    mane: bool,
    antlers: bool,
    spots: bool,
}

pub fn deer(w: Wild) -> Deer {
    match w {
        Wild::Stag => Deer { size: 1.12, deep: 1.08, neck: 1.0, head: 1.0, mane: true, antlers: true, spots: false },
        Wild::Fawn => Deer { size: 0.62, deep: 0.80, neck: 0.82, head: 1.24, mane: false, antlers: false, spots: true },
        _ => Deer { size: 1.0, deep: 0.94, neck: 1.0, head: 0.96, mane: false, antlers: false, spots: false },
    }
}

/// The trunk's frame: `v` from its middle, turned and moved as it holds it.
fn trunk(mid: V, pitch: f32, lift: f32, about: V) -> impl Fn(V) -> V {
    move |v: V| about + (mid + v - about).pitch(pitch) + V(0.0, lift, 0.0)
}

/// A foreleg: from the elbow to the hoof, its knee ahead; and its foot.
#[allow(clippy::too_many_arguments)]
fn foreleg(b: &mut Body, from: V, toe: V, (l1, l2): (f32, f32), (r0, r1, r2): (f32, f32, f32), (fur, shin): (Ramp, Ramp), hoof: char, k: f32) {
    let (knee, foot) = joint(from, toe + V(0.0, 1.0 * k, 0.0), l1, l2, V(1.0, 0.0, 0.0));
    b.limb(from, knee, r0, r1, fur);
    b.limb(knee, foot, r1 * 0.92, r2, shin);
    b.line(foot + V(0.0, -0.6 * k, 0.0), foot + V(0.9 * k, -0.9 * k, 0.0), 0.5, hoof);
    b.dot(foot + V(0.0, -0.9 * k, 0.0), hoof);
}

/// A hind leg: a thigh, its knee ahead, its hock behind, a long cannon.
#[allow(clippy::too_many_arguments)]
fn hindleg(b: &mut Body, from: V, toe: V, (dx, dy, flat): (f32, f32, f32), (l1, l2, cannon): (f32, f32, f32), (r0, r1, r2): (f32, f32, f32), (fur, shin): (Ramp, Ramp), hoof: char, k: f32) {
    // (Pushing off, its hock comes over the toe; thrown ahead, behind it.)
    let lean = (2.1 - 0.16 * dx / k + 0.42 * dy / k).clamp(-1.5, 6.0) * k;
    // (Dead: laid out along the ground behind it.)
    let lean = lean + (-0.9 * cannon - lean) * flat;
    let foot = toe + V(0.0, 1.0 * k, 0.0);
    let hock = foot + V(-lean, (cannon * cannon - lean * lean).max(1.0).sqrt(), 0.0);
    let (knee, hock) = joint(from, hock, l1, l2, V(1.0, 0.25, 0.0));
    b.limb(from, knee, r0, r1, fur);
    b.limb(knee, hock, r1 * 0.9, r2 * 1.15, fur);
    b.limb(hock, foot, r2 * 1.1, r2, shin);
    b.line(foot + V(0.0, -0.6 * k, 0.0), foot + V(0.9 * k, -0.9 * k, 0.0), 0.5, hoof);
    b.dot(foot + V(0.0, -0.9 * k, 0.0), hoof);
}

pub fn draw_deer(b: &mut Body, m: Deer, p: &Pose) {
    let k = m.size;
    let d = m.deep * k;
    let at = trunk(V(0.0, 18.6 * k, 0.0), p.pitch, p.lift, V(0.0, 18.6 * k, 0.0));
    let (hip, shoulder) = (at(V(-8.2 * k, 0.4 * k, 0.0)), at(V(7.4 * k, 0.5 * k, 0.0)));
    let back = at(V(-0.4 * k, (-0.7 + p.bow) * k, 0.0));
    for (i, z) in [(1usize, -2.2f32), (3, -2.5), (0, 2.2), (2, 2.5)] {
        let far = z < 0.0;
        let (fur, shin) = if far { (FAR, "aab") } else { (FUR, "abcd") };
        let [dx, dy] = p.feet[i];
        let toe = V(DEER_FEET[i] * k + dx, dy + p.ground[i], z * k * 0.9);
        if i < 2 {
            foreleg(b, shoulder + V(-0.2 * k, -3.0 * k, z * k), toe, (7.3 * k, 7.6 * k), (2.3 * k, 1.15 * k, 0.72 * k), (fur, shin), 'h', k);
        } else {
            hindleg(b, hip + V(-0.4 * k, -1.2 * k, z * k), toe, (dx, dy, p.fold), (7.2 * k, 6.6 * k, 7.6 * k), (3.5 * k, 1.7 * k, 0.78 * k), (fur, shin), 'h', k);
        }
    }
    // Its body: a deep chest, a narrow waist, the rump.
    let breath = 0.18 * p.breath * k;
    b.limb(hip, back, 4.3 * d, 4.2 * d + breath, FUR);
    b.limb(back, shoulder, 4.2 * d + breath, 4.7 * d, FUR);
    b.limb(hip + V(3.0 * k, -2.4 * d, 0.8 * k), shoulder + V(-2.0 * k, -2.6 * d, 0.8 * k), 2.0 * d, 2.3 * d + breath, BELLY);
    // Its tail: down over a pale rump; up, a flag.
    let root = hip + V(-3.7 * d, 1.9 * d, 0.0);
    b.limb(hip + V(-2.9 * d, 0.2 * d, 1.2 * k), hip + V(-2.5 * d, -1.8 * d, 1.6 * k), 1.7 * k, 1.2 * k, WHITE);
    let swing = (-112.0 + p.tail * 1.9 + p.pitch * 0.5).to_radians();
    let tip = root + V(-(swing + 1.0).cos().max(0.15) * 1.6 * k, swing.sin() * 4.2 * k, 0.06 * p.swish * k);
    if p.tail > 24.0 {
        b.limb(root, tip, 1.3 * k, 0.8 * k, WHITE);
        b.line(root + V(0.6 * k, 0.4 * k, 0.0), tip + V(0.5 * k, 0.0, 0.0), 0.2, 'b');
    } else {
        b.limb(root, tip, 1.2 * k, 0.7 * k, "abc");
        b.dot(tip + V(-0.4 * k, 0.0, 0.6), 'V');
    }
    if m.spots {
        for (x, y) in [(-9.0, 2.6), (-6.4, 3.2), (-3.4, 2.8), (-0.4, 3.0), (2.8, 2.6), (-7.6, 0.2), (-4.6, 0.4), (-1.6, 0.2), (1.4, 0.4), (4.2, 0.6)] {
            b.dot(at(V(x * k, y * k, 4.2 * k)), 's');
        }
    }
    // Its neck, and its head.
    let base = shoulder + V(1.0 * k, 1.6 * k, 0.0).pitch(p.pitch * 0.5);
    let up = 58.0 + p.neck + p.pitch * 0.4;
    let long = 11.4 * k * m.neck;
    let poll = base + V(long, 0.0, 0.0).pitch(up);
    let (thick, thin) = if m.mane { (4.0, 2.9) } else { (3.3, 1.95) };
    // (Bent: it leaves the shoulder lower than it goes on.)
    let bend = base.to(poll, 0.5) + V(0.8 * k, -0.7 * k, 0.0).pitch(up - 58.0);
    let fur = if m.mane { "aabcd" } else { FUR };
    b.limb(base, bend, thick * d, (thick + thin) * 0.5 * k, fur);
    b.limb(bend, poll, (thick + thin) * 0.5 * k, thin * k, fur);
    if m.mane {
        for i in 0..4 {
            let on = base.to(bend, i as f32 / 3.5) + V(1.4 * k, -3.0 * k, 1.0).pitch(up - 58.0);
            b.line(on, on + V(-0.6, -1.8 * k, 0.0), 0.6, if i % 2 == 0 { 'a' } else { 'b' });
        }
    } else {
        b.limb(bend + V(1.0, -1.2 * k, 0.6).pitch(up - 58.0), poll + V(0.6, -1.0 * k, 0.6).pitch(up - 58.0), 0.9 * k, 0.8 * k, BELLY);
    }
    let q = k * m.head;
    let turn = p.look + if m.antlers { 20.0 } else { 16.0 };
    let nod = -20.0 + p.head + (p.neck * 0.18);
    let head = |v: V| poll + (v * q).pitch(nod).yaw(turn);
    for side in [-1.0f32, 1.0] {
        let root = head(V(-0.9, 1.5, 1.3 * side));
        let fwd = p.ears;
        let tip = head(V(-4.0 + 3.6 * fwd.max(0.0) - 1.4 * (-fwd).max(0.0), 4.0 + 1.6 * fwd, (4.4 - 1.2 * fwd.abs()) * side));
        let mid = root.to(tip, 0.55);
        b.limb(root, mid, 0.7 * q, 1.35 * q, if side < 0.0 { FAR } else { FUR });
        b.limb(mid, tip, 1.35 * q, 0.45 * q, if side < 0.0 { FAR } else { FUR });
        b.line(root.to(tip, 0.35) + V(0.0, 0.0, 0.6), root.to(tip, 0.75) + V(0.0, 0.0, 0.6), 1.0, 'E');
    }
    b.limb(head(V(-0.4, 0.2, 0.0)), head(V(2.0, -0.2, 0.0)), 2.45 * q, 2.0 * q, FUR);
    b.limb(head(V(2.0, -0.4, 0.0)), head(V(6.0, -1.2, 0.0)), 1.75 * q, 1.15 * q, FUR);
    let jaw = |v: V| head((v - V(1.0, -1.4, 0.0)).pitch(-26.0 * p.gape) + V(1.0, -1.4, 0.0));
    b.limb(jaw(V(1.8, -1.9, 0.2)), jaw(V(5.4, -2.1, 0.2)), 0.95 * q, 0.7 * q, BELLY);
    b.dot(head(V(6.8, -0.8, 0.3)), 'n');
    b.dot(head(V(6.8, -1.6, 0.3)), 'n');
    for side in [-1.0f32, 1.0] {
        b.eye(head(V(2.0, 0.6, 2.1 * side)), V(0.5, 0.0, side).yaw(turn), p.shut, k > 0.8);
    }
    if m.antlers {
        for side in [-1.0f32, 1.0] {
            // The beam: back and out, then over ahead again at its tip;
            // three points off the front of it (the far one's are fewer:
            // they'd only be a thicket).
            let bone: Ramp = if side < 0.0 { "xxy" } else { "xyz" };
            let off = if side < 0.0 { 2.6 } else { -0.6 };
            let on = |x: f32, y: f32, z: f32| head(V(x + off * (y - 1.8) / 11.0, y, z * side));
            let beam = [on(-0.4, 1.8, 0.9), on(-3.4, 4.0, 2.2), on(-6.0, 7.4, 3.6), on(-6.2, 11.0, 4.2), on(-3.6, 14.0, 3.8)];
            for (i, s) in beam.windows(2).enumerate() {
                b.limb(s[0], s[1], (1.0 - 0.1 * i as f32) * q, (0.9 - 0.14 * i as f32) * q, bone);
            }
            let tines = [(on(-1.2, 2.4, 1.2), on(3.2, 5.0, 2.8)), (on(-6.0, 8.0, 3.7), on(-1.6, 10.2, 6.6)), (on(-6.2, 10.6, 4.2), on(-8.4, 14.2, 7.0))];
            for (i, (from, to)) in tines.into_iter().enumerate() {
                if side < 0.0 && i == 1 {
                    continue;
                }
                b.limb(from, to, 0.66 * q, 0.4 * q, bone);
                b.dot(to, 'z');
            }
        }
    }
}

pub fn fox(b: &mut Body, p: &Pose) {
    // (Sat: its rump on the ground, its chest over its hands.)
    let sat = p.rear;
    let at = trunk(V(0.0, 9.4 - 0.6 * sat, 0.0), p.pitch + 40.0 * sat, p.lift, V(0.0, 9.4 - 0.6 * sat, 0.0));
    let (hip, shoulder) = (at(V(-5.4, 0.2, 0.0)), at(V(5.2, 0.1, 0.0)));
    let back = at(V(-0.4, 0.1 + p.bow, 0.0));
    // Its brush, under everything: from the rump, in a curve, white-tipped.
    let mut a = hip + V(-2.2, 1.0, -0.4);
    let wave = |i: f32| p.swish * 0.05 * (0.4 + i);
    for i in 0..4 {
        let t = i as f32;
        let turn = (200.0 + 6.0 * t - p.tail * (1.15 - 0.12 * t) - if sat > 0.0 { sat * (8.0 - 14.0 * t) } else { 0.0 }) + p.pitch * 0.4;
        let c = a + V(3.6 * turn.to_radians().cos(), 3.6 * turn.to_radians().sin() + 0.14 * p.swish * (t - 1.0) * 0.5, wave(t));
        // (Lying on the ground, not through it.)
        let c = V(c.0, c.1.max(1.4 + p.ground[2].max(p.ground[3]) * 0.6), c.2);
        let (r0, r1) = [(1.1, 1.7), (1.8, 2.35), (2.35, 2.1), (1.9, 0.7)][i];
        b.limb(a, c, r0, r1, if i == 3 { WHITE } else { FUR });
        a = c;
    }
    for (i, z) in [(1usize, -1.5f32), (3, -1.7), (0, 1.5), (2, 1.7)] {
        let far = z < 0.0;
        // (Black stockings.)
        let (fur, shin) = if far { (FAR, "ABB") } else { (FUR, "ABC") };
        let [dx, dy] = p.feet[i];
        let toe = V(FOX_FEET[i] + dx, dy + p.ground[i], z * 0.9);
        if i < 2 {
            foreleg(b, shoulder + V(0.0, -1.6, z), toe, (3.9, 4.2), (1.5, 0.95, 0.72), (fur, shin), 'B', 0.72);
        } else {
            hindleg(b, hip + V(-0.1, -0.7, z), toe, (dx, dy, p.fold), (4.0, 3.8, 3.9), (2.3, 1.2, 0.74), (fur, shin), 'B', 0.72);
        }
    }
    let breath = 0.16 * p.breath;
    b.limb(hip, back, 2.75, 2.6 + breath, FUR);
    b.limb(back, shoulder, 2.6 + breath, 3.0, FUR);
    b.limb(back + V(0.6, -1.3, 0.6), shoulder + V(0.8, -1.5, 0.6), 1.2, 1.8, BELLY);
    let base = shoulder + V(0.8, 0.9, 0.0);
    let up = 38.0 + p.neck + p.pitch * 0.3;
    let poll = base + V(5.4, 0.0, 0.0).pitch(up);
    b.limb(base, poll, 2.7, 2.1, FUR);
    b.limb(base + V(1.2, -1.3, 0.8), poll + V(0.8, -1.2, 0.7).pitch(up - 38.0), 1.7, 1.3, WHITE);
    let turn = p.look + 16.0;
    let head = |v: V| poll + v.pitch(-10.0 + p.head + p.neck * 0.15).yaw(turn);
    for side in [-1.0f32, 1.0] {
        let e = p.ears;
        let (f, r) = (head(V(1.1, 1.2, 0.8 * side)), head(V(-1.7, 0.8, 1.9 * side)));
        let tip = head(V(-0.7 + 0.6 * e.max(0.0) - 2.2 * (-e).max(0.0), 4.3 - 1.6 * (-e).max(0.0), 2.4 * side));
        b.skin(f, r, tip, if side < 0.0 { "aab" } else { "cdf" });
        b.line(f.to(r, 0.45).to(tip, 0.25), f.to(r, 0.45).to(tip, 0.6), 0.6, 'E');
        b.dot(tip, 'A');
    }
    b.limb(head(V(-0.2, 0.0, 0.0)), head(V(1.2, -0.2, 0.0)), 2.2, 1.8, FUR);
    b.limb(head(V(1.4, -0.4, 0.0)), head(V(4.9, -1.1, 0.0)), 1.3, 0.65, FUR);
    let jaw = |v: V| head((v - V(0.9, -1.0, 0.0)).pitch(-40.0 * p.gape) + V(0.9, -1.0, 0.0));
    b.limb(jaw(V(0.8, -1.3, 0.5)), jaw(V(4.0, -1.7, 0.2)), 0.9, 0.5, WHITE);
    b.dot(head(V(5.3, -0.9, 0.3)), 'n');
    for side in [-1.0f32, 1.0] {
        b.eye(head(V(1.6, 0.4, 1.5 * side)), V(0.5, 0.0, side).yaw(turn), p.shut, false);
    }
}

pub fn hare(b: &mut Body, p: &Pose) {
    // (Up on its haunches: its back over its hind feet, not level.)
    let sat = p.rear;
    let at = trunk(V(0.0, 4.6, 0.0), p.pitch + 58.0 * sat, p.lift, V(-3.0, 4.2, 0.0));
    let (hip, shoulder) = (at(V(-3.2, -0.3, 0.0)), at(V(2.9, 0.0, 0.0)));
    let back = at(V(-0.8, 1.0 + 0.9 * p.bow, 0.0));
    // Its scut.
    let tail = hip + V(-3.2, 0.9 + 0.03 * p.tail, 0.0).pitch(p.pitch * 0.5 + 26.0 * sat);
    b.limb(tail, tail + V(-0.4, 0.5, 0.0), 1.45, 1.1, WHITE);
    for (i, z) in [(1usize, -1.3f32), (3, -1.7), (0, 1.4), (2, 1.9)] {
        let far = z < 0.0;
        let fur = if far { FAR } else { FUR };
        let [dx, dy] = p.feet[i];
        if i < 2 {
            // (Sat up, its hands are by its chest.)
            let down = V(HARE_FEET[i] + dx, dy + p.ground[i] + 0.7, z);
            let held = shoulder + V(2.9 + dx, -2.2 + dy * 0.6, z * 0.8);
            let toe = down.to(held, super::super::ease(0.15, 0.7, sat));
            let from = shoulder + V(0.2, -1.1, z);
            let (elbow, hand) = joint(from, toe, 2.2, 2.5, V(-1.0, -0.2, 0.0));
            b.limb(from, elbow, 1.35, 0.95, fur);
            b.limb(elbow, hand, 0.9, 0.72, if far { "abb" } else { "bcd" });
        } else {
            let toe = V(HARE_FEET[i] + 2.4 + dx, dy + p.ground[i] + 0.7, z);
            // (Pushing off, up on its toes; else its long foot's flat.)
            let push = ease(0.4, 5.0, -dx);
            let heel = toe + V(-4.2 + 1.8 * push, 0.1 + 2.9 * push, 0.0);
            let from = hip + V(0.3, -0.2, z);
            let (knee, heel) = joint(from, heel, 3.0, 3.0, V(1.0, 0.45, 0.0));
            b.limb(from, knee, if far { 2.4 } else { 2.9 }, 1.7, if far { fur } else { "bccdf" });
            b.limb(knee, heel, 1.5, 0.95, fur);
            b.limb(heel, toe, 0.85, 0.72, if far { "abb" } else { "bcd" });
        }
    }
    let breath = 0.12 * p.breath;
    b.limb(hip, back, 3.0, 3.1 + breath, FUR);
    b.limb(back, shoulder, 3.1 + breath, 2.4, FUR);
    b.limb(back + V(0.4, -1.7, 0.4).pitch(50.0 * sat), shoulder + V(0.3, -1.0, 0.5).pitch(50.0 * sat), 1.3, 1.5, BELLY);
    // Its head, and its ears: longer than it.
    let up = 44.0 + p.neck + p.pitch * 0.35 + 10.0 * sat;
    let skull = shoulder + V(4.1, 0.0, 0.0).pitch(up);
    b.limb(shoulder, skull, 2.2, 1.9, FUR);
    let turn = p.look + 12.0;
    let head = |v: V| skull + v.pitch(-8.0 + p.head + p.pitch * 0.2 + p.neck * 0.2).yaw(turn);
    for side in [-1.0f32, 1.0] {
        let e = p.ears;
        // (From laid along its back, to straight up.)
        let lean = (112.0 - 22.0 * e.max(0.0) + 52.0 * (-e).max(0.0) + if side < 0.0 { 9.0 - 6.0 * e } else { 0.0 }).to_radians();
        let root = head(V(-0.6, 1.3, 0.8 * side));
        let way = V(lean.cos(), lean.sin(), (0.16 + 0.12 * e.max(0.0)) * side).yaw(turn);
        let (mid, tip) = (root + way * 3.6, root + way * 7.2);
        let fur = if side < 0.0 { "abb" } else { "bcd" };
        b.limb(root, mid, 0.75, 1.15, fur);
        b.limb(mid, tip, 1.15, 0.5, fur);
        b.line(root + way * 1.4, root + way * 5.0, 1.0, if side < 0.0 { 'e' } else { 'E' });
        b.dot(tip, 'a');
    }
    b.limb(head(V(-0.2, 0.0, 0.0)), head(V(1.6, -0.5, 0.0)), 2.15, 1.6, FUR);
    b.limb(head(V(1.4, -1.1, 0.5)), head(V(2.2, -1.2, 0.3)), 1.1, 0.8, BELLY);
    b.dot(head(V(3.1, -0.2 + 0.4 * p.breath.max(0.0), 0.3)), 'n');
    for side in [-1.0f32, 1.0] {
        b.eye(head(V(0.9, 0.3, 1.8 * side)), V(0.5, 0.0, side).yaw(turn), p.shut, true);
    }
}

pub fn frog(b: &mut Body, p: &Pose) {
    let at = trunk(V(0.0, 3.6, 0.0), p.pitch + 24.0, p.lift, V(-1.0, 3.0, 0.0));
    let (hip, chest) = (at(V(-3.4, -0.4, 0.0)), at(V(2.2, 0.0, 0.0)));
    for (i, z) in [(1usize, -1.9f32), (3, -2.4), (0, 1.9), (2, 2.5)] {
        let far = z < 0.0;
        let skin = if far { FAR } else { FUR };
        let [dx, dy] = p.feet[i];
        if i < 2 {
            let hand = V(FROG_FEET[i] + dx, dy + p.ground[i] + 0.5, z * 1.1);
            let from = chest + V(-0.2, -1.2, z * 0.8);
            let (elbow, hand) = joint(from, hand, 2.1, 2.2, V(-0.7, 0.0, 0.6 * z.signum()));
            b.limb(from, elbow, 0.95, 0.7, skin);
            b.limb(elbow, hand, 0.68, 0.55, skin);
            b.line(hand + V(0.0, -0.2, 0.0), hand + V(1.5, -0.2, 0.0), 0.4, if far { 'b' } else { 'd' });
        } else {
            // A long thigh, a long shin, a long foot, folded in a Z.
            let ankle = V(FROG_FEET[i] - 1.4 + dx, dy + p.ground[i] + 0.8, z * 1.15);
            let from = hip + V(0.2, 0.0, z * 0.6);
            let (knee, ankle) = joint(from, ankle, 4.4, 4.6, V(1.0, 0.5, 0.0));
            let out = ease(1.0, 7.0, -dx);
            b.limb(from, knee, 1.75, 1.15, skin);
            b.limb(knee, ankle, 1.05, 0.7, skin);
            // (Flat ahead of its ankle; trailing, pointed out behind.)
            let toe = ankle + V(3.4 - 6.4 * out, -0.3 - 0.4 * out, 0.0);
            b.limb(ankle, toe, 0.68, 0.5, if far { "abb" } else { "bcd" });
            if !far {
                b.line(from.to(knee, 0.45) + V(0.0, 1.0, 1.0), from.to(knee, 0.7) + V(0.0, 0.6, 1.0), 0.8, 'a');
            }
        }
    }
    b.limb(hip, chest, 2.35, 2.9, FUR);
    // Its throat, and what it can blow it up to.
    let puff = p.breath.max(0.0);
    b.limb(chest + V(0.6, -1.3, 0.5), chest + V(2.4 + 0.8 * puff, -1.0 - 0.5 * puff, 0.5), 1.6, 1.3 + 1.9 * puff * puff, BELLY);
    let nose = chest + V(3.6, 0.5, 0.0).pitch(p.pitch * 0.5);
    b.limb(chest + V(0.4, 0.8, 0.0), nose, 2.4, 1.35, FUR);
    b.line(nose + V(0.6, -0.7, 1.5), chest + V(0.8, -0.3, 2.6), 0.5, 'a');
    b.dot(nose + V(0.6, 0.6, 0.8), 'a');
    for (x, y) in [(-3.4, 1.4), (-1.0, 2.0), (-2.0, 0.2)] {
        b.dot(at(V(x, y, 2.4)), 'b');
    }
    for side in [-1.0f32, 1.0] {
        let eye = chest + V(1.7, 3.0, 1.35 * side).pitch(p.pitch * 0.5);
        b.limb(eye, eye + V(0.2, 0.0, 0.0), 1.3, 1.2, if p.shut > 0.5 { FUR } else { "eEE" });
        if p.shut < 0.5 {
            b.dot(eye + V(0.3, -0.1, 1.3), 'k');
            b.dot(eye + V(1.1, -0.1, 1.2), 'k');
        }
    }
}
