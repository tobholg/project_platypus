//! Wall eyes: an elder watcher's, set in the rock about you (`watcher.rs`:
//! `eyes`). Each looks after you, and what it sees the elder sees: hide from
//! the big one and it knows where you are all the same, its gaze coming out
//! of whichever of them has you. Put them out (a blow or two, an arrow), dig
//! the rock from behind one, or lay a block over it; one lost, the elder
//! flinches; the last of them, it reels.
//!
//! The elder shut (blinded), they're shut; dead, they burst.

use bevy::prelude::*;
use serde::Deserialize;

use super::watcher::{Watcher, clear, solid};
use super::{CustomCreature, CustomSet};
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprites};
use crate::creatures::body::animation::Animator;
use crate::creatures::{Health, Kinematics, Team};
use crate::world::{ChunkLoader, SimWorld};

#[derive(Component, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct WallEye {
    /// Whose it is.
    #[serde(skip)]
    pub of: Option<Entity>,
    /// Where it's set, and the way out of the rock there.
    #[serde(skip)]
    pub home: Vec2,
    #[serde(skip)]
    pub out: Vec2,
    /// The way it looks; what it sees, if anything.
    #[serde(skip)]
    pub look: Vec2,
    #[serde(skip)]
    pub sees: Option<Vec2>,
    #[serde(skip)]
    age: f32,
    #[serde(skip)]
    shut: bool,
}

impl WallEye {
    /// One of `of`'s, set at `home`, the rock's way out there `out`.
    pub fn new(of: Entity, home: Vec2, out: Vec2) -> Self {
        WallEye { of: Some(of), home, out, look: out, ..default() }
    }
}

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
/// It opens this long after it's set; sees this far; turns this fast after
/// you (rad/s).
const OPENS: f32 = 0.6;
const SEES: f32 = 170.0;
const TURNS: f32 = 3.0;
/// Its middle this far out of the rock.
pub const OUT: f32 = 4.0;

impl CustomCreature for WallEye {
    const NAME: &'static str = "wall_eye";

    fn build(app: &mut App) {
        app.init_resource::<WallEyeCanvas>().add_systems(FixedUpdate, look.in_set(CustomSet::Think).before(super::watcher::think)).add_systems(Update, draw);
    }
}

fn look(sim: Res<SimWorld>, mut q: Query<(&mut WallEye, &mut Kinematics, &mut Health, &mut Animator)>, elders: Query<&Watcher>, hunted: Query<(&Kinematics, &Team), Without<WallEye>>) {
    for (mut w, mut k, mut h, mut anim) in &mut q {
        // (Its elder gone, or the rock behind it: it's done.)
        let elder = w.of.and_then(|e| elders.get(e).ok());
        let held = (0..4).any(|d| solid(&sim, w.home - w.out * (OUT + d as f32)));
        let (Some(elder), true) = (elder, held) else {
            h.hp = 0.0;
            continue;
        };
        w.age += DT;
        (k.body.pos, k.body.vel) = (w.home, Vec2::ZERO);
        w.shut = elder.sightless() || w.age < OPENS;
        let at = w.home;
        let near = hunted.iter().filter(|(_, t)| t.hunted()).map(|(tk, _)| tk.body.pos).filter(|p| p.distance(at) < SEES).min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
        w.sees = near.filter(|p| !w.shut && clear(&sim, at + w.out * 2.0, *p));
        if let Some(p) = near.filter(|_| !w.shut) {
            let by = w.look.angle_to((p - at).normalize_or(w.look)).clamp(-TURNS * DT, TURNS * DT);
            w.look = Vec2::from_angle(by).rotate(w.look).normalize_or(w.out);
        }
        let clip = if w.shut { "shut" } else { "idle" };
        if anim.force.as_deref() != Some(clip) {
            anim.play(clip);
        }
    }
}

/// Its iris (its picture's its white and its lids), over the dark: you can
/// find them.
#[derive(Resource)]
pub struct WallEyeCanvas(Canvas);

impl Default for WallEyeCanvas {
    fn default() -> Self {
        WallEyeCanvas(Canvas::new("Wall eyes", 15.5))
    }
}

fn draw(mut commands: Commands, mut canvas: ResMut<WallEyeCanvas>, mut images: ResMut<Assets<Image>>, camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>, q: Query<&WallEye>, mut sprites: CanvasSprites) {
    let Ok((cam, loader)) = camera.single() else { return };
    let any = q.iter().any(|w| !w.shut);
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, any) else { return };
    for w in q.iter().filter(|w| !w.shut && w.of.is_some()) {
        let c = w.home + w.look * 1.8;
        for y in -3..=3 {
            for x in -3..=3 {
                let d = Vec2::new(x as f32, y as f32);
                let r = d.length();
                if r > 2.6 {
                    continue;
                }
                let p = (c + d).floor().as_ivec2();
                // (Bright on you, dull looking about.)
                let lit = if w.sees.is_some() { 1.0 } else { 0.6 };
                let col = if r < 1.1 { [12, 4, 8, 255] } else { [(240.0 * lit) as u8, (44.0 * lit) as u8, (62.0 * lit) as u8, 255] };
                px.put(p.x, p.y, col);
            }
        }
    }
}
