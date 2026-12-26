//! Feet on the ground. The player's poses are drawn for a flat floor; where
//! the ground isn't, his legs are bent again as he's drawn: each foot finds
//! the ground under it (tilted with it), one that's come down stays on its
//! spot till it's lifted, the hips sink to the lower foot, and he leans into
//! a climb and back from a drop. The rest of the pose is the same drawing,
//! in what he wears, put together again (`platypus_art::Puppet`): the
//! picture shown is the one blades and arrows hit.
//!
//! Only how he looks: his box moves as it always has.

use std::sync::Arc;

use bevy::prelude::*;
use platypus_art::{Layer, Pixels, Puppet};
use platypus_physics::{Grid, Occupancy};

use super::motion::player::{Gait, leg_of};

/// Rows more than the frame, above and below (its middle's where it was): a
/// foot can hang lower than flat ground.
pub const PAD: i32 = 12;
/// A foot finds ground this far over and under where he stands (cells).
const UP: i32 = 10;
const DOWN: i32 = 11;
/// With none under it, it's put down where there is some, up to this far
/// off: in under him, going; either way, standing. His weight goes over his
/// feet, at most so far.
const PULL: (i32, i32) = (6, 10);
const SHIFT: f32 = 6.0;
/// Standing, his feet are never nearer than this.
const APART: f32 = 5.0;
/// A foot that's down has slid this far off its place in the stride (pushed,
/// stopped by a wall): it's put down again.
const SLIP: f32 = 5.0;
const SHOVED: f32 = 1.5;
/// From the sole's ground up to the ankle.
const ANKLE: f32 = 4.0;
/// How long a leg gets: standing (a little bent still), and at full stretch.
const EASY: f32 = 14.2;
const STRETCH: f32 = 14.7;
/// Standing at ease he's as he's drawn, his legs straight, the hips this
/// far over the ankles: a leg's drawn that long, or as long as it must be.
const UPRIGHT: f32 = 12.3;
const LEG: f32 = 14.8;
/// The hips never come nearer an ankle than this, standing.
const FOLD: f32 = 4.5;
/// The hips sink at most this far: standing, and going.
const SINK: (f32, f32) = (9.0, 6.0);
/// A sole tilts at most this far with the ground (degrees).
const TILT: f32 = 32.0;
/// He leans this share of a slope, at most this far (degrees); down on all
/// fours, his whole back lies along it.
const LEAN: (f32, f32) = (0.22, 7.0);
const LOW_LEAN: (f32, f32) = (0.6, 16.0);

/// The pose as it's drawn now, its legs on the ground.
pub struct Live {
    /// `PAD` rows more above and below than the frame.
    pub pixels: Pixels,
    pub points: platypus_art::Points,
    pub layers: Vec<Layer>,
    skip: Option<&'static str>,
    /// Its layers cut apart, once something asks (a blow on it, an arrow in
    /// it).
    pub cuts: std::sync::OnceLock<Arc<Vec<super::ragdoll::Cut>>>,
}

impl Live {
    /// A picture all of a piece (`PAD` rows more than its frame above and
    /// below).
    pub fn plain(pixels: Pixels) -> Self {
        Live { pixels, points: default(), layers: Vec::new(), skip: None, cuts: default() }
    }
}

/// What its drawing needs, and where its feet are.
#[derive(Component, Default)]
pub struct Planted {
    puppet: Option<Puppet>,
    image: Option<Handle<Image>>,
    layout: Option<(usize, Handle<TextureAtlasLayout>)>,
    pub stance: Stance,
}

