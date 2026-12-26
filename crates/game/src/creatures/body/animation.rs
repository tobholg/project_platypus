//! Picks an animation clip from movement state and plays it on the creature's
//! sprite child. Works for every creature; clips come from its definition.

use std::sync::Arc;

use bevy::prelude::*;
use platypus_physics::MoveState;

use crate::creatures::Kinematics;
use crate::creatures::def::{CreatureArt, CreatureDef};

pub struct AnimationPlugin;

/// Marks the child entity that draws a creature.
#[derive(Component)]
pub struct CreatureSprite;

/// The child that draws a creature's eyes alone (`CreatureDef::eyes`),
/// over the dark: it follows the body's frame.
#[derive(Component)]
pub struct CreatureEyes;

/// Eyes that blink now and then (each on its own beat): shut a moment.
#[derive(Component)]
pub struct Blinks;

/// Over the darkness (the light overlay is at 15–15.5).
pub const Z_EYES: f32 = 16.2;

/// Blinks: every 2.5–6 s (each its own), shut this long.
const BLINK_SHUT: f32 = 0.14;

pub fn blink(time: Res<Time>, mut eyes: Query<(Entity, &mut Visibility), With<Blinks>>) {
    let t = time.elapsed_secs();
    for (e, mut vis) in &mut eyes {
        let h = platypus_sim::rng::hash(&[e.to_bits(), 0xB11C]);
        let period = 2.5 + (h % 1000) as f32 / 1000.0 * 3.5;
        let phase = ((h >> 12) % 1000) as f32 / 1000.0 * period;
        let want = if (t + phase).rem_euclid(period) < BLINK_SHUT { Visibility::Hidden } else { Visibility::Inherited };
        if *vis != want {
            *vis = want;
        }
    }
}

/// The fan (and pose tag) of an arm that aims.
pub const FRONT_ARM: &str = "front_arm";

/// The child entity drawing a rig's aiming arm (hidden unless aiming).
#[derive(Component)]
pub struct ArmSprite;

/// Aiming at `at` (a world point) for `left` more seconds: a rig points its
/// front arm there (casting; weapons later).
#[derive(Component, Clone, Copy, Debug)]
pub struct Aiming {
    pub at: Vec2,
    pub left: f32,
}

/// Where the creature's (front) hand is: in the world (spells leave from
/// it), and from its centre as drawn (a held weapon sits there). From the
/// aiming arm while it aims, else from the pose's `hand` anchor.
#[derive(Component, Default, Clone, Copy, Debug)]
pub struct HandPos {
    pub at: Option<Vec2>,
    pub local: Option<Vec3>,
    /// The off (back) hand, from its centre as drawn: a torch sits there.
    pub off: Option<Vec3>,
    /// Its brow, from its centre as drawn (the head's `brow` point): a
    /// mining helmet's lamp shines from there.
    pub brow: Option<Vec3>,
}

/// Where its feet are as drawn, from its centre: the pose's `foot_near` and
/// `foot_far` anchors (each leg part marks the middle of its sole). Rocket
/// boots fire from them (`gear::boots`).
#[derive(Component, Default, Clone, Copy, Debug)]
pub struct Soles {
    pub near: Option<Vec2>,
    pub far: Option<Vec2>,
}

#[derive(Component)]
pub struct Animator {
    pub def: Arc<CreatureDef>,
    clip: String,
    frame: usize,
    timer: f32,
    /// Set by gameplay (e.g. an attack) to play a clip regardless of movement.
    pub force: Option<String>,
    /// A seated idle changes only the rendered pose and facing.
    pub by_fire: Option<(&'static str, f32)>,
    /// Seconds off the ground (stepping up a bump lifts a body for a tick:
    /// not a jump), and whether it's running (with some give either way).
    air: f32,
    running: bool,
    /// Going well under its run (its `stalk` clip, if it has one).
    slow: bool,
    /// A clip that doesn't loop has played to its end.
    done: bool,
    /// A short visual compression on landing. Never holds input.
    settle: f32,
    /// Travel through the current stride (kept when shifting gears).
    stride: f32,
    /// The body frame drawn now (what a blade hits: `opaque`).
    pub shown: usize,
    /// Drawn with its feet on the ground, in place of that frame.
    pub live: Option<super::planted::Live>,
}

impl Animator {
    pub fn new(def: Arc<CreatureDef>) -> Self {
        Animator { def, clip: String::new(), frame: 0, timer: 0.0, force: None, by_fire: None, air: 0.0, running: false, slow: false, done: false, settle: 0., stride: 0.0, shown: 0, live: None }
    }

