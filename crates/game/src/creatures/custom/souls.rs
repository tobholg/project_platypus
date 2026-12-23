//! Souls in torment, drawn a cell at a time on a canvas (`canvas.rs`): the
//! ghost bride's wedding guests, and the faces in her scream. Each is a few
//! rounded limbs, lit as if solid and seen through where they face you (a
//! ghost's bright at its edges), warped as they go: wasted, clawing,
//! screaming, what's below the ribs drawn out to nothing.

use bevy::prelude::*;

use crate::canvas::Pixels;

/// Dark to light: the grave's blue, to white.
const TONES: [[u8; 3]; 7] = [[8, 11, 26], [20, 30, 60], [38, 62, 104], [70, 110, 156], [118, 168, 204], [178, 222, 240], [240, 253, 255]];

/// A tone, by how lit (0..1): in steps, as pixels are.
pub fn tone(k: f32) -> [u8; 3] {
    TONES[(k.clamp(0.0, 0.999) * TONES.len() as f32) as usize]
}

pub fn roll(a: u64, b: u64) -> f32 {
    (platypus_sim::rng::hash(&[a, b, 0x50_01]) % 10_000) as f32 / 10_000.0
}

/// Smooth noise (0..1).
pub fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let (u, v) = (x - i, y - j);
    let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
    // (A cheap hash: it's asked for every cell of a scream.)
    let at = |a: f32, b: f32| {
        let n = (a as i32).wrapping_mul(374_761_393).wrapping_add((b as i32).wrapping_mul(668_265_263)) as u32;
        let n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
        ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
    };
    let (a, b) = (at(i, j) + (at(i + 1.0, j) - at(i, j)) * u, at(i, j + 1.0) + (at(i + 1.0, j + 1.0) - at(i, j + 1.0)) * u);
    a + (b - a) * v
}

/// What's at a point of a face (its own cells: x the way it looks, y up),
/// its mouth this far open (0..1): how lit, how solid.
fn face_at(q: Vec2, gape: f32, weep: f32) -> Option<(f32, f32)> {
    let within = |c: Vec2, r: Vec2| ((q - c) / r).length_squared();
    // The holes in it: eyes dragged down at their outer ends, a mouth
    // further open than a mouth goes.
    let sag = |x: f32| -0.32 * (x - 0.9).abs();
    let (l, r) = (Vec2::new(-1.0, 0.9 + sag(q.x)), Vec2::new(2.7, 0.9 + sag(q.x)));
    let mouth = (Vec2::new(0.95, -3.3 - 2.1 * gape), Vec2::new(1.35 + 0.35 * gape, 0.7 + 3.1 * gape));
    // The whole of it: a skull, and a jaw let go.
    let skull = within(Vec2::new(0.0, 1.5), Vec2::new(3.8, 4.7));
    let jaw = within(Vec2::new(0.75, -2.4 - 1.7 * gape), Vec2::new(3.0 - 0.25 * gape, 3.4 + 2.7 * gape));
    let whole = skull.min(jaw);
    if whole >= 1.0 {
        return None;
    }
    for (c, big) in [(l, 1.0), (r, 0.9)] {
        let d = within(c, Vec2::new(1.3, 1.75) * big);
        if d < 1.0 {
            // (Something in there, still looking.)
            return Some(if d < 0.12 { (0.99, 1.0) } else { (0.0, 1.0) });
        }
    }
    if within(mouth.0, mouth.1) < 1.0 {
        return Some((0.0, 1.0));
    }
    if within(Vec2::new(1.3, -1.1), Vec2::new(0.55, 0.8)) < 1.0 {
        return Some((0.12, 0.95));
    }
    let n = if skull < jaw { (q - Vec2::new(0.0, 1.5)) / Vec2::new(3.8, 4.7) } else { (q - Vec2::new(0.75, -2.4 - 1.7 * gape)) / Vec2::new(3.0, 3.4 + 2.7 * gape) };
    let up = (1.0 - whole).sqrt();
    let mut k = 0.34 + 0.32 * (n.y * 0.7 + n.x * 0.35 + up * 0.5) + 0.42 * whole * whole;
    // (Hollow at the cheeks; what it's wept, down them.)
    k -= 0.26 * (1.0 - within(Vec2::new(-1.7, -1.9 - gape), Vec2::new(1.5, 2.4))).max(0.0);
    if q.y < 0.0 && ((q.x + 1.0).abs() < 0.5 || (q.x - 2.7).abs() < 0.5) && q.y > -weep {
        k -= 0.3;
    }
    Some((k.max(0.1), 0.72 + 0.26 * whole))
}

