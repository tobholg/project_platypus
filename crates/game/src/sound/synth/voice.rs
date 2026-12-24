//! A woman's voice: the ghost bride's. Crying to herself, the breath she
//! draws, her shriek, the scream that comes after it, what she lets out
//! when she's struck.
//!
//! The folds are a stack of harmonics, each as loud as the throat lets it
//! be at its own pitch (the formants worked out in the frequency domain:
//! no filters to ring or blow up under a scream sliding an octave), with
//! breath through the same throat. A scream isn't a loud note but one
//! that's breaking: it flutters, drops into half its pitch, and rasps.

use serde::Deserialize;
use std::f32::consts::{PI, TAU};

use super::{Buf, Filter, Pass, Rng, Wander, frames};

/// What she does with it.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum Take {
    /// Crying, with nobody to hear: caught breaths on the way down, a
    /// shaking one in.
    Sob,
    /// Air drawn in, a long way.
    Inhale,
    /// Short, up out of nowhere.
    Shriek,
    /// All she has.
    Scream,
    /// Struck.
    Gasp,
    /// Low, rising, and not only one of her.
    Moan,
    /// Something said, not to you.
    Whisper,
}

/// A throat at a moment: its three resonances (Hz).
type Vowel = [f32; 3];
const AH: Vowel = [880.0, 1450.0, 2900.0];
const EH: Vowel = [690.0, 1950.0, 2850.0];
const OO: Vowel = [390.0, 900.0, 2600.0];
const UH: Vowel = [600.0, 1250.0, 2700.0];