    /// A seated pose can face the fire independently of movement.
    pub fn drawn_facing(&self, k: &Kinematics) -> f32 {
        self.by_fire.filter(|(pose, _)| *pose == self.clip).map_or(k.loco.facing, |(_, f)| f)
    }

    /// Pick the clip (and its image) again next frame (the art changed).
    pub fn refresh(&mut self) {
        self.clip.clear();
    }

    /// Play `clip` over whatever movement would pick, from its start (again,
    /// if it's already playing), until `force` is cleared.
    pub fn play(&mut self, clip: &str) {
        self.force = Some(clip.into());
        self.clip.clear();
    }

    /// Is there anything of it at this pixel of its frame, as it shows now?
    pub fn opaque(&self, x: i32, y: i32) -> bool {
        match &self.live {
            Some(l) => l.pixels.opaque(x, y + super::planted::PAD),
            None => self.def.rig.as_ref().and_then(|r| r.frames.get(self.shown)).is_some_and(|f| f.opaque(x, y)),
        }
    }

    /// Where a named point of it is, as it shows now (a pixel of its frame).
    pub fn point(&self, name: &str) -> Option<(i32, i32)> {
        match &self.live {
            Some(l) => l.points.get(name).copied(),
            None => self.def.rig.as_ref()?.anchors.get(name)?.get(&self.shown).copied(),
        }
    }

    /// The clip playing (empty before the first frame's drawn).
    pub fn clip_name(&self) -> &str {
        &self.clip
    }