/// A face by itself, looking `way`, turned by `tilt`, this many times its
/// size (about 9 by 12 cells).
#[allow(clippy::too_many_arguments)]
pub fn face(px: &mut Pixels, at: Vec2, way: f32, tilt: f32, size: f32, gape: f32, seed: u64, alpha: f32) {
    let r = (11.0 * size).ceil() as i32;
    let mid = at.floor();
    let turn = Vec2::from_angle(-tilt);
    for y in -r..=r {
        for x in -r..=r {
            let p = Vec2::new(x as f32 * way, y as f32) / size;
            let q = turn.rotate(p);
            // (Drawn out behind it, as it's carried along.)
            let drag = noise(q.y * 0.6 + seed as f32, q.x * 0.2);
            if let Some((k, a)) = face_at(q, gape, 5.0) {
                px.over(mid.x as i32 + x, mid.y as i32 + y, tone(k), a * alpha);
            } else if q.x < 0.0 && q.x > -3.0 - 11.0 * drag && q.y.abs() < 4.6 {
                px.over(mid.x as i32 + x, mid.y as i32 + y, tone(0.62 - 0.045 * -q.x), alpha * 0.5 * (1.0 + q.x / (3.0 + 11.0 * drag)));
            }
        }
    }
}

/// How it suffers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Torment {
    /// Both arms out for you.
    Reaches,
    /// Its hands dragging at its own face.
    Claws,
    /// Bent over backwards, screaming at the roof.
    Racked,
    /// Along the floor, by its arms.
    Crawls,
}

pub struct Soul {
    /// Its middle; the way it goes.
    pub at: Vec2,
    pub way: f32,
    pub how: Torment,
    pub seed: u64,
    /// Its own clock (s); how much of it shows; how far come apart (0..1).
    pub t: f32,
    pub alpha: f32,
    pub apart: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Skin,
    Ribs,
    /// Drawn out to nothing: this much of it left.
    Shred(f32),
    Hair,
}

/// A rounded length of it: from, to, how thick at each end, how near you.
#[derive(Clone, Copy)]
struct Limb(Vec2, Vec2, f32, f32, f32, Part);

/// An arm to a hand, and what the hand has for fingers, spread about `to`.
fn arm(limbs: &mut Vec<Limb>, from: Vec2, elbow: Vec2, hand: Vec2, near: f32, clutch: f32, t: f32) {
    limbs.push(Limb(from, elbow, 1.5, 1.05, near, Part::Skin));
    limbs.push(Limb(elbow, hand, 1.15, 0.8, near + 0.4, Part::Skin));
    let out = (hand - elbow).normalize_or(Vec2::X);
    for i in 0..4 {
        let bend = (i as f32 - 1.5) * 0.42 + 0.16 * (t * 9.0 + i as f32 * 1.9).sin();
        let way = Vec2::from_angle(bend).rotate(out);
        let mid = hand + way * 2.4;
        let tip = mid + Vec2::from_angle(-clutch).rotate(way) * 2.6;
        limbs.push(Limb(hand, mid, 0.6, 0.55, near + 0.6, Part::Skin));
        limbs.push(Limb(mid, tip, 0.55, 0.35, near + 0.7, Part::Skin));
    }
}