fn to(a: Vowel, b: Vowel, k: f32) -> Vowel {
    let k = k.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

/// How she's sounding, at a moment.
#[derive(Clone, Copy)]
struct Say {
    hz: f32,
    /// How loud the folds, how loud the breath.
    voice: f32,
    breath: f32,
    /// Pressed: how much of the top there is (0 a murmur, 1 a scream).
    press: f32,
    /// Breaking (0..1).
    rough: f32,
    vowel: Vowel,
}

/// How much of a tone at `hz` gets out of a throat shaped so.
fn throat(hz: f32, v: Vowel) -> f32 {
    let wide = [110.0, 150.0, 240.0];
    let loud = [1.0, 0.72, 0.42];
    let through: f32 = (0..3).map(|i| loud[i] / (1.0 + ((hz - v[i]) / wide[i]).powi(2))).sum();
    through + 0.05
}

/// So many of the folds' harmonics are worked out.
const HARMONICS: usize = 40;
/// How often the throat's looked at again (frames).
const EVERY: usize = 48;

fn sing(secs: f32, sr: f32, rng: &mut Rng, say: impl Fn(f32) -> Say) -> Vec<f32> {
    let n = frames(secs, sr);
    let mut air: [Filter; 3] = std::array::from_fn(|i| Filter::new(Pass::Band, [3.0, 4.0, 3.0][i], sr));
    let mut hiss = Filter::new(Pass::High, 0.7, sr);
    let mut flutter = Wander::new(rng, 46.0);
    let mut drift = Wander::new(rng, 7.0);
    let mut breaks = Wander::new(rng, 9.0);
    let (mut ph, mut half) = (rng.unit(), 0.0f32);
    let mut gains = [0.0f32; HARMONICS];
    let mut was = gains;
    let mut now = say(0.0);
    let dt = 1.0 / sr;
    (0..n)
        .map(|i| {
            let t = i as f32 * dt;
            if i % EVERY == 0 {
                now = say(t);
                was = gains;
                // (Pressed, the harmonics hardly fall off; murmured, fast.)
                let falls = 2.3 - 1.75 * now.press;
                for (k, g) in gains.iter_mut().enumerate() {
                    let hz = now.hz * (k + 1) as f32;
                    *g = if hz < sr * 0.42 { ((k + 1) as f32).powf(-falls) * throat(hz, now.vowel) } else { 0.0 };
                }
            }
            let shake = (flutter.tick(rng, dt) - 0.5) * 0.11 * now.rough + (drift.tick(rng, dt) - 0.5) * 0.045;
            let hz = now.hz * (1.0 + shake);
            ph = (ph + hz * dt).fract();
            half = (half + hz * 0.5 * dt).fract();
            let x = (i % EVERY) as f32 / EVERY as f32;
            // The stack, by the angle-sum rule: no sine per harmonic.
            let (s1, c1) = (TAU * ph).sin_cos();
            let (mut s, mut c) = (s1, c1);
            let mut folds = 0.0;
            for k in 0..HARMONICS {
                folds += s * (was[k] + (gains[k] - was[k]) * x);
                (s, c) = (s * c1 + c * s1, c * c1 - s * s1);
            }
            // (Breaking: every other beat of them weaker, coming and going;
            // and a rasp.)
            let broken = now.rough * (0.35 + 0.65 * breaks.tick(rng, dt));
            folds *= 1.0 - broken * (0.5 + 0.5 * (TAU * half).sin());
            folds *= 1.0 + rng.noise() * 0.5 * broken;
            let folds = (folds * (1.0 + 2.4 * now.rough)).tanh();
            let noise = rng.noise();
            let through: f32 = (0..3).map(|k| air[k].tick(noise, now.vowel[k]) * [0.8, 0.8, 0.7][k]).sum();
            let air = through + hiss.tick(noise, 4200.0) * 0.16;
            folds * now.voice + air * now.breath
        })
        .collect()
}

/// Up over `a` (s), held, down over the last `b` (s) of `all`.
fn swell(t: f32, a: f32, b: f32, all: f32) -> f32 {
    let up = (t / a.max(1e-3)).clamp(0.0, 1.0);
    let down = ((all - t) / b.max(1e-3)).clamp(0.0, 1.0);
    up * up * (3.0 - 2.0 * up) * down.powf(1.4)
}

fn vibrato(t: f32, hz: f32, deep: f32) -> f32 {
    1.0 + deep * (TAU * hz * t).sin()
}

pub fn voice(take: Take, length: f32, sr: f32, rng: &mut Rng) -> Buf {
    let secs = length * rng.range(0.9, 1.12);
    let u = move |t: f32| (t / secs).clamp(0.0, 1.0);
    let tuned = rng.range(0.94, 1.07);
    let v = match take {
        Take::Sob => {
            // Three to five catches, each a little lower and longer, then
            // the breath in, then what's left of the last one.
            let catches = 3 + (rng.next() % 3) as usize;
            let first = rng.range(410.0, 500.0) * tuned;
            let mut beats: Vec<(f32, f32, f32, f32)> = Vec::new();
            let mut at = 0.06;
            for i in 0..catches {
                let long = rng.range(0.13, 0.19) + 0.045 * i as f32;
                beats.push((at, long, first * (1.0 - 0.07 * i as f32) * rng.range(0.96, 1.04), 1.0 - 0.1 * i as f32));
                at += long + rng.range(0.05, 0.1);
            }
            let inn = (at + 0.12, rng.range(0.5, 0.7));
            let last = (inn.0 + inn.1 + 0.08, rng.range(0.75, 1.1));
            let secs = last.0 + last.1 + 0.1;
            let shiver = rng.range(8.0, 11.0);
            sing(secs, sr, rng, |t| {
                if let Some(&(a, long, hz, loud)) = beats.iter().find(|b| (b.0..b.0 + b.1).contains(&t)) {
                    let w = (t - a) / long;
                    let e = (w / 0.18).min(1.0) * (1.0 - w).powf(0.9);
                    return Say { hz: hz * (1.12 - 0.3 * w), voice: 0.75 * e * loud, breath: 0.5 * e * loud, press: 0.22, rough: 0.14, vowel: to(UH, OO, w) };
                }
                if (inn.0..inn.0 + inn.1).contains(&t) {
                    let w = (t - inn.0) / inn.1;
                    let e = (PI * w.powf(1.4)).sin() * (0.6 + 0.4 * (TAU * shiver * t).sin());
                    return Say { hz: first * (1.0 + 0.5 * w), voice: 0.06 * e, breath: 0.85 * e, press: 0.1, rough: 0.0, vowel: to(OO, EH, w) };
                }
                if t > last.0 {
                    let w = ((t - last.0) / last.1).clamp(0.0, 1.0);
                    let e = (w / 0.14).min(1.0) * (1.0 - w).powf(1.3);
                    return Say { hz: first * (0.98 - 0.36 * w) * vibrato(t, 6.4, 0.022), voice: 0.6 * e, breath: 0.42 * e, press: 0.14, rough: 0.1, vowel: to(UH, OO, w * 1.4) };
                }
                Say { hz: first, voice: 0.0, breath: 0.0, press: 0.1, rough: 0.0, vowel: UH }
            })
        }
        Take::Inhale => sing(secs, sr, rng, move |t| {
            let w = u(t);
            let e = w.powf(1.5) * ((1.0 - w) / 0.05).min(1.0);
            // (A thin note in it, going up: the folds nearly shut.)
            Say { hz: (520.0 + 520.0 * w * w) * tuned * vibrato(t, 11.0, 0.03), voice: 0.2 * e * w, breath: 1.1 * e, press: 0.35, rough: 0.5, vowel: to(OO, AH, w) }
        }),
        Take::Shriek => sing(secs, sr, rng, move |t| {
            let w = u(t);
            let up = (t / 0.09).min(1.0);
            let hz = (640.0 + 640.0 * up.powf(0.6)) * (1.0 - 0.3 * ((w - 0.45) / 0.55).max(0.0).powf(1.3));
            let e = swell(t, 0.025, secs * 0.55, secs);
            Say { hz: hz * tuned * vibrato(t, 9.0, 0.02), voice: e, breath: 0.34 * e, press: 0.92, rough: 0.35 + 0.45 * w, vowel: to(EH, AH, w * 2.0) }
        }),
        Take::Scream => {
            let peak = rng.range(1180.0, 1360.0) * tuned;
            sing(secs, sr, rng, move |t| {
                let w = u(t);
                let up = (t / 0.12).min(1.0);
                let hz = peak * (0.62 + 0.38 * up.powf(0.5)) * (1.0 - 0.42 * ((w - 0.5) / 0.5).max(0.0).powf(1.5));
                let e = swell(t, 0.03, secs * 0.5, secs);
                Say { hz: hz * vibrato(t, 7.6, 0.028), voice: e * 1.1, breath: 0.5 * e, press: 1.0, rough: 0.55 + 0.4 * (PI * w).sin(), vowel: to(AH, UH, (w - 0.4) * 1.6) }
            })
        }
        Take::Gasp => sing(secs, sr, rng, move |t| {
            let w = u(t);
            let e = swell(t, 0.012, secs * 0.8, secs);
            Say { hz: (760.0 - 330.0 * w.powf(0.7)) * tuned, voice: 0.85 * e, breath: 0.6 * e, press: 0.62, rough: 0.4, vowel: to(EH, UH, w * 1.5) }
        }),
        Take::Moan => {
            let line = |low: f32| {
                move |t: f32| {
                    let w = u(t);
                    let e = (PI * w.powf(0.8)).sin().max(0.0).powf(0.8);
                    let hz = low * (1.0 + 0.95 * (PI * w).sin().powf(1.3) - 0.2 * w);
                    Say { hz: hz * vibrato(t, 5.6, 0.03), voice: e, breath: 0.4 * e, press: 0.35 + 0.4 * (PI * w).sin(), rough: 0.25, vowel: to(OO, AH, (PI * w).sin()) }
                }
            };
            // (Her, one a hair off her, and one a long way down.)
            let parts = [(330.0, 1.0), (338.0, 0.7), (165.0, 0.75), (247.0, 0.4)];
            let mut sum = vec![0.0f32; frames(secs, sr)];
            for (low, loud) in parts {
                for (s, x) in sum.iter_mut().zip(sing(secs, sr, rng, line(low * tuned))) {
                    *s += x * loud;
                }
            }
            sum
        }
        Take::Whisper => {
            let beats: Vec<(f32, Vowel)> = (0..4).map(|_| (rng.range(0.45, 1.0), [AH, EH, OO, UH][(rng.next() % 4) as usize])).collect();
            sing(secs, sr, rng, move |t| {
                let at = u(t) * beats.len() as f32;
                let i = (at as usize).min(beats.len() - 1);
                let (loud, vowel) = beats[i];
                let w = at - i as f32;
                let e = (PI * w).sin().max(0.0).powf(0.6) * loud * (1.0 - u(t) * 0.5);
                let next = beats[(i + 1).min(beats.len() - 1)].1;
                Say { hz: 300.0 * tuned, voice: 0.03 * e, breath: 1.3 * e, press: 0.1, rough: 0.0, vowel: to(vowel, next, w) }
            })
        }
    };
    // (A hair wider than one point, or it sits in the middle of your head.)
    let late = frames(0.0007, sr);
    let r = (0..v.len()).map(|i| 0.85 * v[i] + 0.15 * i.checked_sub(late).map_or(0.0, |j| v[j])).collect();
    Buf { l: v, r }
}
