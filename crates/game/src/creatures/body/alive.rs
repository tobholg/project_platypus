//! Wild things drawn as they go (`platypus_art::clay::wild`): not frames
//! flipped through but a body posed each frame. A gait goes as far as the
//! ground it covers (a foot that's down stays where it is), its feet stand
//! on the ground there is, whatever it does next it goes to from how it
//! was, and turning round it turns.
//!
//! What it's doing of its own accord (grazing, washing, listening) its
//! brain says (`Doing`: brain/critters.rs).

use bevy::prelude::*;
use platypus_art::clay::wild::{Pace, Pose, Wild};
use platypus_physics::MoveState;
use platypus_sim::CellPos;

use super::animation::{Animator, CreatureSprite, body_at};
use super::planted::{Live, PAD};
use crate::creatures::Kinematics;

/// What it's at, of its own accord.
#[derive(Component, Default, Debug)]
pub struct Doing {
    /// One of its kind's clips (`Wild::clips`); none: stands, goes, flies.
    pub clip: Option<String>,
    /// Counted up each time it starts one (the same again: from its start).
    pub nth: u32,
    /// Whatever it's doing with its feet (a stalk, a pounce), not only
    /// standing still.
    pub over_all: bool,
}

impl Doing {
    pub fn start(&mut self, clip: &str, over_all: bool) {
        self.clip = Some(clip.into());
        self.over_all = over_all;
        self.nth = self.nth.wrapping_add(1);
    }
    /// The same, unless it's at it already.
    pub fn keep(&mut self, clip: &str, over_all: bool) {
        if self.clip.as_deref() != Some(clip) || self.over_all != over_all {
            self.start(clip, over_all);
        }
    }
    pub fn stop(&mut self) {
        self.clip = None;
        self.over_all = false;
    }
}

/// How one's drawn, moment to moment.
#[derive(Component)]
pub struct Alive {
    pub wild: Wild,
    clip: &'static str,
    nth: u32,
    /// Through its clip (0..1).
    phase: f32,
    /// What's left of how it was when it began this (dies away).
    left: Pose,
    /// The pose now, but for the ground and its turning.
    held: Pose,
    drawn: Option<Pose>,
    /// The ground under each foot, over what its box stands on (eased).
    ground: [f32; 4],
    /// Turning round: what's left of it (1: just begun).
    turn: f32,
    facing: f32,
    /// Where it was drawn last, across.
    pub x: f32,
    /// How fast it goes (eased), how long it's been off the ground, how
    /// fast it went up.
    speed: f32,
    air: f32,
    launch: f32,
    /// How steeply it flies (degrees, eased); how long since it was hit.
    climb: f32,
    hit: f32,
    hp: f32,
    image: Option<Handle<Image>>,
    layout: Option<Handle<TextureAtlasLayout>>,
}

impl Alive {
    pub fn new(wild: Wild, number: u64) -> Self {
        Alive {
            wild,
            clip: "",
            nth: 0,
            // (Each its own moment: a herd doesn't breathe as one.)
            phase: (number.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as f32 / (1u64 << 24) as f32,
            left: Pose::default(),
            held: Pose::default(),
            drawn: None,
            ground: [0.0; 4],
            turn: 0.0,
            facing: 0.0,
            x: f32::NAN,
            speed: 0.0,
            air: 0.0,
            launch: 1.0,
            climb: 0.0,
            hit: f32::MAX,
            hp: 0.0,
            image: None,
            layout: None,
        }
    }

    /// How it was drawn last.
    pub fn last(&self) -> Option<(Wild, Pose)> {
        Some((self.wild, self.drawn?))
    }

    pub fn clip(&self) -> &'static str {
        self.clip
    }

    /// Where its feet are, across from its middle (cells, the way it
    /// faces), and how high off the ground they're lifted.
    pub fn feet(&self) -> [(f32, f32); 4] {
        let stands = self.wild.stands();
        std::array::from_fn(|i| (stands[i] + self.held.feet[i][0], self.held.feet[i][1]))
    }
}

/// How each takes to a new thing: how long what was lasts (seconds), how
/// long it takes to turn round, how far its feet find the ground (cells),
/// how far a landing sinks it.
struct Give {
    settle: f32,
    turn: f32,
    feet: f32,
    sink: f32,
}