impl Planted {
    /// These layers drawn (as they were, if they're the same), without the
    /// one tagged `skip`.
    pub fn draw(&mut self, images: &mut Assets<Image>, file: &Arc<platypus_art::ArtFile>, live: Option<Live>, layers: Vec<Layer>, skip: Option<&'static str>) -> Option<Live> {
        let same = self.puppet.as_ref().is_some_and(|p| Arc::ptr_eq(p.file(), file));
        if !same {
            self.puppet = Puppet::new(file.clone()).inspect_err(|e| warn!("planted: {e}")).ok();
        }
        if let Some(l) = live
            && same
            && l.skip == skip
            && l.layers == layers
        {
            return Some(l);
        }
        let (pixels, points) = self.puppet.as_mut()?.pose(&layers, skip, PAD).inspect_err(|e| warn!("planted: {e}")).ok()?;
        match self.image.as_ref().filter(|h| images.contains(*h)) {
            Some(h) => {
                if let Some(mut im) = images.get_mut(h) {
                    im.data = Some(pixels.rgba.clone());
                }
            }
            None => {
                use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
                let size = Extent3d { width: pixels.w, height: pixels.h, depth_or_array_layers: 1 };
                self.image = Some(images.add(Image::new(size, TextureDimension::D2, pixels.rgba.clone(), TextureFormat::Rgba8UnormSrgb, bevy::asset::RenderAssetUsages::all())));
            }
        }
        Some(Live { pixels, points, layers, skip, cuts: default() })
    }

    /// The picture, and a layout in which every one of `n` frames is all of
    /// it: a sprite's index still says which frame it was drawn from.
    pub fn sheet(&mut self, layouts: &mut Assets<TextureAtlasLayout>, frame: (u32, u32), n: usize) -> Option<(Handle<Image>, Handle<TextureAtlasLayout>)> {
        if self.layout.as_ref().is_none_or(|l| l.0 != n) {
            let size = UVec2::new(frame.0, frame.1 + 2 * PAD as u32);
            let all = TextureAtlasLayout { size, textures: vec![URect::from_corners(UVec2::ZERO, size); n] };
            self.layout = Some((n, layouts.add(all)));
        }
        Some((self.image.clone()?, self.layout.as_ref()?.1.clone()))
    }
}

/// Ground under a sole: where its ankle is, how high the ground is (the
/// world), how it's tilted (degrees, toes up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sole {
    pub x: f32,
    pub y: f32,
    pub tilt: f32,
}

#[derive(Clone, Copy, Default, Debug)]
struct Foot {
    /// Down: where, and how far that is from where its stride has it.
    down: Option<(f32, f32)>,
    /// What it last stood on.
    from: Option<Sole>,
    /// The ground it's drawn over: how high, its tilt (eased).
    at: Option<(f32, f32)>,
}

/// Where his feet are, step to step.
#[derive(Default, Debug)]
pub struct Stance {
    feet: [Foot; 2],
    sink: f32,
    shift: f32,
    lean: f32,
    facing: f32,
    clip: String,
}

/// The pose to put on the ground, and how he's going.
pub struct Step<'a> {
    pub clip: &'a str,
    /// Where the hips are, and the ankles (near, far; how each is pitched),
    /// as drawn for flat ground.
    pub hip: Vec2,
    pub ankles: [(Vec2, f32); 2],
    /// The stride it's a frame of, and how far through it he is.
    pub gait: Option<(Gait, f32)>,
    /// Where he's drawn: the middle of him, the ground his box is on.
    pub at: Vec2,
    pub facing: f32,
    /// Speed the way he faces (cells/s).
    pub going: f32,
    /// The frame's pixel column that's the middle of him.
    pub middle: f32,
    /// The frame's row the ground is at.
    pub floor: f32,
    pub dt: f32,
}

/// The legs as they come out.
#[derive(Clone, Copy, Debug)]
pub struct Legs {
    /// The hips: down, and forward.
    pub sink: f32,
    pub shift: f32,
    pub lean: f32,
    pub ankles: [(Vec2, f32); 2],
    /// Standing at ease: his knees straight, where they can be.
    pub upright: bool,
}

/// The top of the ground in column `x`, near `level`; none: it's a wall, or
/// a drop.
fn top(grid: &impl Grid, x: i32, level: f32) -> Option<f32> {
    let at = level.round() as i32;
    let stands = |y: i32| grid.occupancy(x, y) != Occupancy::Empty;
    if grid.occupancy(x, at + UP) == Occupancy::Solid {
        return None;
    }
    (at - DOWN..at + UP).rev().find(|&y| stands(y)).map(|y| (y + 1) as f32)
}

