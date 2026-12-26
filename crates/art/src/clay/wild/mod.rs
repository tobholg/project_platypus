//! Wild things, modelled: hares, songbirds, frogs, deer, foxes, herons.
//! Each is a body posed by one `Pose` (every joint a number), so the game
//! draws them live (`creatures::body::alive`): from any pose to any other
//! by way of all those between, its feet where the ground is, turning round
//! by turning. A few frames of each are baked too, for what wants a still.
//!
//! x is ahead, y up from the ground it stands on, z toward the viewer.

use std::f32::consts::TAU;

use super::{Clay, Ramp, V, bake, ease};

mod beasts;
mod birds;

/// How something holds itself. Every field's a measure or an angle: poses
/// mix, and what's left of one dies away into the next.
macro_rules! pose {
    ($($(#[$doc:meta])* $f:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        pub struct Pose {
            /// Its feet, from where they stand: ahead, up (near hand, far
            /// hand, near foot, far foot; a bird's two are the last).
            pub feet: [[f32; 2]; 4],
            /// The ground under each, over the ground under its middle.
            pub ground: [f32; 4],
            $($(#[$doc])* pub $f: f32,)*
        }
        impl Pose {
            fn zip(self, o: Pose, f: impl Fn(f32, f32) -> f32) -> Pose {
                Pose {
                    feet: std::array::from_fn(|i| std::array::from_fn(|j| f(self.feet[i][j], o.feet[i][j]))),
                    ground: std::array::from_fn(|i| f(self.ground[i], o.ground[i])),
                    $($f: f(self.$f, o.$f),)*
                }
            }
        }
    };
}

pose! {
    /// Its body: up, its nose up (degrees), its back bowed (+) or stretched.
    lift, pitch, bow,
    /// Sat up on its haunches (0..1), its hands off the ground.
    rear,
    /// Its neck and its head over level (degrees), its neck drawn in
    /// (0..1: a heron's), its head turned to you (degrees).
    neck, head, tuck, look,
    /// Its ears: pricked (+1), laid back (-1). Its mouth open (0..1).
    ears, gape,
    /// Its tail up (degrees over how it hangs), swung aside; spread (0..1).
    tail, swish, fan,
    /// A breath, or a throat swelled (-1..1).
    breath,
    /// Its wings: folded (1) or spread (0), lifted at the arm and at the
    /// hand (degrees), swept back (0..1).
    fold, arm, hand, sweep,
    /// Its body turned round (degrees; 90: its face to you).
    yaw,
    /// Its eyes shut (0..1).
    shut,
}

impl Pose {
    pub fn mix(self, to: Pose, t: f32) -> Pose {
        self.zip(to, |a, b| a + (b - a) * t)
    }
    pub fn plus(self, o: Pose, k: f32) -> Pose {
        self.zip(o, |a, b| a + b * k)
    }
    /// The same picture, near enough (a cell's twelfth, a degree's half).
    pub fn near(self, o: Pose) -> bool {
        let mut most = 0.0f32;
        let feet = self.feet.iter().flatten().chain(&self.ground).zip(o.feet.iter().flatten().chain(&o.ground));
        for (a, b) in feet {
            most = most.max((a - b).abs() * 6.0);
        }
        let rest = Pose { feet: default4(), ground: [0.0; 4], ..self }.zip(Pose { feet: default4(), ground: [0.0; 4], ..o }, |a, b| (a - b).abs());
        most = most.max(rest.lift * 6.0).max(rest.bow * 6.0).max((rest.rear + rest.tuck + rest.fold + rest.sweep + rest.fan) * 20.0);
        most = most.max((rest.ears + rest.gape + rest.breath + rest.shut) * 5.0).max(rest.pitch).max(rest.neck).max(rest.head).max(rest.look * 0.5);
        most.max(rest.tail * 0.5).max(rest.swish * 0.5).max(rest.arm * 0.5).max(rest.hand * 0.5).max(rest.yaw * 0.5) < 0.5
    }
}

fn default4() -> [[f32; 2]; 4] {
    [[0.0; 2]; 4]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wild {
    Hare,
    Bird,
    Frog,
    Stag,
    Doe,
    Fawn,
    Fox,
    Heron,
}

/// What drives a clip through its cycle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    /// So many seconds, round and round.
    Loop(f32),
    /// So many seconds, once.
    Once(f32),
    /// The ground it covers: so many cells a cycle (its feet stay put).
    Ground(f32),
    /// Its flight through the air: from its feet leaving to landing.
    Arc,
}

impl Wild {
    /// By its art's name.
    pub fn of(art: &str) -> Option<Wild> {
        Some(match art {
            "rabbit" => Wild::Hare,
            "bird" | "bird_blue" => Wild::Bird,
            "frog" => Wild::Frog,
            "stag" => Wild::Stag,
            "doe" => Wild::Doe,
            "fawn" => Wild::Fawn,
            "fox" => Wild::Fox,
            "heron" => Wild::Heron,
            _ => return None,
        })
    }

    pub fn winged(self) -> bool {
        matches!(self, Wild::Bird | Wild::Heron)
    }

    /// It goes by hops through the air, not step by step.
    pub fn hops(self) -> bool {
        matches!(self, Wild::Hare | Wild::Frog | Wild::Bird)
    }

    /// Where its feet stand, ahead of its middle (as `Pose::feet`).
    pub fn stands(self) -> [f32; 4] {
        match self {
            Wild::Bird => birds::SONG_FEET,
            Wild::Heron => birds::HERON_FEET,
            Wild::Hare => beasts::HARE_FEET,
            Wild::Frog => beasts::FROG_FEET,
            Wild::Fox => beasts::FOX_FEET,
            _ => {
                let k = beasts::deer(self).size;
                beasts::DEER_FEET.map(|x| x * k)
            }
        }
    }

    /// The gait it goes by at this speed (cells/s), on the ground.
    pub fn gait(self, speed: f32) -> &'static str {
        let (walk, trot) = match self {
            Wild::Fawn => (42.0, 105.0),
            Wild::Fox => (34.0, 120.0),
            Wild::Stag | Wild::Doe => (62.0, 140.0),
            _ => (f32::MAX, f32::MAX),
        };
        if speed < walk { "walk" } else if speed < trot { "trot" } else { "run" }
    }

    /// Every way it moves.
    pub fn clips(self) -> &'static [&'static str] {
        if self.winged() { birds::clips(self) } else { beasts::clips(self) }
    }

    /// What drives a clip through its cycle.
    pub fn pace(self, clip: &str) -> Pace {
        if self.winged() { birds::pace(self, clip) } else { beasts::pace(self, clip) }
    }

    /// Its pose, `p` (0..1) through a clip.
    pub fn pose(self, clip: &str, p: f32) -> Pose {
        if self.winged() { birds::pose(self, clip, p) } else { beasts::pose(self, clip, p) }
    }

    /// How it lies, dead.
    pub fn lying(self) -> Pose {
        if self.winged() { birds::lying(self) } else { beasts::lying(self) }
    }

    /// Draws it, its feet at the clay's origin.
    pub fn draw(self, clay: &mut Clay, p: &Pose) {
        let mut b = Body { clay, yaw: p.yaw };
        match self {
            Wild::Hare => beasts::hare(&mut b, p),
            Wild::Frog => beasts::frog(&mut b, p),
            Wild::Fox => beasts::fox(&mut b, p),
            Wild::Bird => birds::song(&mut b, p),
            Wild::Heron => birds::heron(&mut b, p),
            _ => beasts::draw_deer(&mut b, beasts::deer(self), p),
        }
    }

    /// Its picture in its art's colours, outlined, `pad` rows more above
    /// and below its frame.
    pub fn picture(self, file: &crate::ArtFile, p: &Pose, pad: u32) -> crate::Pixels {
        let mut clay = Clay::new((file.size.0, file.size.1 + 2 * pad), (file.feet.0, file.feet.1 + pad as f32));
        self.draw(&mut clay, p);
        let mut out = crate::Pixels::new(file.size.0, file.size.1 + 2 * pad);
        for (i, c) in clay.ink.iter().enumerate() {
            if let Some(c) = file.palette.get(c) {
                out.set((i % clay.w) as i32, (i / clay.w) as i32, c.rgba());
            }
        }
        crate::edged(file, &out)
    }
}

/// A body being drawn: everything turned about its middle as it turns.
pub(super) struct Body<'a> {
    clay: &'a mut Clay,
    yaw: f32,
}