fn give(w: Wild) -> Give {
    let (settle, turn, feet, sink) = match w {
        Wild::Bird => (0.030, 0.10, 1.5, 0.8),
        Wild::Frog => (0.035, 0.14, 2.0, 1.0),
        Wild::Hare => (0.045, 0.16, 3.0, 1.4),
        Wild::Fox => (0.070, 0.24, 5.0, 2.0),
        Wild::Fawn => (0.065, 0.24, 5.0, 2.4),
        Wild::Heron => (0.100, 0.45, 5.0, 2.0),
        Wild::Stag | Wild::Doe => (0.090, 0.38, 8.0, 3.6),
    };
    Give { settle, turn, feet, sink }
}

/// Off the ground this long before it looks it (a bump run over isn't a
/// leap), unless it went up faster than the second (cells/s).
const AIR: (f32, f32) = (0.09, 60.0);
/// Goes over this (cells/s): walking, not standing.
const GOES: f32 = 5.0;

/// The clip for how it's going now.
fn wants(a: &Alive, k: &Kinematics, doing: Option<&Doing>) -> &'static str {
    let w = a.wild;
    let named = |n: &str| w.clips().iter().copied().find(|c| *c == n);
    if k.loco.state == MoveState::Stunned || a.hit < 0.25 {
        return "hurt";
    }
    if let Some(c) = doing.filter(|d| d.over_all).and_then(|d| named(d.clip.as_deref()?)) {
        return c;
    }
    let c = &k.loco.contacts;
    let v = k.body.vel;
    if c.submerged > 0.6 && !c.ground && !w.winged() {
        // (Paddling.)
        return if w.hops() { "hop" } else { "trot" };
    }
    if a.air > AIR.0 || (!c.ground && v.y > AIR.1) {
        if w.winged() {
            // (Hops, going nowhere much; else on its wings.)
            if a.clip == "hop" && a.phase < 1.0 && v.y.abs() < 60.0 && a.air < 0.3 {
                return "hop";
            }
            return if v.y > -28.0 {
                "flap"
            } else if a.near_ground() {
                "land"
            } else {
                "glide"
            };
        }
        let up = if w.hops() { "hop" } else { "leap" };
        return if a.clip == up && a.phase >= 1.0 || (a.clip == "fall" && v.y < 20.0) || (a.clip != up && v.y < -20.0) { "fall" } else { up };
    }
    // (Down between hops, going on: still gathered from the last. Under
    // water, along the bed: kicking.)
    if w.hops() && a.speed > GOES * 3.0 && (a.clip == "hop" || a.clip == "fall" || c.submerged > 0.6) {
        return "hop";
    }
    if a.speed > GOES && !w.hops() {
        if w == Wild::Heron {
            return "walk";
        }
        // (Into another gait only when it's well into its speeds.)
        let (slow, fast) = (w.gait(a.speed * 0.9), w.gait(a.speed * 1.1));
        return if slow != fast && (a.clip == slow || a.clip == fast) { a.clip } else { w.gait(a.speed) };
    }
    doing.and_then(|d| named(d.clip.as_deref()?)).unwrap_or("stand")
}

impl Alive {
    /// Coming down, the ground's just under it (`draw` looks).
    fn near_ground(&self) -> bool {
        self.ground[0] == f32::INFINITY
    }
}

fn image(px: &platypus_art::Pixels) -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let size = Extent3d { width: px.w, height: px.h, depth_or_array_layers: 1 };
    Image::new(size, TextureDimension::D2, px.rgba.clone(), TextureFormat::Rgba8UnormSrgb, bevy::asset::RenderAssetUsages::all())
}

/// Dead, going down: from how it held itself to how it lies.
#[derive(Component)]
pub struct GoesDown {
    wild: Wild,
    from: Pose,
    def: std::sync::Arc<crate::creatures::def::CreatureDef>,
    image: Handle<Image>,
    t: f32,
}

/// Its legs give this fast (seconds).
const DOWN_IN: f32 = 0.42;

impl GoesDown {
    /// It, and its picture (its own: its image is drawn anew as it goes).
    pub fn new(def: &std::sync::Arc<crate::creatures::def::CreatureDef>, (wild, from): (Wild, Pose), images: &mut Assets<Image>) -> Option<(Self, Handle<Image>)> {
        let h = images.add(image(&wild.picture(def.art_file.as_ref()?, &from, PAD as u32)));
        Some((GoesDown { wild, from, def: def.clone(), image: h.clone(), t: 0.0 }, h))
    }
}

pub fn goes_down(mut commands: Commands, time: Res<Time>, mut images: ResMut<Assets<Image>>, mut q: Query<(Entity, &mut GoesDown)>) {
    for (e, mut g) in &mut q {
        g.t = (g.t + time.delta_secs() / DOWN_IN).min(1.0);
        let p = g.from.mix(g.wild.lying(), g.t * g.t);
        if let (Some(file), Some(mut im)) = (g.def.art_file.as_ref(), images.get_mut(&g.image)) {
            im.data = Some(g.wild.picture(file, &p, PAD as u32).rgba);
        }
        if g.t >= 1.0 {
            commands.entity(e).remove::<GoesDown>();
        }
    }
}