/// The ground under a sole whose ankle's at `x`: a line laid on it, heel to
/// toe. A cell sticking up on its own gives under it.
fn sole(grid: &impl Grid, x: f32, facing: f32, level: f32) -> Option<Sole> {
    let tops: Vec<(f32, f32)> = (-2..=4).filter_map(|d| top(grid, (x + d as f32 * facing).floor() as i32, level).map(|y| (d as f32, y))).collect();
    if tops.len() < 4 {
        return None;
    }
    let mean = |side: &dyn Fn(f32) -> bool| {
        let of: Vec<f32> = tops.iter().filter(|t| side(t.0)).map(|t| t.1).collect();
        (of.len() > 1).then(|| of.iter().sum::<f32>() / of.len() as f32)
    };
    let rise = match (mean(&|d| d < 1.0), mean(&|d| d > 1.0)) {
        // (From the middle of the heel's cells to the toes'.)
        (Some(heel), Some(toe)) => ((toe - heel) / 4.0).clamp(-0.62, 0.62),
        _ => 0.0,
    };
    let mut over: Vec<f32> = tops.iter().map(|(d, y)| y - rise * d).collect();
    over.sort_by(|a, b| b.total_cmp(a));
    Some(Sole { x, y: over[1].max(over[0] - 1.5), tilt: rise.atan().to_degrees().clamp(-TILT, TILT) })
}

/// The ground for a foot at `x`; none there: nearer in under him (`home`).
fn footing(grid: &impl Grid, x: f32, home: f32, facing: f32, level: f32) -> Option<Sole> {
    let most = PULL.0.min((home - x).abs() as i32);
    (0..=most).find_map(|d| sole(grid, x + d as f32 * (home - x).signum(), facing, level))
}