/// Its limbs, and its head (where, how turned, how far its mouth's open).
fn posed(how: Torment, seed: u64, t: f32) -> (Vec<Limb>, Vec2, f32, f32) {
    let v = |x: f32, y: f32| Vec2::new(x, y);
    let s = roll(seed, 1) * 6.3;
    let sway = |f: f32, p: f32| (t * f + s + p).sin();
    // (It jerks: never still, never smooth.)
    let beat = (t * 11.0) as u64;
    let jerk = |n: u64| if roll(seed ^ beat, n) < 0.45 { roll(seed ^ beat, n + 9) * 2.0 - 1.0 } else { 0.0 };
    let gape = (0.62 + 0.38 * sway(3.1, 0.0) + 0.2 * jerk(3)).clamp(0.3, 1.0);
    let mut l: Vec<Limb> = Vec::with_capacity(32);
    let tail = |l: &mut Vec<Limb>, from: Vec2, long: f32, drop: f32| {
        for (n, (off, thick)) in [(0.0, 3.4), (2.8, 1.9), (-2.6, 2.1)].into_iter().enumerate() {
            let mut p = from + v(0.0, off * 0.6);
            for i in 0..5 {
                let u = (i + 1) as f32 / 5.0;
                let q = from + v(-long * u * (1.0 - 0.12 * n as f32), off * (0.6 + u) - drop * u + 2.6 * u * sway(5.0, n as f32 * 2.0 - u * 4.5));
                l.push(Limb(p, q, thick * (1.1 - 0.75 * (u - 0.2)), thick * (1.1 - 0.75 * u), -2.0 - n as f32, Part::Shred(1.0 - u * 0.85)));
                p = q;
            }
        }
    };
    if how == Torment::Crawls {
        let c = t * 7.0 + s;
        let heave = c.sin().abs();
        let chest = v(2.5, 0.5 + heave);
        tail(&mut l, v(-7.0, -2.6), 23.0, 3.0);
        l.push(Limb(chest, v(-5.0, -0.8 + heave * 0.5), 4.3, 2.7, 0.0, Part::Ribs));
        l.push(Limb(v(-5.0, -0.8), v(-9.0, -3.2), 2.7, 2.9, -0.5, Part::Skin));
        for i in 0..5 {
            l.push(Limb(v(2.0 - i as f32 * 2.4, 4.3 + heave - i as f32 * 0.75), v(1.6 - i as f32 * 2.4, 5.4 + heave - i as f32 * 0.8), 0.9, 0.5, 1.0, Part::Skin));
        }
        for (n, near) in [(0.0, 5.0), (std::f32::consts::PI, -3.0)] {
            let (reach, up) = ((c + n).cos(), (c + n).sin().max(0.0));
            let hand = v(12.0 + 5.0 * reach, -8.2 + 4.5 * up);
            arm(&mut l, v(4.0, 2.0 + heave), v(8.0 + 2.0 * reach, 2.5 + 2.5 * up), hand, near, 0.5, t);
        }
        let head = v(9.5 + jerk(1), 3.6 + heave * 1.2 + jerk(2) * 0.8);
        l.push(Limb(v(5.0, 2.0 + heave), head - v(1.5, 1.0), 1.6, 1.4, 0.0, Part::Skin));
        return (l, head, 0.16 + 0.3 * jerk(5), gape.max(0.6));
    }
    let bob = sway(2.6, 0.0) * 1.2;
    let (chest, waist, hip) = match how {
        Torment::Racked => (v(3.6, 1.5 + bob), v(-0.5, -5.0), v(-5.0, -8.0)),
        _ => (v(1.5, 1.0 + bob), v(-3.6, -4.6), v(-7.5, -7.0)),
    };
    tail(&mut l, hip, 25.0, 3.5);
    l.push(Limb(chest, waist, 4.9, 2.4, 0.0, Part::Ribs));
    l.push(Limb(waist, hip, 2.4, 3.3, -0.5, Part::Skin));
    let (head, tilt);
    match how {
        Torment::Reaches => {
            head = v(6.0 + jerk(1), 9.6 + bob + jerk(2) * 0.8);
            tilt = 0.06 + 0.28 * jerk(5);
            arm(&mut l, chest + v(-1.5, 3.4), v(6.0, 8.0 + sway(4.0, 1.0)), v(12.0, 9.5 + 1.6 * sway(5.3, 2.0)), -3.0, 0.7, t);
            arm(&mut l, chest + v(0.5, 2.6), v(6.8, -1.2 + sway(4.4, 0.0)), v(12.8, 2.4 + 1.8 * sway(6.1, 0.0)), 6.0, 0.7, t);
        }
        Torment::Claws => {
            // (Shaking its head, faster than a head shakes.)
            head = v(5.0 + 1.3 * (t * 31.0 + s).sin(), 9.0 + bob);
            tilt = 0.24 * (t * 31.0 + s + 0.9).sin();
            let drag = sway(4.7, 0.0) * 1.6;
            arm(&mut l, chest + v(-2.0, 3.0), v(-2.8, 1.5 + bob), v(1.0, 6.2 + bob + drag), 8.0, -0.5, t);
            arm(&mut l, chest + v(2.5, 2.4), v(12.0, 0.8 + bob), v(9.6, 5.6 + bob - drag), 8.0, 0.6, t);
        }
        _ => {
            head = v(0.8 + jerk(1), 10.6 + bob);
            tilt = 0.95 + 0.25 * jerk(5);
            arm(&mut l, chest + v(-2.0, 3.0), v(-6.0, 5.0 + sway(6.0, 0.0)), v(-9.5, 11.0 + 2.0 * sway(6.6, 1.0)), 5.0, 0.9, t);
            arm(&mut l, chest + v(1.5, 2.8), v(9.0, 4.5 + sway(5.6, 2.0)), v(11.5, 11.0 + 2.0 * sway(6.2, 0.0)), -3.0, -0.9, t);
        }
    }
    l.push(Limb(chest + v(1.0, 3.4), head - v(0.8, 1.5), 1.7, 1.4, 0.0, Part::Skin));
    let gape = if how == Torment::Racked { gape.max(0.85) } else { gape };
    (l, head, tilt, gape)
}

