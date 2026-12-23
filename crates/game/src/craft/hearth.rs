//! Campfire animation and the traveller's optional idle pose. Sitting is
//! cosmetic. Healing, collision and control stay with their normal systems.
use super::*;
use crate::creatures::{
    Controls, Health,
    body::animation::{Aiming, Animator, animate},
};

const WAIT: f32 = 6.;
const LOWER: f32 = 0.55;
const FRAMES: usize = 56;
#[derive(Resource)]
struct Flames(Vec<Handle<Image>>);
#[derive(Component)]
struct Tongues;
#[derive(Component, Default)]
pub(super) struct Campfire {
    phase: usize,
    embers: f32,
}

pub(super) fn install(app: &mut App) {
    app.add_systems(Startup, frames)
        .add_systems(Update, (burn, sit.before(animate)));
}

pub(super) fn attach(e: &mut EntityCommands) {
    e.insert(Campfire {
        phase: e.id().to_bits() as usize % FRAMES,
        ..default()
    });
    // The same 32 x 16 hearth fits old placements. The fire can rise
    // beyond its collision and placement bounds, like a torch flame.
    e.with_child((
        Tongues,
        Sprite::default(),
        Transform::from_xyz(0., 14., 0.03),
    ));
}

fn frames(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut strip = Vec::with_capacity(FRAMES);
    for n in 0..FRAMES {
        let t = std::f32::consts::TAU * n as f32 / FRAMES as f32;
        let mut data = vec![0; 32 * 32 * 4];
        // Three offset plumes with hot cores and twisting, torn tips.
        for y in 0..30 {
            let h = y as f32;
            for x in 0..32 {
                let u = x as f32 - 15.5;
                let mut heat = 0f32;
                for (root, base, wide, phase) in
                    [(-5., 13., 4.5, 1.), (0., 20., 5.2, 3.), (5., 11., 3.6, 5.)]
                {
                    let high = base + 3. * (t * 3. + phase).sin() + 2.1 * (t * 5. - phase).cos();
                    let a = h / high;
                    let wind = (h * 0.35 - 3. * t + phase).sin() * a * 2.7
                        + (t * 2. - h * 0.19).cos() * a * 1.8;
                    let d = (u - root * (1. - a * 0.58) - wind).abs();
                    let edge = (h * 0.92 - 6. * t + u * 0.68).sin() * 0.47;
                    heat = heat.max(1. - a - (d + edge) / wide);
                }
                let col = if heat > 0.67 {
                    [255, 250, 196, 255]
                } else if heat > 0.46 {
                    [255, 219, 104, 255]
                } else if heat > 0.24 {
                    [255, 150, 43, 255]
                } else if heat > 0.10 {
                    [249, 80, 20, 245]
                } else if heat > 0.01 {
                    [207, 47, 12, 185]
                } else {
                    continue;
                };
                let i = ((31 - y) * 32 + x) * 4;
                data[i..i + 4].copy_from_slice(&col);
            }
        }
        strip.push(images.add(Image::new(
            Extent3d {
                width: 32,
                height: 32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        )));
    }
    commands.insert_resource(Flames(strip));
}

fn burn(
    time: Res<Time>,
    strip: Res<Flames>,
    settings: Res<crate::light::LightSettings>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut hearths: Query<(&Kinematics, &Children, &mut Campfire)>,
    mut tongues: Query<&mut Sprite, With<Tongues>>,
    camera: Single<&Transform, With<crate::camera::MainCamera>>,
) {
    let mut ember = settings.fire.embers.clone();
    ember.speed = 57.;
    ember.life = (0.72, 1.85);
    ember.spread = 0.46;
    ember.gravity = -27.;
    ember.drag = 1.2;
    for (k, children, mut hearth) in &mut hearths {
        if k.body.pos.distance_squared(camera.translation.truncate()) > 1600. * 1600. {
            continue;
        }
        let n = ((time.elapsed_secs() * 26.) as usize + hearth.phase) % FRAMES;
        for child in children.iter() {
            if let Ok(mut sprite) = tongues.get_mut(child) {
                if sprite.image != strip.0[n] {
                    sprite.image = strip.0[n].clone();
                }
            }
        }
        let beat = (n as f32 * std::f32::consts::TAU / FRAMES as f32 * 3.).cos();
        hearth.embers += (8. + 7. * beat) * time.delta_secs();
        let count = hearth.embers.floor() as usize;
        hearth.embers -= count as f32;
        if count > 0 {
            sparks.emit_behind(
                &ember,
                count,
                k.body.pos + Vec2::new(beat * 5., 3.),
                Vec2::Y,
                Vec2::new(5., 3.),
            );
        }
    }
}

#[derive(Default)]
struct Still {
    near: Option<Entity>,
    elapsed: f32,
}
impl Still {
    fn advance(&mut self, near: Option<Entity>, quiet: bool, dt: f32) -> Option<&'static str> {
        if !quiet || near.is_none() || self.near != near {
            self.elapsed = 0.;
        }
        self.near = near;
        if quiet && near.is_some() {
            self.elapsed += dt;
        }
        if self.elapsed >= WAIT + LOWER {
            Some("fireside")
        } else if self.elapsed >= WAIT {
            Some("sit_down")
        } else {
            None
        }
    }
}
fn sit(
    time: Res<Time<Virtual>>,
    mouse: Res<ButtonInput<MouseButton>>,
    dying: Res<crate::death::Dying>,
    sim: Res<crate::world::SimWorld>,
    hearths: Query<(Entity, &Kinematics), With<Campfire>>,
    mut player: Query<
        (
            &Kinematics,
            &Controls,
            &Health,
            &mut Animator,
            Option<&Aiming>,
        ),
        With<LocalPlayer>,
    >,
    mut last: Local<Still>,
) {
    let Ok((k, intent, hp, mut anim, aim)) = player.single_mut() else {
        *last = Still::default();
        return;
    };
    if time.is_paused() {
        return;
    }
    let input = &intent.0;
    let quiet = k.loco.grounded()
        && !k.loco.crouching
        && k.loco.contacts.submerged < 0.2
        && k.body.vel.length_squared() < 1.
        && hp.hp > 0.
        && hp.felt == 0
        // Regeneration can consume the hit flags in the fixed tick.
        && hp.hearts.as_ref().is_none_or(|h| h.invuln <= 0. && (h.crack <= 0. || h.crack_calm >= 0.1))
        && dying.0.is_none()
        && input.move_x == 0.
        && input.move_y == 0.
        && !input.jump
        && !input.dash
        && !input.hook
        && !input.crouch
        && !mouse.any_pressed([MouseButton::Left, MouseButton::Right])
        && aim.is_none_or(|a| a.left <= 0.)
        && anim.force.is_none();
    let fire = hearths
        .iter()
        .filter(|(_, f)| {
            quiet
                && f.body.pos.distance_squared(k.body.pos) < REST_REACH * REST_REACH
                && ((f.body.pos.y - f.body.half.y) - (k.body.pos.y - k.body.half.y)).abs() <= 9.
                && crate::creatures::moves::unwalled(&sim, k.body.pos, f.body.pos)
        })
        .min_by_key(|(_, f)| f.body.pos.distance_squared(k.body.pos) as i32);
    let pose = last.advance(fire.map(|(e, _)| e), quiet, time.delta_secs());
    anim.by_fire = pose
        .zip(fire)
        .map(|(clip, (_, f))| (clip, if f.body.pos.x < k.body.pos.x { -1. } else { 1. }));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rest_takes_six_seconds_and_interrupts_immediately() {
        let mut idle = Still::default();
        let fire = Some(Entity::PLACEHOLDER);
        assert_eq!(idle.advance(fire, true, 5.99), None);
        assert_eq!(idle.advance(fire, true, 0.02), Some("sit_down"));
        assert_eq!(idle.advance(fire, true, 0.6), Some("fireside"));
        assert_eq!(idle.advance(fire, false, 0.01), None);
        assert_eq!(idle.advance(fire, true, 5.), None);
        assert_eq!(idle.advance(None, true, 2.), None);
        assert_eq!(idle.advance(fire, true, 1.), None);
    }
}