impl Body<'_> {
    fn see(&self, v: V) -> V {
        v.yaw(self.yaw)
    }
    fn limb(&mut self, a: V, b: V, ra: f32, rb: f32, ramp: Ramp) {
        let (a, b) = (self.see(a), self.see(b));
        self.clay.limb(a, b, ra, rb, ramp);
    }
    fn skin(&mut self, a: V, b: V, c: V, ramp: Ramp) {
        let (a, b, c) = (self.see(a), self.see(b), self.see(c));
        self.clay.skin(a, b, c, ramp);
    }
    fn line(&mut self, a: V, b: V, lift: f32, c: char) {
        let (a, b) = (self.see(a), self.see(b));
        self.clay.line(a, b, lift, c);
    }
    fn dot(&mut self, a: V, c: char) {
        let a = self.see(a);
        self.clay.dot(a, c);
    }
    /// An eye: seen only from its own side; its glint; shut, a line.
    fn eye(&mut self, at: V, out: V, shut: f32, glint: bool) {
        if self.see(out).2 < 0.15 {
            return;
        }
        self.dot(at, if shut > 0.5 { 'a' } else { 'k' });
        if glint && shut < 0.5 {
            self.dot(at + V(0.0, 1.0, 0.2), 'i');
        }
    }
}

/// A wave: a full turn each time `p` goes up by one.
fn wave(p: f32) -> f32 {
    (TAU * p).sin()
}