    /// The clip playing doesn't loop and has reached its end.
    pub fn finished(&self) -> bool {
        self.done
    }
}

/// Off the ground this long before it looks airborne (unless it jumped).
const AIR_GRACE: f32 = 0.12;
/// Starts running above this speed, stops below the lower one (cells/s).
const RUN_ON: f32 = 12.0;
const RUN_OFF: f32 = 4.5;
/// Slow: under this share of its run (and till over the second).
const SLOW: (f32, f32) = (0.62, 0.74);
/// Firing against the way it's going faster than this (cells/s): braking.
const BRAKE_FROM: f32 = 60.0;

/// Clip wanted for a movement state, with fallbacks so a creature only needs
/// `idle`. Stepping up a bump (a tick off the ground) doesn't count as air;
/// running starts and stops with some give, so it doesn't flicker.

/// In water over its middle and off the bottom: swimming or treading.
pub fn swims(k: &Kinematics) -> bool {
    k.loco.contacts.submerged > 0.5 && !k.loco.contacts.ground && !k.loco.rocketing()
}

/// Swimming (not treading water): going somewhere, or just stroked.
pub fn swimming(k: &Kinematics) -> bool {
    // (Sinking or drifting with no stroke behind it isn't swimming.)
    swims(k) && (k.loco.stroke_phase().is_some() || (k.loco.since_stroke() < STROKED && k.body.vel.length() > SWIM_FROM))
}

/// Its strokes stopped, it's still swimming (gliding on) while it goes
/// faster than this (cells/s), for this long (seconds); then it treads.
const SWIM_FROM: f32 = 38.0;
const STROKED: f32 = 1.2;
/// A `swim` clip's frames are the glide, then these: each from this far
/// into the stroke (`Locomotion::stroke_phase`): the pull begun, the pull
/// through, gathered, the kick; then the glide again.
const SWIM_FRAMES: [f32; 5] = [0.07, 0.2, 0.38, 0.57, 0.76];

fn wanted(k: &Kinematics, anim: &mut Animator, guarding: bool, dt: f32) -> &'static [&'static str] {
    let v = k.body.vel;
    anim.air = if k.loco.state == MoveState::Air { anim.air + dt } else { 0.0 };
    let airborne = anim.air > AIR_GRACE || v.y > 90.0;
    anim.running = if anim.running { v.x.abs() > RUN_OFF } else { v.x.abs() > RUN_ON };
    let run = (anim.def.movement.run_speed * anim.def.movement.scale).max(1.0);
    anim.slow = v.x.abs() < run * if anim.slow { SLOW.1 } else { SLOW.0 };
    // If a low ceiling prevents standing up, keep the low silhouette even
    // when briefly off the ground or dashing under it.
    if k.loco.crouching {
        return if anim.running { &["crouch_walk", "crouch", "run", "idle"] } else { &["crouch", "idle"] };
    }
    // Rocket boots firing: flying (or braking, pushing against the way
    // it's going); weightless, touching nothing: adrift.
    let busy = matches!(k.loco.state, MoveState::Dash | MoveState::Stunned);
    if !busy && k.loco.rocketing() {
        let speed = v.length();
        return if speed > BRAKE_FROM && v.dot(k.loco.thrust()) < -0.5 * speed { &["brake", "rocket", "jump", "idle"] } else { &["rocket", "jump", "idle"] };
    }
    let c = k.loco.contacts;
    if !busy && k.loco.floating() && !(c.ground || c.ceiling || c.wall_left || c.wall_right) {
        return &["float", "fall", "idle"];
    }
    // In water, off the bottom, one that swims (has the clips; the rest
    // do as on land): swimming while it strokes or still glides, else
    // treading water.
    if !busy && swims(k) && anim.def.animations.contains_key("swim") {
        return if swimming(k) { &["swim", "fall", "idle"] } else { &["tread", "swim", "fall", "idle"] };
    }
    match k.loco.state {
        MoveState::Dash => &["dash", "run", "idle"],
        MoveState::WallSlide => &["wall", "fall", "idle"],
        MoveState::Stunned => &["hurt", "fall", "idle"],
        MoveState::Air if airborne && v.y > 0.0 => &["jump", "fall", "idle"],
        MoveState::Air if airborne => &["fall", "jump", "idle"],
        // A blade or a shield up: braced, or going step by step.
        _ if guarding && anim.running => &["guard_walk", "run", "idle"],
        _ if guarding => &["guard", "idle"],
        _ if k.loco.sprinting && anim.running => &["sprint", "run", "idle"],
        _ if anim.running && anim.slow => &["stalk", "run", "idle"],
        _ if anim.running => &["run", "idle"],
        _ => &["idle"],
    }
}

impl Plugin for AnimationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (animate, super::alive::draw, super::alive::goes_down, blink));
    }
}

type Animated<'a> = (&'a Kinematics, &'a mut Animator, &'a Children, Option<&'a mut Aiming>, Option<&'a mut HandPos>, Option<&'a mut Soles>, Option<&'a super::tumble::Tumble>, Option<&'a super::parts::Severed>, (Option<&'a Hug>, Option<&'a crate::gear::shield::Guard>, Has<crate::combat::Swing>, Option<&'a mut super::planted::Planted>, Option<&'a crate::creatures::StepEase>), Option<&'a crate::magic::field::Slowed>, Option<&'a crate::zerog::Turning>, Option<&'a super::legs::Legs>);
type BodySprites = (With<CreatureSprite>, Without<ArmSprite>, Without<CreatureEyes>);
type EyeSprites = (With<CreatureEyes>, Without<CreatureSprite>, Without<ArmSprite>);
type Arms<'a> = (&'a mut Sprite, &'a mut Transform, &'a mut Visibility);

