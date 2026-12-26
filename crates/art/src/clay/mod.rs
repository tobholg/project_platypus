//! Small models in three dimensions, drawn to text frames as the art's
//! loaded: capsules and skins of triangles, nearest first, each shaded by
//! how it faces the light in a few flat tones (a `Ramp`: palette
//! characters, dark to light). A wing that beats, a leg that swings, are
//! posed and drawn as often as they need, every frame of them clean
//! pixels in the art's own palette.
//!
//! x is ahead (right), y up, z toward the viewer; in cells (pixels).

use std::ops::{Add, Mul, Neg, Sub};

pub mod bat;
pub mod bride;
pub mod centipede;
pub mod empty_crown;
pub mod household;
pub mod knight;
pub mod rat;
pub mod wild;
pub mod wraith;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V(pub f32, pub f32, pub f32);

impl Add for V {
    type Output = V;
    fn add(self, o: V) -> V {
        V(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
}
impl Sub for V {
    type Output = V;
    fn sub(self, o: V) -> V {
        V(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
}
impl Mul<f32> for V {
    type Output = V;
    fn mul(self, k: f32) -> V {
        V(self.0 * k, self.1 * k, self.2 * k)
    }
}
impl Neg for V {
    type Output = V;
    fn neg(self) -> V {
        self * -1.0
    }
}

impl V {
    pub fn dot(self, o: V) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    pub fn cross(self, o: V) -> V {
        V(self.1 * o.2 - self.2 * o.1, self.2 * o.0 - self.0 * o.2, self.0 * o.1 - self.1 * o.0)
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn unit(self) -> V {
        self * (1.0 / self.len().max(1e-6))
    }
    pub fn to(self, o: V, t: f32) -> V {
        self + (o - self) * t
    }
    /// Turned about the way ahead (its right side up: +), about the way up
    /// (its face toward you: +), about the way across (its nose up: +), in
    /// degrees.
    pub fn roll(self, d: f32) -> V {
        let (s, c) = d.to_radians().sin_cos();
        V(self.0, self.1 * c - self.2 * s, self.1 * s + self.2 * c)
    }
    pub fn yaw(self, d: f32) -> V {
        let (s, c) = d.to_radians().sin_cos();
        V(self.0 * c - self.2 * s, self.1, self.0 * s + self.2 * c)
    }
    pub fn pitch(self, d: f32) -> V {
        let (s, c) = d.to_radians().sin_cos();
        V(self.0 * c - self.1 * s, self.0 * s + self.1 * c, self.2)
    }
}

/// Palette characters, dark to light.
pub type Ramp = &'static str;

/// Where the light's from (over the shoulder, a little ahead).
const LIGHT: V = V(0.22, 0.80, 0.56);

/// A frame being modelled: `mid` is where the origin falls.
pub struct Clay {
    w: usize,
    h: usize,
    mid: (f32, f32),
    /// Modelled bigger (or smaller) than it's given, about a point.
    big: (f32, V),
    /// Only every other pixel drawn (gauze: what's behind it shows).
    sieve: bool,
    near: Vec<f32>,
    ink: Vec<char>,
}

impl Clay {
    pub fn new(size: (u32, u32), mid: (f32, f32)) -> Self {
        let n = (size.0 * size.1) as usize;
        Clay { w: size.0 as usize, h: size.1 as usize, mid, big: (1.0, V(0.0, 0.0, 0.0)), sieve: false, near: vec![f32::MIN; n], ink: vec!['.'; n] }
    }

    /// Everything `k` times the size from here on, about `at`.
    pub fn grow(&mut self, k: f32, at: V) {
        self.big = (k, at);
    }

    /// Gauze from here on, or not.
    pub fn sieve(&mut self, on: bool) {
        self.sieve = on;
    }

    fn sized(&self, p: V) -> V {
        self.big.1 + (p - self.big.1) * self.big.0
    }

    /// Where a point falls (a pixel).
    pub fn at(&self, p: V) -> (i32, i32) {
        ((self.mid.0 + p.0).floor() as i32, (self.mid.1 - p.1).floor() as i32)
    }

    fn put(&mut self, x: i32, y: i32, z: f32, c: char) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h || (self.sieve && (x + y) % 2 != 0) {
            return;
        }
        let i = y as usize * self.w + x as usize;
        if z > self.near[i] {
            self.near[i] = z;
            self.ink[i] = c;
        }
    }

    fn tone(ramp: Ramp, light: f32) -> char {
        let n = ramp.len();
        ramp.as_bytes()[((light.clamp(0.0, 0.999)) * n as f32) as usize] as char
    }

    /// One pixel, a little nearer than what's there.
    pub fn dot(&mut self, p: V, c: char) {
        let p = self.sized(p);
        let (x, y) = self.at(p);
        self.put(x, y, p.2 + 0.8, c);
    }

    /// A line of pixels (a bone under skin, a claw), `lift` nearer.
    pub fn line(&mut self, a: V, b: V, lift: f32, c: char) {
        let (a, b) = (self.sized(a), self.sized(b));
        let n = ((a.0 - b.0).abs().max((a.1 - b.1).abs())).ceil().max(1.0) as i32;
        for i in 0..=n {
            let p = a.to(b, i as f32 / n as f32);
            let (x, y) = self.at(p);
            self.put(x, y, p.2 + lift, c);
        }
    }

    /// A limb or a trunk: thick `ra` at `a`, `rb` at `b`, round ends.
    pub fn limb(&mut self, a: V, b: V, ra: f32, rb: f32, ramp: Ramp) {
        let (a, b, ra, rb) = (self.sized(a), self.sized(b), ra * self.big.0, rb * self.big.0);
        let pad = ra.max(rb) + 1.0;
        let (x0, x1) = (self.mid.0 + a.0.min(b.0) - pad, self.mid.0 + a.0.max(b.0) + pad);
        let (y0, y1) = (self.mid.1 - a.1.max(b.1) - pad, self.mid.1 - a.1.min(b.1) + pad);
        let ab = V(b.0 - a.0, b.1 - a.1, 0.0);
        let long = ab.dot(ab).max(1e-4);
        for y in y0.floor() as i32..=y1.ceil() as i32 {
            for x in x0.floor() as i32..=x1.ceil() as i32 {
                let p = V(x as f32 + 0.5 - self.mid.0, self.mid.1 - y as f32 - 0.5, 0.0);
                let t = (V(p.0 - a.0, p.1 - a.1, 0.0).dot(ab) / long).clamp(0.0, 1.0);
                let (c, r) = (a.to(b, t), ra + (rb - ra) * t);
                let d = V(p.0 - c.0, p.1 - c.1, 0.0);
                let off = d.dot(d);
                if off > r * r {
                    continue;
                }
                let up = (r * r - off).sqrt();
                let n = V(d.0, d.1, up) * (1.0 / r.max(0.1));
                self.put(x, y, c.2 + up, Self::tone(ramp, 0.42 + 0.56 * n.dot(LIGHT)));
            }
        }
    }

    /// A skin: a triangle, lit from either side.
    pub fn skin(&mut self, a: V, b: V, c: V, ramp: Ramp) {
        let (a, b, c) = (self.sized(a), self.sized(b), self.sized(c));
        let area = (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1);
        if area.abs() < 0.05 {
            return;
        }
        let mut n = (b - a).cross(c - a).unit();
        if n.2 < 0.0 {
            n = -n;
        }
        // (Seen from under, the light comes through it, dimmer.)
        let ink = Self::tone(ramp, 0.36 + 0.60 * n.dot(LIGHT));
        let (x0, x1) = (a.0.min(b.0).min(c.0) + self.mid.0, a.0.max(b.0).max(c.0) + self.mid.0);
        let (y0, y1) = (self.mid.1 - a.1.max(b.1).max(c.1), self.mid.1 - a.1.min(b.1).min(c.1));
        for y in y0.floor() as i32..=y1.ceil() as i32 {
            for x in x0.floor() as i32..=x1.ceil() as i32 {
                let p = (x as f32 + 0.5 - self.mid.0, self.mid.1 - y as f32 - 0.5);
                let u = ((p.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (p.1 - a.1)) / area;
                let v = ((b.0 - a.0) * (p.1 - a.1) - (p.0 - a.0) * (b.1 - a.1)) / area;
                if u < -0.02 || v < -0.02 || u + v > 1.02 {
                    continue;
                }
                self.put(x, y, a.2 + (b.2 - a.2) * u + (c.2 - a.2) * v, ink);
            }
        }
    }

    pub fn rows(&self) -> Vec<String> {
        self.ink.chunks(self.w).map(|r| r.iter().collect()).collect()
    }
}

/// What's modelled, not drawn in its file: its frames made and put in it.
pub fn prepare(name: &str, file: &mut crate::ArtFile) {
    bat::prepare(name, file);
    bride::prepare(name, file);
    centipede::prepare(name, file);
    empty_crown::prepare(name, file);
    household::prepare(name, file);
    knight::prepare(name, file);
    rat::prepare(name, file);
    wild::prepare(name, file);
    wraith::prepare(name, file);
}

/// 0 at `a`, 1 at `b`, easing.
pub fn ease(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where a limb's middle joint is: from `a` to `b` (drawn in to what it can
/// reach), its bones `l1` and `l2` long, bending toward `way`.
pub fn joint(a: V, b: V, l1: f32, l2: f32, way: V) -> (V, V) {
    let ab = b - a;
    let d = ab.len().clamp((l1 - l2).abs() + 0.05, l1 + l2 - 0.05);
    let u = ab.unit();
    let along = (l1 * l1 - l2 * l2 + d * d) / (2.0 * d);
    let off = (l1 * l1 - along * along).max(0.0).sqrt();
    let side = (way - u * way.dot(u)).unit();
    (a + u * along + side * off, a + u * d)
}

/// A foot's way through a stride, at `p` (0..1): on the ground for `down`
/// of it, drawn back under the body from `reach` ahead to as far behind;
/// then lifted (`high`) and thrown ahead. (How far ahead, how high.)
pub fn stride(p: f32, down: f32, reach: f32, high: f32) -> (f32, f32) {
    let p = p.rem_euclid(1.0);
    if p < down {
        return (reach * (1.0 - 2.0 * p / down), 0.0);
    }
    let q = (p - down) / (1.0 - down);
    (reach * (2.0 * ease(0.0, 0.92, q) - 1.0), high * (std::f32::consts::PI * q.powf(0.8)).sin())
}

/// `n` frames of a clip, modelled one by one (looping: the last comes
/// before the first; else it ends at 1), put in the file.
pub fn bake(file: &mut crate::ArtFile, clip: &str, n: usize, seconds: f32, looping: bool, model: impl Fn(f32, &mut Clay)) {
    let mid = (file.size.0 as f32 / 2.0, file.size.1 as f32 / 2.0);
    let mut frames = Vec::with_capacity(n);
    for i in 0..n {
        let mut clay = Clay::new(file.size, mid);
        model(i as f32 / if looping { n } else { (n - 1).max(1) } as f32, &mut clay);
        let name = format!("{clip}_{i:02}");
        file.frames.insert(name.clone(), clay.rows());
        frames.push(name);
    }
    file.clips.insert(clip.into(), crate::Clip { frames, fps: n as f32 / seconds, looping });
}

#[cfg(test)]
mod tests {
    /// Every modelled creature: each frame of it drawn whole (nothing cut
    /// off at its frame's edge), its eyes there to glow while it's awake,
    /// and its clips sampled finely enough to move, not flick.
    #[test]
    fn modelled_creatures_fit_their_frames() {
        for name in ["cave_bat", "vampire_bat", "ember_bat", "rat", "rat_lithe", "plague_rat", "centipede_head", "venom_centipede_head", "ghost_bride", "guest_lady", "guest_dowager", "guest_lord", "footman", "manor_cook", "manor_father", "poltergeist"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../assets/art/{name}.ron"));
            let mut file = crate::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
            super::prepare(name, &mut file);
            assert!(!file.frames.contains_key("none"), "{name}: not modelled");
            for (frame, rows) in &file.frames {
                let edge = rows[0].chars().chain(rows[rows.len() - 1].chars()).chain(rows.iter().flat_map(|r| [r.chars().next().unwrap(), r.chars().last().unwrap()]));
                assert!(edge.into_iter().all(|c| c == '.'), "{name}/{frame}: cut off at its frame's edge\n{}", rows.join("\n"));
                let eye = if name.ends_with("head") { 'e' } else { 'k' };
                // (The bride's: behind her veil, dimmer; spinning, bent
                // double or at someone's neck, not to be seen.)
                let bride = name == "ghost_bride" && (["whirl", "reel", "clasp", "coil", "rake"].iter().any(|c| frame.starts_with(c)) || rows.iter().any(|r| r.contains('K')));
                assert!(bride || frame.starts_with("hang") || rows.iter().any(|r| r.contains(eye)), "{name}/{frame}: no eyes");
            }
            for (clip, c) in &file.clips {
                assert!(name.ends_with("head") || c.frames.len() >= 8, "{name}/{clip}: {} frames", c.frames.len());
            }
        }
    }
}