/// What's left of its hair, off the back of its head, streaming.
fn hair(limbs: &mut Vec<Limb>, head: Vec2, tilt: f32, t: f32, seed: u64) {
    let turn = Vec2::from_angle(tilt);
    for i in 0..6 {
        let f = i as f32;
        let root = head + turn.rotate(Vec2::new(1.6 - f * 0.95, 6.6 - f * f * 0.22));
        let long = 6.0 + 7.0 * roll(seed, i + 20);
        let wave = (t * 6.0 + f * 1.3).sin();
        let mid = root + Vec2::new(-long * 0.45, -0.6 - f * 0.35 + wave * 0.8);
        let end = mid + Vec2::new(-long * 0.55, -1.6 - f * 0.3 - wave * 1.6);
        limbs.push(Limb(root, mid, 1.25, 0.9, 7.0, Part::Hair));
        limbs.push(Limb(mid, end, 0.9, 0.3, 7.0, Part::Hair));
    }
    // (One across its face.)
    let root = head + turn.rotate(Vec2::new(0.6, 6.0));
    limbs.push(Limb(root, head + turn.rotate(Vec2::new(-1.6 + 0.8 * (t * 5.0).sin(), -5.5)), 0.7, 0.35, 12.0, Part::Hair));
}

/// How big a head is, on a body; how big it's all drawn.
const HEAD: f32 = 1.2;
const BIG: f32 = 1.3;

