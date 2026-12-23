//! Turning to stone: under a gaze (a watcher's: `Gazed`, each tick it
//! rests on them) a body grows heavy, slower and slower, then is stone a
//! moment: it can't move, and falls like a rock. Out of the gaze it
//! passes off. The player cracks out sooner by struggling (each press of
//! jump or dash, each turn of the keys), and a blow shatters it off them;
//! after, no gaze takes hold a while. Anything else is stone as long as
//! the gaze gives it, and the fall hurts it.

use bevy::prelude::*;

use crate::creatures::player::LocalPlayer;
use crate::creatures::{Controls, Harm, Kinematics};

/// A gaze rests on it this tick: how much heavier it grows (a share of
/// stone a second), and how long it would be stone (s).
#[derive(Message, Clone, Copy, Debug)]
pub struct Gazed {
    pub who: Entity,
    pub much: f32,
    pub secs: f32,
}

/// Growing heavy, or stone.
#[derive(Component, Default, Debug)]
pub struct Stony {
    /// How near stone it is (0..1).
    pub load: f32,
    /// Stone for this long more (s).
    pub left: f32,
    /// No gaze takes hold this long yet (s).
    safe: f32,
    last: (bool, bool, f32),
}

impl Stony {
    pub fn stone(&self) -> bool {
        self.left > 0.0
    }

    /// How fast it still goes.
    pub fn speed(&self) -> f32 {
        1.0 - HEAVY * self.load
    }
}

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
/// All but stone, this much slower.
const HEAVY: f32 = 0.6;
/// Out of the gaze it passes off this fast (a share a second).
const EASES: f32 = 0.55;
/// Stone no more, no gaze takes hold for this long (s).
const SAFE: f32 = 2.5;
/// A press cracks this much off (s).
const CRACK: f32 = 0.16;
/// Fallen faster than this (cells/s) as stone, it's hurt, this much of it.
const FALL: (f32, f32) = (90.0, 0.09);

fn dust(count: f32, speed: f32) -> crate::magic::runes::Emitter {
    crate::magic::runes::Emitter {
        count,
        life: (0.25, 0.7),
        colors: vec![(168, 166, 160), (122, 120, 118), (84, 82, 84)],
        speed,
        spread: 1.6,
        gravity: 360.0,
        drag: 1.2,
        size: 1.2,
        jitter: 5.0,
        glow: false,
    }
}

type Heavy<'a> = (Entity, &'a mut Stony, &'a mut Kinematics, &'a Controls, Has<LocalPlayer>);

pub(crate) fn harden(
    mut commands: Commands,
    mut gazed: MessageReader<Gazed>,
    mut hits: ParamSet<(MessageReader<crate::combat::Hit>, MessageWriter<crate::combat::Hit>)>,
    mut q: Query<Heavy, Without<crate::death::SleepingHealth>>,
    there: Query<(), (With<Kinematics>, Without<crate::death::SleepingHealth>)>,
    (mut sounds, mut sparks): (MessageWriter<crate::sound::PlaySound>, ResMut<crate::vfx::Sparks>),
) {
    let gazed: Vec<Gazed> = gazed.read().copied().collect();
    let struck: Vec<Entity> = hits.p0().read().filter(|h| h.damage > 0.0).map(|h| h.target).collect();
    for g in &gazed {
        if !q.contains(g.who) && there.contains(g.who) {
            commands.entity(g.who).insert(Stony::default());
        }
    }
    for (e, mut s, mut k, c, player) in &mut q {
        let at = k.body.pos;
        // Struggling.
        let x = if c.0.move_x.abs() > 0.3 { c.0.move_x.signum() } else { s.last.2 };
        let pressed = (c.0.jump && !s.last.0) as u8 + (c.0.dash && !s.last.1) as u8 + (x != s.last.2) as u8;
        s.last = (c.0.jump, c.0.dash, x);
        if s.stone() {
            if player && pressed > 0 {
                s.left -= CRACK * pressed as f32;
                sounds.write(crate::sound::PlaySound::at("mine_stone", at).pitch(0.8).volume(0.5));
                sparks.emit(&dust(4.0, 50.0), 4, at, Vec2::Y, Vec2::ZERO);
            }
            if player && struck.contains(&e) {
                s.left = 0.0;
            }
            s.left -= DT;
            let k = &mut *k;
            let impact = k.loco.contacts.impact;
            if impact > FALL.0 {
                sounds.write(crate::sound::PlaySound::at("slam", at).pitch(1.2).volume(0.8));
                sparks.emit(&dust(16.0, 90.0), 16, at - Vec2::Y * k.body.half.y, Vec2::Y, Vec2::ZERO);
                if !player {
                    hits.p1().write(crate::combat::Hit { by: None, target: e, damage: impact * FALL.1, harm: Harm::Blunt, knock: Vec2::ZERO, stun: 0.0, at: at - Vec2::Y * k.body.half.y, dir: Vec2::Y, weight: 1.0, crit: false });
                }
            }
            if s.left <= 0.0 {
                *s = Stony { safe: SAFE, last: s.last, ..default() };
                sounds.write(crate::sound::PlaySound::at("break", at).pitch(1.2));
                sparks.emit(&dust(26.0, 110.0), 26, at, Vec2::Y, Vec2::ZERO);
                continue;
            }
            // (It only falls.)
            let vel = Vec2::new(k.body.vel.x * 0.9, k.body.vel.y);
            k.loco.knock(&mut k.body, vel, 2.0 * DT);
            continue;
        }
        s.safe = (s.safe - DT).max(0.0);
        // (The heaviest gaze on it.)
        let on = gazed.iter().filter(|g| g.who == e).max_by(|a, b| a.much.total_cmp(&b.much)).filter(|_| s.safe <= 0.0);
        let was = s.load;
        match on {
            Some(g) => s.load += g.much * DT,
            None => s.load -= EASES * DT,
        }
        // (Creaking as it takes.)
        if [0.3, 0.65].iter().any(|&n| was < n && s.load >= n) {
            sounds.write(crate::sound::PlaySound::at("mine_stone", at).pitch(0.55).volume(0.7));
            sparks.emit(&dust(6.0, 40.0), 6, at, Vec2::Y, Vec2::ZERO);
        }
        if let Some(g) = on.filter(|_| s.load >= 1.0) {
            s.load = 1.0;
            s.left = g.secs;
            sounds.write(crate::sound::PlaySound::at("stone_shift", at).pitch(1.5).volume(1.0));
            sounds.write(crate::sound::PlaySound::at("clank", at).pitch(0.7).volume(0.7));
            sparks.emit(&dust(14.0, 60.0), 14, at, Vec2::Y, Vec2::ZERO);
        } else if s.load <= 0.0 {
            s.load = 0.0;
            if s.safe <= 0.0 {
                commands.entity(e).remove::<Stony>();
            }
        }
    }
}