#[allow(clippy::too_many_arguments)]
pub fn animate(
    (time, fixed, sim): (Res<Time>, Res<Time<Fixed>>, Res<crate::world::SimWorld>),
    assets: Res<AssetServer>,
    mut art: ResMut<CreatureArt>,
    mut images: ResMut<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut creatures: Query<Animated, Without<super::alive::Alive>>,
    mut sprites: Query<(&mut Sprite, &mut Transform), BodySprites>,
    mut arms: Query<Arms, With<ArmSprite>>,
    mut eyes: Query<(&mut Sprite, &mut Transform), EyeSprites>,
) {
    for (k, mut anim, children, mut aiming, hand, soles, tumble, severed, (hug, guard, swinging, mut planted, ease), slowed, turning, legs) in &mut creatures {
        let anim = &mut *anim;
        let def = anim.def.clone();
        let dt = time.delta_secs() * crate::magic::field::share(slowed);
        let guard = guard.filter(|g| g.raised && !swinging);
        let want = wanted(k, anim, guard.is_some(), dt);
        let name = match &anim.force {
            Some(f) if def.animations.contains_key(f) => f.clone(),
            _ if anim.by_fire.is_some() => anim.by_fire.unwrap().0.to_string(),
            _ => want.iter().find(|n| def.animations.contains_key(**n)).map(|n| n.to_string()).unwrap_or_default(),
        };
        let Some(clip) = def.animations.get(&name) else { continue };
        anim.settle = (anim.settle - dt).max(0.);
        if def.art.as_deref() == Some("player") && k.loco.grounded() && anim.clip == "fall" && anim.air == 0. {
            if name == "run" || name == "sprint" {
                anim.stride = if anim.stride < 0.5 { 0. } else { 0.5 };
            } else if name == "idle" {
                anim.settle = 0.105;
            }
        }
        let changed = name != anim.clip;
        if changed {
            debug!("clip {} -> {} (state {:?}, vel {:.0},{:.0})", anim.clip, name, k.loco.state, k.body.vel.x, k.body.vel.y);
        }
        if changed {
            anim.clip = name;
            anim.frame = 0;
            anim.timer = 0.0;
            anim.done = false;
        } else {
            // A run goes at the pace it's running (half to one and a half
            // times its rate), and backwards when it moves away from where
            // it faces (backing off while aiming).
            let mut rate = 1.0;
            let mut back = false;
            if name == "run" || name == "stalk" {
                let run = (def.movement.run_speed * def.movement.scale).max(1.0);
                rate = (k.body.vel.x.abs() / run).clamp(0.5, 1.5);
                back = k.body.vel.x * k.loco.facing < 0.0;
            }
            anim.timer += dt * rate;
            let step = 1.0 / clip.fps.max(0.01);
            let n = clip.frames.len();
            while anim.timer >= step {
                anim.timer -= step;
                anim.frame = if back {
                    (anim.frame + n - 1) % n
                } else if anim.frame + 1 < n {
                    anim.frame + 1
                } else if clip.looping {
                    0
                } else {
                    anim.done = true;
                    anim.frame
                };
            }
        }
        // A swim's frame is where its stroke is: the pull, gathered, the
        // kick, the glide.
        if def.art.as_deref() == Some("player")
            && let Some(frame) = super::motion::player::frame(&anim.clip, k.body.vel, k.loco.facing, dt, &mut anim.stride, k.loco.stroke_phase(), clip.frames.len())
        {
            anim.frame = frame;
        } else if anim.clip == "swim" {
            let at = k.loco.stroke_phase().map_or(0, |ph| SWIM_FRAMES.iter().filter(|&&from| ph >= from).count() % SWIM_FRAMES.len());
            anim.frame = at.min(clip.frames.len().saturating_sub(1));
        }
        // In step with its feet (`legs::in_step`): the run's frame is where
        // its gait is, whatever the clock says.
        if matches!(anim.clip.as_str(), "run" | "stalk")
            && let Some(p) = legs.and_then(|l| l.in_step())
        {
            let n = clip.frames.len().max(1);
            anim.frame = ((p * n as f32) as usize).min(n - 1);
        }

        let facing = anim.drawn_facing(k);
        let (fw, fh) = (def.sprite.frame.0 as f32, def.sprite.frame.1 as f32);
        // The frame's `feet` pixel under the centre of the collision box.
        let body_at = body_at(&def, k).extend(0.0);
        let mut index = clip.frames.get(anim.frame).copied().unwrap_or(0);
        // A stationary landing sinks onto both soles. On the move, carry
        // straight through into a planted stride to avoid sliding.
        if anim.settle > 0. && anim.clip == "idle" && let Some(land) = def.animations.get("land") {
            let p = 1. - anim.settle / 0.105;
            index = land.frames.get((p * land.frames.len() as f32) as usize).copied().unwrap_or(index);
        }
        if anim.clip == "run" && matches!(def.art.as_deref(), Some("zombie" | "zombie_crimson")) {
            use super::parts::Limb;
            let crawling = severed.is_some_and(|s| s.has(Limb::Leg(0)) && s.has(Limb::Leg(1)));
            if crawling {
                // The leg clock can stop after both feet are lost.
                anim.stride = (anim.stride + dt * k.body.vel.x.abs() / 19.).fract();
                if let Some(drag) = def.animations.get("drag") {
                    index = drag.frames.get((anim.stride * drag.frames.len() as f32) as usize).copied().unwrap_or(index);
                }
            } else if k.body.vel.x.abs() > 120. && let Some(rush) = def.animations.get("rush") {
                index = rush.frames.get(anim.frame).copied().unwrap_or(index);
            }
        }
        // Aiming: the pose without its front arm, and the arm drawn at the
        // angle nearest the aim, its pivot at the pose's shoulder.
        if let Some(a) = aiming.as_deref_mut() {
            a.left -= dt;
        }
        // His feet on the ground, whatever it's like (`planted`).
        let feet = planted.as_deref_mut().and_then(|p| {
            let stands = anim.air <= AIR_GRACE && turning.is_none_or(|t| t.angle == 0.0) && tumble.is_none_or(|t| t.angle == 0.0);
            let feet = (stands && matches!(anim.clip.as_str(), "idle" | "run" | "sprint" | "crouch" | "crouch_walk" | "guard" | "guard_walk" | "terrified"))
                .then(|| plant(&def, anim, k, &mut p.stance, &sim, index, crate::creatures::drawn(k, ease, fixed.overstep_fraction(), dt), dt));
            if feet.is_none() {
                p.stance.lift();
            }
            feet.flatten()
        });
        let mut arm: Option<(usize, Vec3)> = None;
        let mut hand_at: Option<Vec3> = None;
        // (A frame pixel's place relative to the creature's centre.)
        let sc = def.scale;
        let local = |px: f32, py: f32| body_at + Vec3::new((px + 0.5 - fw / 2.0) * facing, -(py + 0.5 - fh / 2.0), 0.0) * sc;
        // (A blade up on guard: likewise, the arm bent to it.)
        let guard = guard.filter(|g| g.sword);
        if let Some(rig) = def.rig.as_ref()
            && let Some(at) = guard.map(|_| None).or_else(|| aiming.as_deref().filter(|a| a.left > 0.0).map(|a| Some(a.at)))
            && let Some(&bare) = rig.without.get(&(index, FRONT_ARM.to_string()))
            && let Some(&(sx, sy)) = feet.as_ref().and_then(|f| f.iter().find(|l| l.tag.as_deref() == Some(FRONT_ARM)).map(|l| &l.at)).or_else(|| rig.anchors.get(FRONT_ARM).and_then(|m| m.get(&index)))
        {
            // (Weightless and turned, the whole of it is: the aim as it
            // sees it, from its turned shoulder.)
            let turned = turning.map_or(0.0, |t| t.angle);
            let shoulder = k.body.pos + Vec2::from_angle(turned).rotate(local(sx as f32, sy as f32).truncate());
            let f = match at {
                Some(at) => {
                    let d = Vec2::from_angle(-turned).rotate(at - shoulder);
                    rig.fan_frame(FRONT_ARM, d.y.atan2(d.x.abs()).to_degrees())
                }
                None => rig.fan_frame("guard", if guard.is_some_and(|g| g.parry > 0.0) { 1.0 } else { 0.0 }),
            };
            if let Some(f) = f {
                let (px, py) = rig.fan_pivot;
                let offset = Vec3::new((sx - px) as f32 * facing, -((sy - py) as f32), 0.01);
                arm = Some((f, body_at + offset));
                index = bare;
                if let Some(&(hx, hy)) = rig.anchors.get("hand").and_then(|m| m.get(&f)) {
                    hand_at = Some(local(hx as f32, hy as f32) + offset);
                }
            }
        }
        anim.shown = index;
        // (Put together again: without its front arm, if that's drawn apart.)
        let was_live = anim.live.is_some();
        anim.live = match (feet, planted.as_deref_mut(), def.drawn_from()) {
            (Some(layers), Some(p), Some(file)) => p.draw(&mut images, file, anim.live.take(), layers, arm.is_some().then_some(FRONT_ARM)),
            _ => None,
        };
        // Not aiming: the pose's own hand.
        if arm.is_none()
            && let Some((hx, hy)) = anim.point("hand")
        {
            hand_at = Some(local(hx as f32, hy as f32));
        }
        // Its weapon arm cut off: it strikes from its mouth, if it has one
        // drawn (a zombie's bite).
        if severed.is_some_and(|s| s.has(super::parts::Limb::Arm(0)))
            && let Some((mx, my)) = anim.point("mouth")
        {
            hand_at = Some(local(mx as f32, my as f32));
        }
        if let Some(mut s) = soles {
            let foot = |name: &str| anim.point(name).map(|(x, y)| local(x as f32, y as f32).truncate());
            s.near = foot("foot_near");
            s.far = foot("foot_far");
        }
        let off = anim.point("back_arm.hand").map(|(x, y)| local(x as f32, y as f32));
        let brow = anim.point("brow").map(|(x, y)| local(x as f32, y as f32));
        if let Some(mut h) = hand {
            h.off = off;
            h.brow = brow;
            h.at = hand_at.map(|l| k.body.pos + l.truncate());
            h.local = hand_at;
        }

        let sheet = anim.live.as_ref().and_then(|_| planted.as_deref_mut()?.sheet(&mut layouts, def.sprite.frame, def.rig.as_ref()?.frames.len()));
        let mut shown = None;
        for child in children.iter() {
            if let Ok((mut sprite, mut tf, mut vis)) = arms.get_mut(child) {
                *vis = if arm.is_some() { Visibility::Inherited } else { Visibility::Hidden };
                if let Some((f, at)) = arm {
                    sprite.image = art.image(&assets, &mut images, &clip.image, def.atlas.as_deref());
                    if let Some(atlas) = sprite.texture_atlas.as_mut() {
                        atlas.layout = art.layout(&mut layouts, def.sprite.frame, clip.columns, clip.rows);
                        atlas.index = f;
                    }
                    sprite.flip_x = facing < 0.0;
                    tf.translation = at;
                    tf.scale = Vec3::splat(sc);
                }
                continue;
            }
            let Ok((mut sprite, mut tf)) = sprites.get_mut(child) else { continue };
            if let Some((image, layout)) = &sheet {
                if sprite.image != *image {
                    sprite.image = image.clone();
                }
                if let Some(atlas) = sprite.texture_atlas.as_mut() {
                    atlas.layout = layout.clone();
                }
            } else if changed || was_live {
                sprite.image = art.image(&assets, &mut images, &clip.image, def.atlas.as_deref());
                if let Some(atlas) = sprite.texture_atlas.as_mut() {
                    atlas.layout = art.layout(&mut layouts, def.sprite.frame, clip.columns, clip.rows);
                }
            }
            if let Some(atlas) = sprite.texture_atlas.as_mut() {
                atlas.index = index;
            }
            // A climber on a wall or ceiling is drawn turned to it, its
            // feet on it (upside down on a ceiling, so it faces the other way);
            // on the wall behind, turned the way it crawls.
            let v = k.body.vel;
            let crawl = if v.length() > 7.5 { v.y.atan2(v.x.abs()) * facing } else { 0.0 };
            // (Knocked about: spinning, `tumble`.)
            // (One that hugs the ground: tilted with its slope.)
            let turn = k.loco.clinging().map_or(hug.map_or(0.0, |h| h.0), |d| if d == Vec2::ZERO { crawl } else { d.y.atan2(d.x) + std::f32::consts::FRAC_PI_2 }) + tumble.map_or(0.0, |t| t.angle);
            let rot = Quat::from_rotation_z(turn);
            sprite.flip_x = (facing < 0.0) != (turn.abs() > 3.0);
            tf.translation = rot * body_at;
            tf.rotation = rot;
            tf.scale = Vec3::splat(sc);
            shown = Some((index, sprite.flip_x, tf.translation, rot));
        }
        // Its eyes: the body's frame, only their pixels, over the dark.
        if let Some((index, flip, at, rot)) = shown
            && let (Some(color), Some(pixels)) = (def.eyes, def.atlas.as_deref())
        {
            for child in children.iter() {
                let Ok((mut sprite, mut tf)) = eyes.get_mut(child) else { continue };
                if changed {
                    sprite.image = art.eyes(&mut images, &clip.image, pixels, color);
                    if let Some(atlas) = sprite.texture_atlas.as_mut() {
                        atlas.layout = art.layout(&mut layouts, def.sprite.frame, clip.columns, clip.rows);
                    }
                }
                if let Some(atlas) = sprite.texture_atlas.as_mut() {
                    atlas.index = index;
                }
                sprite.flip_x = flip;
                tf.translation = at.truncate().extend(Z_EYES - def.z);
                tf.rotation = rot;
                tf.scale = Vec3::splat(def.scale);
            }
        }
    }
}

