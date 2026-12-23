//! Stalking (`CreatureDef::stalk`: the skeletons). Hunting what it can walk
//! straight to, it comes on slowly, dragging its blade; near, or tired of
//! waiting, or struck, it stops dead and rattles, its jaw dropped (the
//! tell: nothing hurts yet); then it runs at you, faster than it ever goes
//! otherwise, till it's struck a blow or two. You got well away from it: it
//! stalks again. Where it has a way to find (a climb, a gap), it goes at
//! its own run: its jumps are planned at that.

use bevy::prelude::*;
use serde::Deserialize;

use super::body::animation::Animator;
use super::brain::hunter::HunterMind;
use super::brain::senses::Alert;
use super::{Dormant, Health, Kinematics, Stable};

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
/// The clip of its tell.
pub const RATTLE: &str = "rattle";
/// Its blow struck, it runs on this long; out of sight or well off this
/// long, it's back to stalking.
const RUN_ON: f32 = 0.3;
const LOST: f32 = 1.0;
/// You're out of its blade's reach past the second (cells), in it again
/// under the first.
const AWAY: (f32, f32) = (52.0, 75.0);
/// Shoved faster than this (cells/s) in its tell: the tell's over.
const SHOVED: f32 = 60.0;

#[derive(Clone, Debug, Deserialize)]
pub struct StalkDef {
    /// How fast it stalks, and how fast it runs at you after (× its run).
    pub pace: f32,
    pub rush: f32,
    /// It breaks into its run this near you (cells, each time a fifth more
    /// or less), or after this long stalking (seconds, from .. to).
    pub from: f32,
    pub patience: (f32, f32),
    /// How long it stands and rattles first, and the sound.
    pub rattle: f32,
    #[serde(default)]
    pub sound: Option<String>,
    /// It runs at you this long at most; you this far off, it stalks again.
    pub run: f32,
    pub lose: f32,
    /// Its blade dragged behind it, stalking and running: its angle
    /// (degrees; -180 straight back), and how far behind its middle its
    /// point scrapes (cells).
    #[serde(default)]
    pub drag: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Doing {
    /// Not after anyone.
    #[default]
    Idle,
    Stalk,
    Rattle,
    Rush,
    /// Up close: as any hunter.
    Fight,
}

#[derive(Component, Default)]
pub struct Stalk {
    doing: Doing,
    t: f32,
    /// This time's: how near, how long.
    from: f32,
    patience: f32,
    /// Seconds since it could see you near enough; its health last tick;
    /// how many times it's stalked (its rolls).
    lost: f32,
    hp: f32,
    times: u64,
    /// You out of its blade's reach.
    away: bool,
}

impl Stalk {
    fn go(&mut self, doing: Doing) {
        self.doing = doing;
        self.t = 0.0;
        self.lost = 0.0;
    }

    /// Its blade dragged behind it now.
    pub fn drags(&self) -> bool {
        matches!(self.doing, Doing::Stalk | Doing::Rattle | Doing::Rush) || self.doing == Doing::Fight && self.away
    }
}

type Stalking<'a> = (Entity, &'a mut Animator, &'a mut Kinematics, &'a mut HunterMind, &'a Health, Option<&'a mut Stalk>, Option<&'a Alert>, Option<&'a Stable>, Has<crate::combat::Swing>);

pub fn stalk(mut commands: Commands, mut q: Query<Stalking, Without<Dormant>>, bodies: Query<&Kinematics, Without<HunterMind>>, mut sounds: MessageWriter<crate::sound::PlaySound>) {
    // (Where everyone is: what one hunts may be a creature as well.)
    let at: std::collections::HashMap<Entity, Vec2> = q.iter().map(|(e, _, k, ..)| (e, k.body.pos)).collect();
    for (e, mut anim, mut k, mut mind, health, stalk, alert, stable, swinging) in &mut q {
        let Some(def) = anim.def.stalk.clone() else { continue };
        let Some(mut s) = stalk else {
            commands.entity(e).insert(Stalk { hp: health.hp, ..default() });
            continue;
        };
        let n = stable.map_or(e.to_bits(), |s| s.0);
        let roll = |salt: u64| (platypus_sim::rng::hash(&[n, salt]) % 1000) as f32 / 1000.0;
        let hurt = health.hp < s.hp - 0.01;
        s.hp = health.hp;
        s.t += DT;
        let quarry = alert.filter(|a| a.engaged()).and_then(|a| a.target).and_then(|t| at.get(&t).copied().or_else(|| bodies.get(t).ok().map(|b| b.body.pos)));
        let off = quarry.map(|t| t - k.body.pos);
        let grounded = k.loco.grounded();
        s.away = off.is_none_or(|d| d.length() > if s.away { AWAY.0 } else { AWAY.1 });
        if off.is_none_or(|d| d.length() > def.lose) {
            s.lost += DT;
        } else {
            s.lost = 0.0;
        }
        if s.doing != Doing::Idle && s.doing != Doing::Stalk && s.lost > LOST {
            s.go(Doing::Idle);
        }
        match s.doing {
            Doing::Idle => {
                if off.is_some() {
                    s.times += 1;
                    let times = s.times;
                    s.from = def.from * (0.8 + 0.4 * roll(times * 2));
                    s.patience = def.patience.0 + (def.patience.1 - def.patience.0) * roll(times * 2 + 1);
                    s.go(Doing::Stalk);
                }
            }
            Doing::Stalk => {
                if off.is_none() && s.lost > LOST {
                    s.go(Doing::Idle);
                } else if let Some(d) = off
                    && grounded
                    && !swinging
                    && mind.straight()
                    && (d.length() < s.from || s.t > s.patience || hurt)
                {
                    if let Some(sound) = &def.sound {
                        sounds.write(crate::sound::PlaySound::at(sound.clone(), k.body.pos));
                    }
                    s.go(Doing::Rattle);
                } else if swinging {
                    s.go(Doing::Fight);
                }
            }
            Doing::Rattle => {
                // (Struck or shoved out of it: at you, no more waiting.)
                if s.t >= def.rattle || hurt || !grounded || k.body.vel.x.abs() > SHOVED && s.t > 0.1 {
                    s.go(Doing::Rush);
                }
            }
            Doing::Rush => {
                if swinging && s.t < def.run - RUN_ON {
                    s.t = def.run - RUN_ON;
                }
                if s.t >= def.run {
                    s.go(Doing::Fight);
                }
            }
            Doing::Fight => {}
        }
        if s.t == 0.0 {
            debug!("stalk: {e:?} {:?}, {:.0} off", s.doing, off.map_or(-1.0, |d| d.length()));
        }
        // Its tell: rooted, facing you.
        let rattling = s.doing == Doing::Rattle;
        if rattling {
            let k = &mut *k;
            let vel = Vec2::new(k.body.vel.x * 0.7, k.body.vel.y);
            k.loco.knock(&mut k.body, vel, DT * 2.0);
            if let Some(d) = off.filter(|d| d.x.abs() > 0.5) {
                k.loco.facing = d.x.signum();
            }
            if anim.force.as_deref() != Some(RATTLE) {
                anim.play(RATTLE);
            }
        } else if anim.force.as_deref() == Some(RATTLE) {
            anim.force = None;
        }
        let gait = match s.doing {
            Doing::Stalk if grounded && mind.straight() => def.pace,
            Doing::Rush => def.rush,
            _ => 1.0,
        };
        if mind.gait != gait {
            mind.gait = gait;
        }
    }
}
