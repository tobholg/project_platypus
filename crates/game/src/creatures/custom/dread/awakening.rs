//! Visual effects for the Empty Crown after the seal breaks.
use super::*;
use crate::creatures::body::animation::{Animator, CreatureEyes};
use crate::magic::runes::Emitter;

#[derive(Component, Default)]
pub(super) struct Awakening {
    age: f32,
    next_puff: f32,
    next_ember: f32,
    smoke: Vec<Puff>,
}

struct Puff {
    at: Vec2,
    drift: Vec2,
    age: f32,
    life: f32,
    phase: f32,
}

static EMBER: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 0.,
    life: (0.45, 0.95),
    colors: vec![(208, 170, 255), (140, 81, 208), (47, 25, 73)],
    speed: 21.,
    spread: 0.65,
    gravity: -22.,
    drag: 1.2,
    size: 1.,
    jitter: 3.,
    glow: true,
});

impl Awakening {
    // Leave a thin, widening trail in world space when the head moves.
    // Paint it behind the hood so the eyes and metal always read cleanly.
    pub(super) fn draw(&self, px: &mut crate::canvas::Pixels) {
        for puff in &self.smoke {
            let u = puff.age / puff.life;
            let radius = 1.5 + 3.5 * u;
            let edge = radius.ceil() as i32;
            let center = puff.at.floor().as_ivec2();
            for y in -edge..=edge {
                for x in -edge..=edge {
                    let r2 = (x * x + y * y) as f32 / (radius * radius);
                    if r2 < 1. {
                        px.over(
                            center.x + x,
                            center.y + y,
                            [4, 3, 10],
                            0.36 * (1. - r2) * (1. - u),
                        );
                    }
                }
            }
        }
    }

    fn breathe(&mut self, at: Vec2, facing: f32, carry: Vec2, sparks: &mut crate::vfx::Sparks) {
        let t = self.age;
        self.smoke.retain_mut(|p| {
            p.age += DT;
            p.drift *= 1. - DT * 2.;
            let curl = (p.phase + p.age * 6.).sin();
            p.at += (p.drift + Vec2::new(9. * curl, 17. + 10. * p.age)) * DT;
            p.age < p.life
        });
        if t < 0.38 {
            return;
        }
        if t >= self.next_puff {
            let breath = (t * 3.7).sin();
            self.next_puff = t + 0.052 + 0.026 * breath;
            self.smoke.push(Puff {
                at,
                drift: Vec2::new(facing * (32. + 10. * breath), -13.) + carry * 0.25,
                age: 0.,
                life: 1.1 + 0.25 * breath,
                phase: t * 4.3,
            });
        }
        if t >= self.next_ember {
            self.next_ember = t + 0.62 + 0.26 * (5.9 * t).sin();
            sparks.emit(
                &EMBER,
                1,
                at + Vec2::X * facing * 5.,
                Vec2::new(facing, 0.7),
                carry * 0.2,
            );
        }
    }
}

#[allow(clippy::type_complexity)]
pub(super) fn tick(
    mut q: Query<(
        &Dread,
        &Kinematics,
        &Animator,
        &Children,
        &mut Drapes,
        &mut Awakening,
    )>,
    mut eyes: Query<&mut Sprite, With<CreatureEyes>>,
    mut sparks: ResMut<crate::vfx::Sparks>,
) {
    for (knight, k, anim, children, mut drapes, mut wake) in &mut q {
        if knight.hollow {
            wake.age += DT;
        } else if wake.age > 0. {
            *wake = Awakening::default();
        } else {
            continue;
        }
        let t = wake.age;
        let strength = ((t - 0.32) / 0.65).clamp(0., 1.);
        // Warm the existing two emissive eye pixels as the crown opens.
        for child in children.iter() {
            if let Ok(mut eye) = eyes.get_mut(child) {
                eye.color = Color::linear_rgb(1., 1. + 1.45 * strength, 1. + 0.5 * strength);
            }
        }
        // The hem lifts in slow waves independently of the attack clips.
        for veil in &mut drapes.0 {
            if veil.anchor == Some("mantle") {
                veil.lift = strength * (0.61 + 0.19 * (t * 2.7).sin() + 0.08 * (t * 4.6).sin());
            }
        }
        if let Some(at) = super::super::frame_anchor(anim, k, "cowl", "") {
            wake.breathe(at, k.loco.facing, k.body.vel, &mut sparks);
        }
    }
}