/// The layers of frame `index` with its feet on the ground under where it's
/// drawn (`at`). None: as the frame has them.
#[allow(clippy::too_many_arguments)]
fn plant(def: &CreatureDef, anim: &Animator, k: &Kinematics, stance: &mut super::planted::Stance, sim: &crate::world::SimWorld, index: usize, at: Vec2, dt: f32) -> Option<Vec<platypus_art::Layer>> {
    use super::motion::player::Gait;
    use super::planted::{Step, hips, pitches, pose};
    let rig = def.rig.as_ref()?;
    let base = def.drawn_from()?.poses.get(rig.names.get(index)?)?;
    let hip = hips(base)?;
    let gait = Gait::of(&anim.clip).map(|g| (g, anim.stride));
    let ankles = match gait {
        Some((g, p)) => [(p, 1.0), ((p + 0.5).fract(), -1.0)].map(|(q, side)| {
            let (goal, pitch) = g.foot(q);
            (Vec2::new(hip.x + side + goal.x, goal.y), pitch)
        }),
        // (The middle of a sole's a cell before its ankle, two under it.)
        None => {
            let ankle = |n: &str| rig.anchors.get(n).and_then(|m| m.get(&index)).map(|&(x, y)| Vec2::new(x as f32 - 1.0, y as f32 - 2.0));
            let [near, far] = pitches(base);
            [(ankle("foot_near")?, near), (ankle("foot_far")?, far)]
        }
    };
    let facing = k.loco.facing;
    let step = Step {
        clip: &anim.clip,
        hip,
        ankles,
        gait,
        at: at - Vec2::Y * k.body.half.y,
        facing,
        going: k.body.vel.x * facing,
        middle: def.sprite.feet.0 - 0.5,
        floor: def.sprite.feet.1,
        dt,
    };
    Some(pose(base, hip, &stance.step(&crate::creatures::WorldGrid(&sim.world), &step)?))
}