type Drawn<'a> = (
    &'a Kinematics,
    &'a mut Animator,
    &'a mut Alive,
    Option<&'a Doing>,
    &'a crate::creatures::Health,
    &'a Children,
    Option<&'a super::tumble::Tumble>,
    Option<&'a crate::creatures::StepEase>,
    Option<&'a crate::magic::field::Slowed>,
);

/// Poses each and draws it.
pub fn draw(
    (time, fixed, sim): (Res<Time>, Res<Time<Fixed>>, Res<crate::world::SimWorld>),
    mut images: ResMut<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut q: Query<Drawn>,
    mut sprites: Query<(&mut Sprite, &mut Transform, &ViewVisibility), With<CreatureSprite>>,
) {
    for (k, mut anim, mut a, doing, health, children, tumble, ease, slowed) in &mut q {
        let def = anim.def.clone();
        let Some(file) = def.art_file.as_ref() else { continue };
        let a = &mut *a;
        let dt = time.delta_secs() * crate::magic::field::share(slowed);
        let w = a.wild;
        let give = give(w);
        let v = k.body.vel;
        let facing = if k.loco.facing < 0.0 { -1.0 } else { 1.0 };
        let at = crate::creatures::drawn(k, ease, fixed.overstep_fraction(), dt);
        let feet_y = at.y - k.body.half.y;
        // The top of the ground in a column, near its feet.
        let top = |x: f32, up: i32, down: i32| (-down..=up).rev().map(|d| feet_y.round() + d as f32).find(|&y| sim.world.is_solid(CellPos::from_world(x, y - 0.5))).filter(|y| !sim.world.is_solid(CellPos::from_world(x, y + 0.5)));

        // How it's going.
        let down = k.loco.contacts.ground;
        let landed = down && a.air > AIR.0;
        if down {
            a.air = 0.0;
        } else {
            if a.air == 0.0 {
                a.launch = v.y.max(30.0);
            }
            a.launch = a.launch.max(v.y);
            a.air += dt;
        }
        // (As far as it's drawn going: its feet keep to the ground they're
        // seen on.)
        let gone = if a.x.is_nan() || (at.x - a.x).abs() > 20.0 { 0.0 } else { (at.x - a.x) * facing };
        a.x = at.x;
        a.speed += (v.x.abs() - a.speed) * (dt * 14.0).min(1.0);
        a.hit += dt;
        if health.hp < a.hp - 0.5 {
            a.hit = 0.0;
        }
        a.hp = health.hp;

        // What it does, and how far through it is.
        let ground = a.ground;
        if w.winged() && !down && v.y < 0.0 && top(at.x + v.x.signum() * 6.0, 1, if w == Wild::Bird { 12 } else { 26 }).is_some() {
            a.ground[0] = f32::INFINITY;
        }
        let mut want = wants(a, k, doing);
        a.ground = ground;
        if want == "hop" && w == Wild::Heron {
            want = "walk";
        }
        let nth = doing.map_or(0, |d| d.nth);
        let pace = w.pace(want);
        let again = (nth != a.nth && doing.is_some_and(|d| d.clip.as_deref() == Some(want))) || (pace == Pace::Arc && a.phase >= 1.0 && !down && a.air <= dt * 1.5) || (want == "hurt" && a.hit == 0.0);
        let was = a.held;
        let changed = want != a.clip || again;
        if changed {
            // (One gait into another: its legs go on from where they are.)
            let goes = |c: &str| !c.is_empty() && matches!(w.pace(c), Pace::Ground(_));
            let first = a.clip.is_empty();
            if !(goes(a.clip) && goes(want) || first && matches!(pace, Pace::Loop(_))) {
                a.phase = 0.0;
            }
            a.clip = want;
        }
        a.nth = nth;
        let wet = k.loco.contacts.submerged > 0.6 && (!down || w.hops() && a.speed > GOES * 3.0);
        a.phase = match pace {
            Pace::Loop(s) => (a.phase + dt / s * if want == "flap" { 1.0 + (v.y / 400.0).clamp(-0.2, 0.3) } else { 1.0 }).fract(),
            Pace::Once(s) => (a.phase + dt / s).min(1.0),
            Pace::Ground(_) if wet => (a.phase + dt * 1.3).fract(),
            Pace::Ground(long) => (a.phase + gone / long).rem_euclid(1.0),
            Pace::Arc if wet => (a.phase + dt * 1.4).fract(),
            // (Up fast: just off; over the top: halfway; and down.)
            Pace::Arc if down => if a.phase > 0.3 { 1.0 } else { a.phase },
            Pace::Arc => a.phase.max(0.5 - 0.5 * v.y / a.launch.max(1.0)).clamp(a.phase, (a.phase + dt * 9.0).min(1.0)),
        };
        let pose = w.pose(a.clip, a.phase);
        if changed && a.drawn.is_some() {
            a.left = was.plus(pose, -1.0);
        }
        if landed {
            a.left.lift -= (k.body.half.y * 0.04 + a.launch * 0.012).min(give.sink);
        }
        let fades = (-dt / give.settle).exp();
        a.left = a.left.mix(Pose::default(), 1.0 - fades);
        a.held = pose.plus(a.left, 1.0);

        // Turning round.
        if a.facing != facing {
            a.turn = if a.facing == 0.0 { 0.0 } else { 1.0 - a.turn };
            a.facing = facing;
        }
        a.turn = (a.turn - dt / give.turn).max(0.0);
        let mut p = a.held;
        p.yaw = 180.0 * a.turn * a.turn * (3.0 - 2.0 * a.turn);

        // The ground under each foot; the body along it.
        let stands = w.stands();
        let ahead = p.yaw.to_radians().cos() * facing;
        let ease_to = (dt * 16.0).min(1.0);
        for i in 0..4 {
            let to = if down { top(at.x + (stands[i] + p.feet[i][0]) * ahead, give.feet as i32 + 1, give.feet as i32 + 2).map_or(0.0, |y| (y - feet_y).clamp(-give.feet, give.feet)) } else { 0.0 };
            a.ground[i] += (to - a.ground[i]) * ease_to;
        }
        p.ground = a.ground;
        let hind = (a.ground[2] + a.ground[3]) * 0.5;
        if w.winged() {
            p.lift += hind;
            // (It flies nose up as it climbs.)
            let to = if down { 0.0 } else { (v.y.atan2(v.x.abs().max(40.0)).to_degrees() * 0.55).clamp(-24.0, 34.0) };
            a.climb += (to - a.climb) * (dt * 7.0).min(1.0);
            p.pitch += a.climb;
        } else {
            let fore = (a.ground[0] + a.ground[1]) * 0.5;
            let long = (stands[0] + stands[1] - stands[2] - stands[3]).max(4.0) * 0.5;
            p.lift += (fore + hind) * 0.5;
            p.pitch += ((fore - hind) / long).atan().to_degrees() * 0.85;
        }

        // Drawn, if it's seen, and not just as it was.
        let mut shown = false;
        let mut spare = None;
        for child in children.iter() {
            let Ok((mut sprite, mut tf, seen)) = sprites.get_mut(child) else { continue };
            let size = UVec2::new(file.size.0, file.size.1 + 2 * PAD as u32);
            let layout = a.layout.get_or_insert_with(|| {
                let n = def.rig.as_ref().map_or(1, |r| r.frames.len());
                layouts.add(TextureAtlasLayout { size, textures: vec![URect::from_corners(UVec2::ZERO, size); n] })
            });
            if a.drawn.is_none() || (seen.get() && !a.drawn.is_some_and(|d| d.near(p))) {
                let pixels = w.picture(file, &p, PAD as u32);
                match a.image.as_ref().filter(|h| images.contains(*h)) {
                    Some(h) => {
                        if let Some(mut im) = images.get_mut(h) {
                            im.data = Some(pixels.rgba.clone());
                        }
                    }
                    None => a.image = Some(images.add(image(&pixels))),
                }
                a.drawn = Some(p);
                spare = Some(pixels);
            }
            if let Some(image) = &a.image
                && sprite.image != *image
            {
                sprite.image = image.clone();
                if let Some(atlas) = sprite.texture_atlas.as_mut() {
                    atlas.layout = layout.clone();
                    atlas.index = 0;
                }
            }
            let rot = Quat::from_rotation_z(tumble.map_or(0.0, |t| t.angle));
            sprite.flip_x = facing < 0.0;
            tf.translation = rot * body_at(&def, k).extend(0.0);
            tf.rotation = rot;
            tf.scale = Vec3::splat(def.scale);
            shown = true;
        }
        if let Some(pixels) = spare.filter(|_| shown) {
            anim.live = Some(Live::plain(pixels));
        }
    }
}