/// Where two feet stand that would be at `x` (near, far): there, or the
/// nearest ground either way, one before the other still.
fn stand(grid: &impl Grid, x: [f32; 2], facing: f32, level: f32) -> [f32; 2] {
    let on = |x: f32| sole(grid, x, facing, level).is_some();
    let mut at = x.map(|x| (0..=PULL.1).flat_map(|d| [x - d as f32, x + d as f32]).find(|&x| on(x)).unwrap_or(x));
    let side = (x[1] - x[0]).signum();
    if at != x && (at[1] - at[0]) * side < APART {
        if on(at[1] - side * APART) {
            at[0] = at[1] - side * APART;
        } else if on(at[0] + side * APART) {
            at[1] = at[0] + side * APART;
        }
    }
    at
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Stance {
    /// Off the ground, or doing something else: the next step's its first.
    pub fn lift(&mut self) {
        *self = Stance::default();
    }

    /// Put the pose on the ground. None: it's as good as flat, and he's
    /// standing (as he was drawn, then).
    pub fn step(&mut self, grid: &impl Grid, s: &Step) -> Option<Legs> {
        if self.facing != s.facing {
            self.lift();
            self.facing = s.facing;
        }
        if self.clip != s.clip {
            // (What's under them's the same: only where they're put changes.)
            self.feet.iter_mut().for_each(|f| f.down = None);
            self.clip = s.clip.into();
        }
        let level = s.at.y;
        let world = |px: f32| s.at.x + s.facing * (px - s.middle);
        let frame = |x: f32| s.middle + s.facing * (x - s.at.x);
        let toward = |now: f32, to: f32, tau: f32| now + (to - now) * (1.0 - (-s.dt / tau).exp());
        let back = s.going < 0.0;
        let low = matches!(s.gait, Some((Gait::Low, _))) || s.clip == "crouch";
        let mut out = s.ankles;
        let mut lifts = [0.0f32; 2];
        // (Standing, both are put down at once.)
        let stood = |f: &Foot, x: f32| f.down.is_some_and(|(at, off)| (at - x - off).abs() < SHOVED && sole(grid, at, s.facing, level).is_some());
        if s.gait.is_none() {
            let x = s.ankles.map(|(a, _)| world(a.x));
            if !(stood(&self.feet[0], x[0]) && stood(&self.feet[1], x[1])) {
                let at = stand(grid, x, s.facing, level);
                for i in 0..2 {
                    self.feet[i].down = Some((at[i], at[i] - x[i]));
                }
            }
        }
        for (i, foot) in self.feet.iter_mut().enumerate() {
            let (goal, _) = s.ankles[i];
            let x = world(goal.x);
            let swing = s.gait.and_then(|(g, p)| {
                let q = if i == 0 { p } else { (p + 0.5).fract() };
                let (travel, duty, _) = g.shape();
                // (Backing off, the stride runs backwards.)
                (q >= duty).then(|| {
                    let u = (q - duty) / (1.0 - duty);
                    let left = if back { q - duty } else { 1.0 - q } * travel;
                    let lands = travel * duty * 0.5;
                    let hip = goal.x - g.foot(q).0.x;
                    if back { (1.0 - u, world(hip - lands - left)) } else { (u, world(hip + lands + left)) }
                })
            });
            let want = match swing {
                None => {
                    let (at, off) = foot.down.filter(|(at, off)| s.gait.is_none() || (at - x - off).abs() < SLIP).unwrap_or_else(|| {
                        let at = footing(grid, x, s.at.x, s.facing, level).map_or(x, |g| g.x);
                        (at, at - x)
                    });
                    foot.down = Some((at, off));
                    // (Nothing under it at all: it hangs, toes down.)
                    let on = sole(grid, at, s.facing, level).unwrap_or(Sole { x: at, y: level - 2.0, tilt: -18.0 });
                    foot.from = Some(on);
                    out[i].0.x = frame(at);
                    (on.y, on.tilt)
                }
                Some((u, lands)) => {
                    foot.down = None;
                    let flat = Sole { x, y: level, tilt: 0.0 };
                    let to = footing(grid, lands, s.at.x, s.facing, level).unwrap_or(flat);
                    let from = *foot.from.get_or_insert(sole(grid, x, s.facing, level).unwrap_or(flat));
                    lifts[i] = s.floor - ANKLE - goal.y;
                    // (Over whatever's in its way.)
                    let under = sole(grid, x, s.facing, level).map_or(f32::MIN, |g| g.y);
                    let t = smooth(u);
                    ((from.y + (to.y - from.y) * t).max(under), from.tilt + (to.tilt - from.tilt) * t)
                }
            };
            let tau = if swing.is_some() { 0.03 } else { 0.018 };
            let at = foot.at.map_or(want, |(y, tilt)| (toward(y, want.0, tau), toward(tilt, want.1, tau * 1.5)));
            foot.at = Some(at);
            out[i].0.y = s.floor - ANKLE - (at.0 - level) - lifts[i];
            out[i].1 += at.1;
        }

        // How the ground goes under him, from behind to before.
        let ground = |from: i32, to: i32| {
            let of: Vec<f32> = (from..=to).filter_map(|d| top(grid, (s.at.x + d as f32 * s.facing).floor() as i32, level)).collect();
            (!of.is_empty()).then(|| of.iter().sum::<f32>() / of.len() as f32)
        };
        let slope = match (ground(-10, -6), ground(6, 10)) {
            (Some(a), Some(b)) => ((b - a) / 16.0).atan().to_degrees(),
            _ => 0.0,
        };
        let lean = match s.gait {
            _ if low => (slope * LOW_LEAN.0).clamp(-LOW_LEAN.1, LOW_LEAN.1),
            Some(_) => -(slope * LEAN.0).clamp(-LEAN.1, LEAN.1),
            None => 0.0,
        };
        self.lean = toward(self.lean, lean, 0.11);

        // His weight over his feet, wherever they had to go.
        let shift = if s.gait.is_some() { 0.0 } else { (0..2).map(|i| out[i].0.x - s.ankles[i].0.x).sum::<f32>() / 2.0 };
        self.shift = toward(self.shift, shift.clamp(-SHIFT, SHIFT), 0.06);
        let hip = s.hip + Vec2::X * self.shift;

        // The hips: down till the lower foot's reached, standing; going, with
        // the ground in the middle of him.
        let sink = if s.gait.is_some() && !low {
            ((level - ground(-4, 4).unwrap_or(level)) * 0.85).clamp(0.0, SINK.1)
        } else {
            let mut down = 0.0f32;
            let mut near = f32::MAX;
            for (side, (a, _)) in [1.0, -1.0].iter().zip(&out) {
                let d = *a - hip - Vec2::X * *side;
                down = down.max(d.y - (EASY * EASY - d.x * d.x).max(0.0).sqrt());
                near = near.min(d.y);
            }
            if down > 0.0 { down.min(SINK.0) } else { (near - FOLD).clamp(-3.0, 0.0) }
        };
        self.sink = toward(self.sink, sink, 0.06);

        let flat = |f: &Foot| f.at.is_some_and(|(y, tilt)| (y - level).abs() < 1.3 && tilt.abs() < 14.0);
        if s.gait.is_none() && self.feet.iter().all(flat) && self.sink.abs() < 0.5 && self.shift.abs() < SHOVED + 0.1 {
            return None;
        }
        // (No leg longer than it is: one left behind comes up on its toes.)
        let hip = hip + Vec2::Y * self.sink;
        for (side, (a, pitch)) in [1.0, -1.0].iter().zip(&mut out) {
            let root = hip + Vec2::X * *side;
            let d = *a - root;
            let over = d.length() - STRETCH;
            if over > 0.0 {
                *a = root + d.normalize() * STRETCH;
                *pitch -= (over * 6.0).min(24.0);
            }
        }
        Some(Legs { sink: self.sink, shift: self.shift, lean: self.lean, ankles: out, upright: s.clip == "idle" })
    }
}

/// Is it a leg's layer?
fn is_leg(l: &Layer) -> bool {
    l.part.starts_with("legs_")
}

/// Where a pose's hips are.
pub fn hips(layers: &[Layer]) -> Option<Vec2> {
    let at = |l: &Layer| Vec2::new(l.at.0 as f32, l.at.1 as f32);
    let find = |n: &str| layers.iter().find(|l| l.part == n);
    find("legs_waist")
        .or_else(|| layers.iter().find(|l| matches!(l.part.as_str(), "hero_torso_hip" | "hero_torso_low")))
        .map(at)
        .or_else(|| find("hero_torso").map(|l| at(l) + Vec2::new(4.0, 15.0)))
}

/// How a pose's drawn soles are pitched (near, far).
pub fn pitches(layers: &[Layer]) -> [f32; 2] {
    ["legs_sole_near", "legs_sole_far"].map(|n| layers.iter().find(|l| l.part == n).map_or(0.0, |l| l.turn))
}

/// The pose with its legs so: the rest of it goes with the hips, turned
/// about them as he leans.
pub fn pose(base: &[Layer], hip: Vec2, legs: &Legs) -> Vec<Layer> {
    let whole = |v: f32, by: f32| (v / by).round() * by;
    let now = hip + Vec2::new(legs.shift.round(), legs.sink.round());
    let lean = whole(legs.lean, 1.0);
    let (sin, cos) = lean.to_radians().sin_cos();
    let mut out: Vec<Layer> = Vec::with_capacity(base.len() + 6);
    let mut placed = false;
    for l in base {
        if is_leg(l) {
            if !placed {
                placed = true;
                for (near, i, side) in [(false, 1, -1.0), (true, 0, 1.0)] {
                    let (ankle, pitch) = legs.ankles[i];
                    let hip = now + Vec2::X * side;
                    let share = if legs.upright { (hip.distance(ankle) + 0.2).clamp(UPRIGHT, LEG) / LEG } else { 1.0 };
                    leg_of(&mut out, share, hip, ankle, pitch, near);
                }
                // (A few degrees at a time: turned parts are kept.)
                out.iter_mut().filter(|l| is_leg(l)).for_each(|l| l.turn = whole(l.turn, 3.0));
                let turn = base.iter().find(|l| l.part == "legs_waist").map_or(0.0, |l| whole(l.turn, 1.0));
                out.push(Layer { part: "legs_waist".into(), at: (now.x as i32, now.y as i32), turn, shade: 1.0, outline: false, flip: false, tag: None });
            }
            continue;
        }
        let mut l = l.clone();
        let d = Vec2::new(l.at.0 as f32, l.at.1 as f32) - hip;
        let at = now + Vec2::new(d.x * cos + d.y * sin, -d.x * sin + d.y * cos);
        l.at = (at.x.round() as i32, at.y.round() as i32);
        // (Arms hang as they did; what's on his back leans with it.)
        let arm = l.part.starts_with("arm_") || l.part.starts_with("hero_head");
        l.turn = whole(l.turn + if arm { 0.0 } else { lean }, 1.0);
        out.push(l);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ground as high as `.0` says; nothing where it says none.
    struct Land(fn(i32) -> Option<i32>);

    impl Grid for Land {
        fn occupancy(&self, x: i32, y: i32) -> Occupancy {
            if (self.0)(x).is_some_and(|h| y < h) { Occupancy::Solid } else { Occupancy::Empty }
        }
    }

    /// His box (11 wide) on it.
    fn level(land: &Land, x: f32) -> f32 {
        ((x - 5.5).floor() as i32..=(x + 5.4).floor() as i32).filter_map(|c| (land.0)(c)).max().unwrap() as f32
    }

    fn standing<'a>(at: Vec2, facing: f32) -> Step<'a> {
        Step { clip: "idle", hip: Vec2::new(21.0, 34.0), ankles: [(Vec2::new(16.0, 46.0), 0.0), (Vec2::new(24.0, 46.0), 0.0)], gait: None, at, facing, going: 0.0, middle: 21.0, floor: 50.0, dt: 1.0 / 60.0 }
    }

    /// How far the ground a sole's drawn on is over the real ground there.
    fn over(land: &Land, s: &Step, ankle: Vec2) -> f32 {
        let x = s.at.x + s.facing * (ankle.x - s.middle);
        let y = s.at.y + s.floor - ANKLE - ankle.y;
        y - sole(land, x, s.facing, s.at.y).expect("ground").y
    }

    /// What's put together as he goes is what the compiler draws.
    #[test]
    fn a_pose_put_together_again_is_the_same_picture() {
        let mut file = platypus_art::parse(include_str!("../../../../../assets/art/player.ron")).unwrap();
        crate::creatures::body::motion::prepare("player", &mut file);
        let art = platypus_art::compile(&file).unwrap();
        let file = Arc::new(file);
        let mut puppet = Puppet::new(file.clone()).unwrap();
        for clip in ["run", "idle", "guard_walk", "crouch_walk"] {
            for &f in &art.clips[clip].frames {
                let layers = &file.poses[&art.names[f]];
                let (p, points) = puppet.pose(layers, None, 0).unwrap();
                assert_eq!(p, art.frames[f], "{}", art.names[f]);
                assert_eq!(points["foot_near"], art.anchors["foot_near"][&f]);
                let (tall, _) = puppet.pose(layers, None, PAD).unwrap();
                assert!((0..50).all(|y| (0..44).all(|x| tall.get(x, y + PAD) == p.get(x, y) || y == 49)), "{}", art.names[f]);
            }
        }
    }

    #[test]
    fn on_flat_ground_he_stands_as_drawn() {
        let land = Land(|_| Some(0));
        let mut st = Stance::default();
        for _ in 0..30 {
            assert!(st.step(&land, &standing(Vec2::new(0.5, 0.0), 1.0)).is_none());
        }
        // Nor does a cell's roughness make him shift about.
        let rough = Land(|x| Some(x.rem_euclid(3) / 2));
        assert!(Stance::default().step(&rough, &standing(Vec2::new(0.5, 1.0), 1.0)).is_none());
    }

    #[test]
    fn nudged_along_flat_ground_he_doesnt_bend_his_knees() {
        let land = Land(|_| Some(0));
        let mut st = Stance::default();
        for n in 0..120 {
            assert!(st.step(&land, &standing(Vec2::new(0.5 + n as f32 * 0.25, 0.0), 1.0)).is_none(), "after {n}");
        }
    }

    #[test]
    fn standing_both_feet_are_on_the_ground_whichever_way_he_faces() {
        for (land, what) in [(Land(|x| Some(x / 2)), "a slope"), (Land(|x| Some(if x > 21 { 7 } else { 0 })), "a step"), (Land(|x| Some(-x)), "a steep one")] {
            for facing in [1.0, -1.0] {
                let at = Vec2::new(20.5, level(&land, 20.5));
                let mut st = Stance::default();
                let mut legs = None;
                for _ in 0..60 {
                    legs = st.step(&land, &standing(at, facing));
                }
                let legs = legs.unwrap_or_else(|| panic!("{what}, facing {facing}: as on flat ground"));
                assert!(legs.sink >= -3.0 && legs.sink <= SINK.0);
                for (a, _) in legs.ankles {
                    let off = over(&land, &standing(at, facing), a);
                    assert!(off.abs() < 1.0, "{what}, facing {facing}: a sole {off} off the ground ({legs:?})");
                }
            }
        }
    }

    #[test]
    fn at_an_edge_both_feet_are_on_the_ground_and_apart() {
        // (With only the edge of his box on it, too; either side; and facing
        // the drop or away.)
        for mirror in [1.0, -1.0] {
            let land = if mirror > 0.0 { Land(|x| (x < 22).then_some(0)) } else { Land(|x| (x >= -22).then_some(0)) };
            for x in [20.5, 24.5, 26.5] {
                for facing in [1.0, -1.0] {
                    let s = standing(Vec2::new(x * mirror, 0.0), facing);
                    let mut st = Stance::default();
                    let legs = (0..60).map(|_| st.step(&land, &s)).last().unwrap();
                    let feet = st.feet.map(|f| f.down.unwrap().0);
                    for at in feet {
                        assert!(sole(&land, at, facing, 0.0).is_some(), "at {x}, facing {facing}: a foot over the drop, at {at}");
                    }
                    assert!((feet[0] - feet[1]).abs() > 3.5, "at {x}, facing {facing}: one foot on the other, {feet:?}");
                    if x > 24.0 {
                        assert!(legs.is_some_and(|l| l.shift * facing * mirror < -1.0), "at {x}, facing {facing}: {legs:?}");
                    }
                }
            }
        }
    }

    /// Going over a hill, forwards and backing off: a foot that's down stays
    /// on its spot of the ground, and nothing jumps.
    #[test]
    fn a_foot_thats_down_stays_put_over_a_hill() {
        fn hill(x: i32) -> Option<i32> {
            Some((30.0 * (x as f32 / 60.0).sin()).round() as i32)
        }
        let land = Land(hill);
        for (gait, clip, speed) in [(Gait::Run, "run", 143.0), (Gait::Sprint, "sprint", 214.0), (Gait::Guard, "guard_walk", 70.0), (Gait::Guard, "guard_walk", -70.0)] {
            let (dt, mut st) = (1.0 / 60.0, Stance::default());
            let (mut x, mut p, mut y) = (0.0f32, 0.0f32, level(&land, 0.0));
            let mut spots: [Option<(f32, f32)>; 2] = [None; 2];
            let mut before: Option<Legs> = None;
            let (mut down, mut touching) = (0, 0);
            for _ in 0..240 {
                x += speed * dt;
                p = (p + speed * dt / gait.shape().0).rem_euclid(1.0);
                // (Drawn going up and down it as he is: eased.)
                y += (level(&land, x) - y).clamp(-3.0, 3.0);
                let hip = Vec2::new(22.0, 33.4);
                let ankles = [(p, 1.0), ((p + 0.5).fract(), -1.0)].map(|(q, side)| {
                    let (g, pitch) = gait.foot(q);
                    (Vec2::new(hip.x + side + g.x, g.y), pitch)
                });
                let s = Step { clip, hip, ankles, gait: Some((gait, p)), at: Vec2::new(x, y), going: speed, ..standing(Vec2::ZERO, 1.0) };
                let legs = st.step(&land, &s).unwrap();
                for i in 0..2 {
                    let q = if i == 0 { p } else { (p + 0.5).fract() };
                    let (a, _) = legs.ankles[i];
                    let spot = (q < gait.shape().1).then(|| (x + a.x - s.middle, over(&land, &s, a)));
                    if let Some((_, off)) = spot {
                        down += 1;
                        touching += (off.abs() < 1.6) as i32;
                    }
                    if let (Some(was), Some(now)) = (spots[i], spot)
                        && was.1.abs() < 0.5
                        && now.1.abs() < 0.5
                    {
                        assert!((was.0 - now.0).abs() < 0.6, "{clip} at {speed}: a planted foot slid {}", now.0 - was.0);
                    }
                    spots[i] = spot;
                }
                if let Some(b) = before {
                    assert!((b.sink - legs.sink).abs() < 1.5, "{clip}: the hips jumped {} to {}", b.sink, legs.sink);
                }
                before = Some(legs);
            }
            assert!(touching * 100 >= down * 80, "{clip} at {speed}: on the ground {touching} of {down}");
        }
    }
}