/// Where a creature's sprite is drawn, from its centre (the frame's feet
/// pixel under the middle of its box).
/// How far a ground-hugging body (`CreatureDef::hug`) is tilted with the
/// slope under it (radians, eased toward it).
#[derive(Component, Default)]
pub struct Hug(pub f32);

/// The most a body tilts with a slope, and how fast it eases to it.
const HUG_MOST: f32 = 0.9;
const HUG_EASE: f32 = 14.0;

/// One that hugs the ground lies along it: the slope between the ground
/// under its back and its front, standing on it; level in the air (on a
/// wall it's turned to the wall: `animate`).
pub fn hug(mut commands: Commands, time: Res<Time>, sim: Res<crate::world::SimWorld>, mut q: Query<(Entity, &Animator, &Kinematics, Option<&mut Hug>)>) {
    let dt = time.delta_secs();
    for (e, anim, k, h) in &mut q {
        if !anim.def.hug {
            continue;
        }
        let Some(mut h) = h else {
            commands.entity(e).insert(Hug::default());
            continue;
        };
        let feet = k.body.pos.y - k.body.half.y;
        let ground = |x: f32| (-10..8).rev().map(|d| feet + d as f32).find(|&y| sim.world.is_solid(platypus_sim::CellPos::from_world(x, y)));
        let reach = k.body.half.x * 0.8;
        let want = match (k.loco.grounded(), ground(k.body.pos.x - reach), ground(k.body.pos.x + reach)) {
            (true, Some(a), Some(b)) => ((b - a) / (2.0 * reach)).atan().clamp(-HUG_MOST, HUG_MOST),
            _ => 0.0,
        };
        h.0 += (want - h.0) * (HUG_EASE * dt).min(1.0);
    }
}