/// Up from 0 over `a`..`b`, held, down again over `c`..`d`.
fn held(p: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
    ease(a, b, p) * (1.0 - ease(c, d, p))
}

/// A few frames of each, for its stills (a body, the bestiary).
pub fn prepare(name: &str, file: &mut crate::ArtFile) {
    let Some(w) = Wild::of(name) else { return };
    file.frames.clear();
    file.clips.clear();
    file.derived.clear();
    let feet = file.feet;
    // (`bake` counts from the frame's middle: its origin put at the feet.)
    let still = |clip: &str, p: f32, c: &mut Clay| {
        c.mid = feet;
        w.draw(c, &w.pose(clip, p));
    };
    let shown: &[(&str, &str, usize, bool)] = match w {
        Wild::Bird => &[("idle", "peck", 24, true), ("run", "hop", 12, true), ("jump", "flap", 12, true), ("fall", "glide", 8, true), ("hurt", "hurt", 8, false)],
        Wild::Heron => &[("idle", "strike", 32, true), ("run", "walk", 24, true), ("jump", "flap", 16, true), ("fall", "glide", 8, true), ("hurt", "hurt", 8, false)],
        Wild::Hare => &[("idle", "groom", 32, true), ("run", "hop", 16, true), ("jump", "hop", 8, false), ("fall", "fall", 8, true), ("hurt", "hurt", 8, false)],
        Wild::Frog => &[("idle", "croak", 24, true), ("run", "hop", 16, true), ("jump", "hop", 8, false), ("fall", "fall", 8, true), ("hurt", "hurt", 8, false)],
        Wild::Fox => &[("idle", "look", 32, true), ("stalk", "walk", 20, true), ("run", "run", 16, true), ("jump", "leap", 8, false), ("fall", "fall", 8, true), ("hurt", "hurt", 8, false)],
        _ => &[("idle", "graze", 40, true), ("stalk", "walk", 24, true), ("run", "run", 16, true), ("jump", "leap", 8, false), ("fall", "fall", 8, true), ("hurt", "hurt", 8, false)],
    };
    for &(as_, clip, n, looping) in shown {
        let secs = match w.pace(clip) {
            Pace::Loop(s) | Pace::Once(s) => s.max(n as f32 / 30.0),
            _ => 0.5,
        };
        bake(file, as_, n, secs, looping, |p, c| still(clip, p, c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [(&str, Wild); 9] = [
        ("rabbit", Wild::Hare),
        ("bird", Wild::Bird),
        ("bird_blue", Wild::Bird),
        ("frog", Wild::Frog),
        ("stag", Wild::Stag),
        ("doe", Wild::Doe),
        ("fawn", Wild::Fawn),
        ("fox", Wild::Fox),
        ("heron", Wild::Heron),
    ];

    fn file(name: &str) -> crate::ArtFile {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/art");
        let read = |n: &str| std::fs::read_to_string(dir.join(format!("{n}.ron"))).map_err(|e| e.to_string());
        crate::parse_based(&read(name).unwrap(), &read).unwrap()
    }

    /// Every pose of every clip whole in its frame, at any turn, on any
    /// ground it may stand on.
    #[test]
    fn wild_things_fit_their_frames() {
        for (name, w) in ALL {
            let f = file(name);
            for clip in w.clips() {
                for i in 0..24 {
                    let mut p = w.pose(clip, i as f32 / 24.0);
                    for (yaw, tilt) in [(0.0, 0.0), (60.0, 0.0), (120.0, 0.0), (180.0, 0.0), (0.0, 5.0), (0.0, -5.0)] {
                        p.yaw = yaw;
                        p.ground = [tilt, tilt, -tilt, -tilt];
                        let px = w.picture(&f, &p, 12);
                        let (ww, h) = (px.w as i32, px.h as i32);
                        let cut = (0..ww).any(|x| px.opaque(x, 0) || px.opaque(x, h - 1)) || (0..h).any(|y| px.opaque(0, y) || px.opaque(ww - 1, y));
                        assert!(!cut, "{name}/{clip} at {i}/24, turned {yaw}, ground {tilt}: cut off at its frame's edge");
                    }
                }
            }
        }
    }

    /// A clip that goes round comes round: its end is its beginning.
    #[test]
    fn what_goes_round_comes_round() {
        for (name, w) in ALL {
            for clip in w.clips() {
                if matches!(w.pace(clip), Pace::Loop(_) | Pace::Ground(_)) {
                    let (a, b) = (w.pose(clip, 0.0), w.pose(clip, 0.99999));
                    assert!(a.near(b), "{name}/{clip}: {a:?}\n{b:?}");
                }
            }
        }
    }

    /// A foot that's down goes back just as fast as the body goes on: it
    /// stays where it is on the ground.
    #[test]
    fn feet_that_are_down_stay_put() {
        for (name, w) in ALL {
            for clip in ["walk", "trot", "run", "stalk"].into_iter().filter(|c| w.clips().contains(c)) {
                let Pace::Ground(long) = w.pace(clip) else { continue };
                let (dp, mut down) = (0.004, 0);
                for i in 0..250 {
                    let (a, b) = (w.pose(clip, i as f32 * dp), w.pose(clip, (i + 1) as f32 * dp));
                    for k in 0..4 {
                        if a.feet[k][1] == 0.0 && b.feet[k][1] == 0.0 && (!w.winged() || k > 1) {
                            let slid = b.feet[k][0] - a.feet[k][0] + dp * long;
                            assert!(slid.abs() < 0.05, "{name}/{clip} foot {k} at {i}: slid {slid}");
                            down += 1;
                        }
                    }
                }
                assert!(down > 100, "{name}/{clip}: hardly ever down");
            }
        }
    }
}
