//! Pupils: an elder watcher's (`watcher.rs`: `pupils`), let loose once it's
//! hurt. The two of them circle you, across from each other, and take turns
//! to shoot a slow bolt (`eyefire.rs`): strike it and it goes back at the
//! one that shot it. They come low enough on their round to be struck by
//! hand. One gone, the elder flinches.
//!
//! The elder blinded, they're shut, and drift; dead, they burst.

use bevy::prelude::*;
use serde::Deserialize;

use super::eyefire::EyeShots;
use super::watcher::{Watcher, clear, ground};
use super::{CustomCreature, CustomSet};
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprites};
use crate::creatures::body::animation::Animator;
use crate::creatures::{Health, Kinematics, Team};
use crate::world::{ChunkLoader, SimWorld};

#[derive(Component, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Pupil {
    /// Whose it is.
    #[serde(skip)]
    pub of: Option<Entity>,
    /// Where it is on its round (rad); till it shoots (s).
    #[serde(skip)]
    round: f32,
    #[serde(skip)]
    wait: f32,
    #[serde(skip)]
    look: Vec2,
    #[serde(skip)]
    shut: bool,
}

impl Pupil {
    /// One of `of`'s, the `i`th of `many`.
    pub fn new(of: Entity, i: usize, many: usize) -> Self {
        let share = i as f32 / many.max(1) as f32;
        Pupil { of: Some(of), round: share * std::f32::consts::TAU, wait: FIRST + share * EVERY, look: Vec2::NEG_Y, shut: false }
    }
}

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
/// Its round about you: this far across and up (cells, half), its middle
/// this far over you; how fast it goes round (rad/s), and at most (cells/s).
const ROUND: (f32, f32) = (64.0, 26.0);
const OVER: f32 = 32.0;
const TURNS: f32 = 0.85;
const PACE: f32 = 130.0;
/// It shoots this often (they're spread over it); its first, this long after
/// it's loose; its tell, this long. Its bite.
const EVERY: f32 = 2.8;
const FIRST: f32 = 1.4;
const TELL: f32 = 0.5;
const HURTS: f32 = 9.0;
/// Never this near the ground (cells).
const LOW: f32 = 7.0;
/// It hunts this far off its elder.
const LEASH: f32 = 380.0;

impl CustomCreature for Pupil {
    const NAME: &'static str = "pupil";

    fn build(app: &mut App) {
        app.init_resource::<PupilCanvas>().add_systems(FixedUpdate, circle.in_set(CustomSet::Think).before(super::watcher::think)).add_systems(Update, draw);
    }
}

#[allow(clippy::type_complexity)]
fn circle(
    sim: Res<SimWorld>,
    mut shots: ResMut<EyeShots>,
    mut q: Query<(Entity, &mut Pupil, &mut Kinematics, &mut Health, &mut Animator)>,
    elders: Query<(&Watcher, &Kinematics), Without<Pupil>>,
    hunted: Query<(&Kinematics, &Team), Without<Pupil>>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
) {
    for (e, mut o, mut k, mut h, mut anim) in &mut q {
        // (Its elder gone, it's done.)
        let Some((elder, ek)) = o.of.and_then(|e| elders.get(e).ok()) else {
            h.hp = 0.0;
            continue;
        };
        let (at, home) = (k.body.pos, ek.body.pos);
        o.shut = elder.sightless();
        o.round += TURNS * DT;
        let prey = hunted.iter().filter(|(tk, t)| t.hunted() && tk.body.pos.distance(home) < LEASH).min_by(|a, b| a.1.off(a.0.body.pos.distance(at)).total_cmp(&b.1.off(b.0.body.pos.distance(at)))).map(|(tk, _)| tk.body.pos);
        // Round who it's after; else (or shut) by its elder.
        let turn = Vec2::from_angle(o.round);
        let middle = prey.filter(|_| !o.shut).map_or(home, |p| p + Vec2::Y * OVER);
        let mut want = middle + turn * Vec2::from(ROUND);
        if let Some(g) = ground(&sim, want.max(Vec2::new(f32::MIN, at.y)), 60) {
            want.y = want.y.max(g + LOW);
        }
        let sees = prey.filter(|p| !o.shut && clear(&sim, at, *p));
        let go = ((want - at) * 3.5).clamp_length_max(PACE);
        k.body.vel = k.body.vel.lerp(go, 1.0 - (-DT * 7.0f32).exp());
        if let Some(p) = sees {
            o.look = o.look.lerp((p - at).normalize_or(o.look), 1.0 - (-DT * 10.0f32).exp()).normalize_or(Vec2::NEG_Y);
        }
        // Its turn: its iris narrows (the tell), and it shoots.
        // (Not seeing them, it holds its shot.)
        if sees.is_some() || o.wait > TELL {
            o.wait -= DT;
        }
        if o.wait <= 0.0 {
            o.wait = EVERY;
            shots.bolt(e, at + o.look * 5.0, o.look, HURTS);
            k.body.vel -= o.look * 70.0;
            sounds.write(crate::sound::PlaySound::at("spit", at).pitch(1.4).volume(0.8));
        }
        let clip = if o.shut { "shut" } else { "idle" };
        if anim.force.as_deref() != Some(clip) {
            anim.play(clip);
        }
    }
}

/// Its iris, over the dark.
#[derive(Resource)]
pub struct PupilCanvas(Canvas);

impl Default for PupilCanvas {
    fn default() -> Self {
        PupilCanvas(Canvas::new("Pupils", 15.5))
    }
}

fn draw(mut commands: Commands, mut canvas: ResMut<PupilCanvas>, mut images: ResMut<Assets<Image>>, camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>, q: Query<(&Pupil, &Kinematics)>, mut sprites: CanvasSprites) {
    let Ok((cam, loader)) = camera.single() else { return };
    let any = q.iter().any(|(o, _)| !o.shut);
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, any) else { return };
    for (o, k) in q.iter().filter(|(o, _)| !o.shut && o.of.is_some()) {
        // (About to shoot: its iris swells and brightens, its slit thins.)
        let tell = (1.0 - o.wait / TELL).clamp(0.0, 1.0);
        let (c, wide) = (k.body.pos + o.look * 1.8, 2.6 + 1.2 * tell);
        for y in -4..=4 {
            for x in -4..=4 {
                let d = Vec2::new(x as f32, y as f32);
                if d.length() > wide {
                    continue;
                }
                let p = (c + d).floor().as_ivec2();
                let hot = |a: f32, b: f32| (a + (b - a) * tell) as u8;
                let slit = x == 0 && d.length() < 2.2 || tell < 0.3 && d.length() < 1.1;
                px.put(p.x, p.y, if slit { [12, 4, 8, 255] } else { [hot(220.0, 255.0), hot(44.0, 190.0), hot(62.0, 170.0), 255] });
            }
        }
    }
}