pub fn body_at(def: &CreatureDef, k: &Kinematics) -> Vec2 {
    let (fw, fh) = (def.sprite.frame.0 as f32, def.sprite.frame.1 as f32);
    let (ax, ay) = def.sprite.feet;
    let s = def.scale;
    Vec2::new((fw / 2.0 - ax) * k.loco.facing * s, -k.body.half.y + (ay - fh / 2.0) * s)
}

/// Whether a world point falls on its picture as it shows now: an opaque
/// pixel of its frame (a head drawn above its box, an arm reaching out of
/// it). What strikes a creature (a blade, an arrow, a spell) asks this as
/// well as its box: its box is where it stands, not all of what's drawn.
pub fn on_picture(anim: &Animator, k: &Kinematics, at: Vec2) -> bool {
    if anim.def.rig.is_none() {
        return false;
    }
    let (lo, hi) = picture_bounds(anim, k);
    if at.cmplt(lo).any() || at.cmpgt(hi).any() {
        return false;
    }
    let (px, py) = pixel_at(&anim.def, k, at);
    anim.opaque(px, py)
}

/// The world box its picture covers (its frame, wherever it's drawn):
/// within it, `on_picture` may be so.
pub fn picture_bounds(anim: &Animator, k: &Kinematics) -> (Vec2, Vec2) {
    let def = &anim.def;
    let mid = k.body.pos + body_at(def, k);
    let half = Vec2::new(def.sprite.frame.0 as f32, def.sprite.frame.1 as f32) * def.scale / 2.0;
    let more = Vec2::Y * if anim.live.is_some() { super::planted::PAD as f32 * def.scale } else { 0.0 };
    (mid - half - more, mid + half + more)
}

/// The pixel of its frame a world point falls on (it may be off the frame).
pub fn pixel_at(def: &CreatureDef, k: &Kinematics, world: Vec2) -> (i32, i32) {
    let (fw, fh) = (def.sprite.frame.0 as f32, def.sprite.frame.1 as f32);
    let d = (world - k.body.pos - body_at(def, k)) / def.scale.max(0.01);
    (((d.x * k.loco.facing) + fw / 2.0 - 0.5).round() as i32, (fh / 2.0 - 0.5 - d.y).round() as i32)
}