pub fn soul(px: &mut Pixels, s: &Soul) {
    let (mut limbs, head, tilt, gape) = posed(s.how, s.seed, s.t);
    hair(&mut limbs, head, tilt, s.t, s.seed);
    // (On the floor, not in it.)
    let lift = if s.how == Torment::Crawls { 3.0 } else { 0.0 };
    let mid = (s.at + Vec2::Y * lift).floor();
    let turn = Vec2::from_angle(-tilt);
    // (Coming apart, it's flung out along itself.)
    let fling = s.apart * 9.0;
    let (lo, hi) = limbs.iter().fold((head - 13.0, head + 9.0), |(lo, hi), l| (lo.min(l.0.min(l.1) - 5.0), hi.max(l.0.max(l.1) + 5.0)));
    let (lo, hi) = (lo * BIG, hi * BIG);
    for y in lo.y as i32..=hi.y as i32 {
        for x in lo.x as i32..=hi.x as i32 {
            let raw = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / BIG;
            // (Warped: a little at its face, more the further back.)
            let loose = 0.35 + (-(raw.x - 2.0)).max(0.0) * 0.09 + fling;
            let p = raw + Vec2::new(noise(raw.y * 0.3, s.t * 5.0 + s.seed as f32 % 97.0) - 0.5, noise(raw.x * 0.22 + 40.0, s.t * 4.0) - 0.5) * loose * 2.0;
            let mut best: Option<(f32, f32, f32)> = None;
            for l in &limbs {
                let wide = l.2.max(l.3);
                if p.x < l.0.x.min(l.1.x) - wide || p.x > l.0.x.max(l.1.x) + wide || p.y < l.0.y.min(l.1.y) - wide || p.y > l.0.y.max(l.1.y) + wide {
                    continue;
                }
                let along = l.1 - l.0;
                let u = ((p - l.0).dot(along) / along.length_squared().max(1e-4)).clamp(0.0, 1.0);
                let (c, r) = (l.0 + along * u, l.2 + (l.3 - l.2) * u);
                let off = (p - c) / r;
                let d = off.length_squared();
                if d >= 1.0 {
                    continue;
                }
                let up = (1.0 - d).sqrt();
                let z = l.4 + up * r;
                if best.is_some_and(|b| b.0 >= z) {
                    continue;
                }
                let mut k = 0.26 + 0.34 * (off.y * 0.75 + off.x * 0.3 + up * 0.45) + 0.4 * d * d;
                let mut a = 0.6 + 0.35 * d;
                match l.5 {
                    // (Ribs, the dark between them, an empty belly.)
                    Part::Ribs => {
                        let rung = (p - l.0).dot(along.normalize_or_zero()) + off.x.abs() * 1.4;
                        if u < 0.72 {
                            k += if rung.rem_euclid(2.6) < 1.15 { -0.24 } else { 0.1 };
                        } else {
                            k -= 0.16;
                        }
                    }
                    Part::Shred(left) => {
                        let worn = noise(p.x * 0.3 + s.t * 7.0, p.y * 0.75 + s.seed as f32 % 31.0);
                        if worn > left + 0.12 {
                            continue;
                        }
                        k = k * 0.85 - 0.12 * (1.0 - left);
                        a *= left.powf(0.8) * 0.85;
                    }
                    // (Lank, dark, a strand here and there catching light.)
                    Part::Hair => {
                        k = 0.1 + 0.42 * noise(p.x * 0.35, p.y * 1.9 + s.seed as f32 % 13.0).powi(2);
                        a = 0.92 - 0.45 * u;
                    }
                    Part::Skin => {}
                }
                best = Some((z, k, a));
            }
            if best.is_none_or(|b| b.0 < 6.0)
                && let Some((k, a)) = face_at(turn.rotate(p - head) / HEAD, gape, 5.5)
            {
                best = Some((6.0, k, a));
            }
            let Some((_, k, a)) = best else { continue };
            if s.apart > 0.0 && noise(raw.x * 0.5, raw.y * 0.5) < s.apart {
                continue;
            }
            let sx = if s.way < 0.0 { -x - 1 } else { x };
            px.over(mid.x as i32 + sx, mid.y as i32 + y, tone(k), a * s.alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_soul_keeps_its_head_where_it_can_be_struck() {
        // What's seen of one (its head, its chest) is where it hurts: its
        // box, 14 by 36, or a crawler's 19 high.
        for how in [Torment::Reaches, Torment::Claws, Torment::Racked, Torment::Crawls] {
            for i in 0..200 {
                let (limbs, head, _, gape) = posed(how, i % 7, i as f32 * 0.05);
                let tall = if how == Torment::Crawls { 9.5 } else { 18.0 };
                assert!(head.y.abs() < tall && head.x.abs() < 13.0, "{how:?}: its head at {head}");
                assert!((0.3..=1.0).contains(&gape));
                assert!(limbs.iter().all(|l| l.0.is_finite() && l.1.is_finite()));
            }
        }
    }

    #[test]
    fn a_face_has_eyes_and_a_mouth_to_scream_with() {
        let dark = |g: f32| (-120..60).flat_map(|y| (-60..60).map(move |x| Vec2::new(x as f32, y as f32) * 0.1)).filter(|q| face_at(*q, g, 5.0).is_some_and(|(k, _)| k == 0.0)).count();
        assert!(dark(1.0) > dark(0.0) * 3 / 2, "its mouth opens");
        assert!(face_at(Vec2::new(0.0, 20.0), 1.0, 5.0).is_none());
    }
}
