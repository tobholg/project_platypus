//! Mr. Pell, the cook. His moves are in `moves.ron` (the chop, the fat, the
//! coals); here's what's his own:
//!
//! - **His charge.** He throws his head back and bellows, the knife ground
//!   along the flags behind him; then he runs the length of the kitchen,
//!   hacking, at nothing, at everything: whatever stands about goes to
//!   pieces. He doesn't turn, and nothing stops him, till there's a wall:
//!   the knife goes in it, and he has to get it out again. Under half his
//!   health he has it out at once and comes back, the once.
//!   Jump him, get up on something, dash through him; or parry a hack, and
//!   he's stopped, and open.
//! - **The pot.** Half done with, he kicks it over, and lights it.

use bevy::prelude::*;
use platypus_sim::{CellPos, WorldEdit};
use serde::Deserialize;

use super::{DT, Me, clear, hold, toward};
use crate::combat::{Hit, Invulnerable, LiveBlade, LiveBlades, Stamina, Sturdy, Touch};
use crate::creatures::body::animation::Animator;
use crate::creatures::brain::senses::Alert;
use crate::creatures::custom::{CustomCreature, CustomSet};
use crate::creatures::moves::{Moves, Occupied};
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Controls, Harm, Health, Kinematics};
use crate::gear::shield::{Guard, RIPOSTE_WINDOW};
use crate::magic::runes::Emitter;
use crate::sound::PlaySound;
use crate::vfx::Sparks;
use crate::world::SimWorld;

/// His bellow (s): its last part, he's crouched to it.
pub const BELLOW: f32 = 0.85;
/// He comes at this (cells/s), up to it over so long (s); as far as this at
/// most (cells), if there's no wall.
const PACE: f32 = 345.0;
const GETS_GOING: f32 = 0.12;
const LONGEST: f32 = 440.0;
/// A hack every so often (s: one turn of his "frenzy"); a blow; as far in
/// front of him, as far up from his feet (cells).
pub const HACK: f32 = 0.24;
const HURTS: f32 = 26.0;
const AHEAD: f32 = 27.0;
const UP: f32 = 46.0;
/// The knife in the wall so long (s); wrenched out, when he's coming back;
/// parried, he reels.
pub const STUCK: f32 = 1.4;
pub const WRENCH: f32 = 0.5;
const REELS: f32 = 1.5;
/// He does it at you this far off (cells); this often (s), under half his
/// health; not for so long when you've just met.
const RANGE: (f32, f32) = (74.0, 380.0);
const EVERY: (f32, f32) = (7.0, 5.0);
const FIRST: f32 = 3.0;

/// The fat runs this far either way (cells), and catches this long after (s).
const SPILL: i32 = 84;
const CATCHES: f32 = 1.5;

static GRIT: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 1.0, life: (0.1, 0.32), colors: vec![(255, 236, 190), (250, 170, 80), (190, 92, 40)], speed: 120.0, spread: 0.9, gravity: 260.0, drag: 1.4, size: 1.0, jitter: 1.0, glow: true });
static SMEAR: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 1.0, life: (0.05, 0.12), colors: vec![(190, 184, 176), (138, 130, 124), (92, 84, 82)], speed: 3.0, spread: 3.1, gravity: 0.0, drag: 1.0, size: 1.5, jitter: 0.6, glow: false });
static DUST: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter { count: 1.0, life: (0.25, 0.7), colors: vec![(168, 156, 140), (128, 116, 104), (88, 78, 72)], speed: 44.0, spread: 0.9, gravity: 60.0, drag: 2.0, size: 2.0, jitter: 3.0, glow: false });

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Act {
    /// At his own work (`moves.ron`).
    #[default]
    No,
    Bellow,
    Run,
    Stuck,
    /// Having it out again, to come back.
    Wrench,
    Reel,
}

#[derive(Component, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Cook {
    /// Since he kicked the pot over (s).
    #[serde(skip)]
    tipped: Option<f32>,
    #[serde(skip)]
    pub act: Act,
    /// So long at it (s); which way; where he started.
    #[serde(skip)]
    t: f32,
    #[serde(skip)]
    dir: f32,
    #[serde(skip)]
    from: f32,
    /// He's struck you, this run; he can come back yet.
    #[serde(skip)]
    struck: bool,
    #[serde(skip)]
    again: bool,
    /// Till he may (s); he's seen you at all.
    #[serde(skip)]
    wait: f32,
    #[serde(skip)]
    met: bool,
    /// Where his knife is, hacking.
    #[serde(skip)]
    knife: Option<(Vec2, Vec2)>,
}

impl Cook {
    fn enter(&mut self, act: Act) {
        info!("cook: {act:?}");
        self.act = act;
        self.t = 0.0;
        self.knife = None;
    }
}

impl CustomCreature for Cook {
    const NAME: &'static str = "cook";
    fn build(app: &mut App) {
        app.add_systems(FixedUpdate, (pot, charge).chain().in_set(CustomSet::Think));
    }
}

/// The hand's place on its way round, `turn` into a hack (0..1): over his
/// head, down in front of him, back under and up behind.
pub fn round(turn: f32) -> f32 {
    115.0 - 360.0 * turn
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn charge(
    mut commands: Commands,
    sim: Res<SimWorld>,
    mut q: Query<(Entity, &mut Cook, &mut Kinematics, &mut Controls, &mut Animator, &Health, Option<&mut Sturdy>, Option<&Moves>, Option<&Alert>, Option<&mut Touch>), Without<LocalPlayer>>,
    mut player: Me<(Entity, &Kinematics, &Health, Option<&mut Guard>, Option<&mut Stamina>, Option<&Invulnerable>)>,
    mut hits: MessageWriter<Hit>,
    mut sounds: MessageWriter<PlaySound>,
    mut sparks: ResMut<Sparks>,
    mut trauma: ResMut<crate::fx::Trauma>,
) {
    let Ok((who, tk, th, mut guard, mut stamina, safe)) = player.single_mut() else { return };
    for (e, mut cook, mut k, mut c, mut anim, health, sturdy, moves, alert, touch) in &mut q {
        if health.hp <= 0.0 {
            continue;
        }
        let me = k.body.pos;
        let feet = me - Vec2::Y * k.body.half.y;
        let d = tk.body.pos - me;
        let low = health.hp < health.max * 0.5;
        cook.t += DT;
        cook.wait -= DT;
        let t = cook.t;
        if cook.act == Act::No {
            let hunting = alert.is_some_and(|a| a.engaged());
            if hunting && !cook.met {
                cook.met = true;
                cook.wait = FIRST;
            }
            let level = (tk.body.pos.y - tk.body.half.y - feet.y).abs() < 40.0;
            let spilling = cook.tipped.is_some_and(|t| t < CATCHES + 0.1);
            if hunting
                && cook.wait <= 0.0
                && th.hp > 0.0
                && level
                && !spilling
                && (RANGE.0..RANGE.1).contains(&d.x.abs())
                && k.loco.contacts.ground
                && moves.is_none_or(|m| !m.busy())
                && clear(&sim, me, tk.body.pos)
            {
                cook.dir = toward(me.x, tk.body.pos.x);
                cook.again = low;
                cook.enter(Act::Bellow);
                commands.entity(e).try_insert(Occupied);
                sounds.write(PlaySound::at("groan", me).pitch(0.62).volume(2.2));
                sounds.write(PlaySound::at("snarl", me).pitch(0.6).volume(1.8));
            }
            continue;
        }
        // (At it: he's going nowhere but where this takes him, and blows
        // don't stagger him out of it.)
        c.0 = default();
        k.loco.facing = cook.dir;
        let dir = Vec2::X * cook.dir;
        if let Some(mut s) = sturdy.filter(|_| matches!(cook.act, Act::Bellow | Act::Run | Act::Wrench)) {
            s.brace();
        }
        match cook.act {
            Act::No => {}
            Act::Bellow => {
                hold(&mut anim, "bellow");
                k.body.vel.x = 0.0;
                // The knife, ground along the floor behind him.
                let n = (t / DT) as u32;
                if t > 0.3 {
                    let at = feet - dir * (24.0 - 16.0 * (t / BELLOW)) + Vec2::Y;
                    sparks.emit(&GRIT, 2, at, -dir + Vec2::Y * 0.5, Vec2::ZERO);
                    if n.is_multiple_of(9) {
                        sounds.write(PlaySound::at("chain_clink", at).pitch(1.5 + 0.1 * (n % 4) as f32).volume(1.2));
                    }
                }
                trauma.0 = trauma.0.max(0.16);
                if t >= BELLOW {
                    set_off(&mut cook, me);
                    sounds.write(PlaySound::at("groan", me).pitch(0.8).volume(2.0));
                    sparks.emit(&DUST, 14, feet, -dir + Vec2::Y * 0.4, Vec2::ZERO);
                }
            }
            Act::Run => {
                hold(&mut anim, "frenzy");
                // (It's the knife that hurts: a dash goes through him.)
                if let Some(mut t) = touch {
                    t.hold(0.35);
                }
                let gone = (me.x - cook.from).abs();
                let speed = PACE * (t / GETS_GOING).min(1.0);
                let walled = !clear(&sim, me, me + dir * (k.body.half.x + 9.0)) || t > 0.2 && k.body.vel.x.abs() < 60.0;
                k.body.vel.x = cook.dir * speed;
                c.0.move_x = cook.dir;
                let hack = (t / HACK).floor();
                let new = t <= DT || hack != ((t - DT) / HACK).floor();
                if new {
                    sounds.write(PlaySound::at("swing_heavy", me).pitch(0.86 + 0.14 * (hack % 3.0)).volume(1.1));
                }
                let n = (t / DT) as u32;
                if n.is_multiple_of(3) {
                    sparks.emit(&DUST, 2, feet - dir * 6.0, -dir + Vec2::Y * 0.6, Vec2::ZERO);
                }
                if n.is_multiple_of(10) {
                    sounds.write(PlaySound::at("clank", feet).pitch(0.6).volume(1.3));
                    trauma.0 = trauma.0.max(0.2);
                }
                // Every turn of it bites the floor.
                let a = round((t / HACK).fract()).to_radians();
                let hand = feet + Vec2::new(cook.dir * (6.0 + 13.0 * a.cos()), 24.0 + 13.0 * a.sin());
                let point = hand + Vec2::new(cook.dir * a.cos(), a.sin()) * 25.0;
                if point.y < feet.y + 3.0 {
                    sparks.emit(&GRIT, 5, Vec2::new(point.x, feet.y + 1.0), dir + Vec2::Y, Vec2::ZERO);
                }
                // (Its smear: where it's been, this tick.)
                for i in 0..7 {
                    let b = a + (360.0 * DT / HACK * i as f32 / 7.0).to_radians();
                    for r in [17.0, 21.0, 24.5] {
                        sparks.emit(&SMEAR, 1, hand + Vec2::new(cook.dir * b.cos(), b.sin()) * r, dir, Vec2::X * k.body.vel.x * 0.5);
                    }
                }
                cook.knife = Some((hand, point));
                // What's in front of him.
                let reach = (tk.body.pos.x - me.x) * cook.dir;
                let low = tk.body.pos.y - tk.body.half.y - feet.y;
                let high = tk.body.pos.y + tk.body.half.y - feet.y;
                let met = reach > -8.0 - tk.body.half.x && reach < AHEAD + tk.body.half.x && low < UP && high > 2.0;
                let dodges = tk.loco.is_dashing() || safe.is_some_and(|i| i.dodge && i.left > 0.0);
                if met && !dodges && !cook.struck && th.hp > 0.0 {
                    let up = guard.as_mut().filter(|g| g.raised && g.broken <= 0.0 && g.parry > 0.0 && tk.loco.facing * cook.dir < 0.0);
                    if let Some(g) = up {
                        g.riposte = RIPOSTE_WINDOW;
                        g.parry = 0.0;
                        if let Some(s) = &mut stamina {
                            s.cur = (s.cur + 12.0).min(s.max);
                        }
                        let at = tk.body.pos - dir * 8.0 + Vec2::Y * 6.0;
                        sounds.write(PlaySound::at("parry", at));
                        sounds.write(PlaySound::at("groan", me).pitch(1.0).volume(1.6));
                        sparks.emit(&GRIT, 30, at, -dir + Vec2::Y * 0.5, Vec2::ZERO);
                        trauma.0 = (trauma.0 + 0.4).min(1.0);
                        k.body.vel.x = -cook.dir * 120.0;
                        cook.enter(Act::Reel);
                        continue;
                    }
                    cook.struck = true;
                    info!("cook: caught them");
                    let knock = Vec2::new(cook.dir * 190.0, 250.0);
                    hits.write(Hit { by: Some(e), target: who, damage: HURTS, harm: Harm::Slash, knock, stun: 0.35, at: tk.body.pos, dir, weight: 1.5, crit: false });
                }
                if walled {
                    // In up to the handle.
                    k.body.vel.x = 0.0;
                    let at = me + dir * (k.body.half.x + 14.0) + Vec2::Y * 8.0;
                    sounds.write(PlaySound::at("slam", at).volume(1.5));
                    sounds.write(PlaySound::at("clang", at).pitch(0.6).volume(1.8));
                    sparks.emit(&GRIT, 34, at, -dir, Vec2::ZERO);
                    sparks.emit(&DUST, 22, at, -dir, Vec2::ZERO);
                    trauma.0 = (trauma.0 + 0.55).min(1.0);
                    let back = cook.again && d.x * cook.dir < -16.0;
                    cook.enter(if back { Act::Wrench } else { Act::Stuck });
                } else if gone > LONGEST {
                    k.body.vel.x = cook.dir * 90.0;
                    sounds.write(PlaySound::at("clang", feet).pitch(0.7).volume(1.6));
                    sparks.emit(&GRIT, 24, feet + dir * 18.0, -dir + Vec2::Y, Vec2::ZERO);
                    cook.enter(Act::Stuck);
                }
            }
            Act::Stuck => {
                hold(&mut anim, "stuck");
                k.body.vel.x *= 0.8;
                if (t / 0.45) as u32 != ((t - DT) / 0.45) as u32 {
                    sounds.write(PlaySound::at("wood_creak", me).pitch(0.8).volume(1.5));
                    sparks.emit(&GRIT, 5, me + dir * 24.0 + Vec2::Y * 8.0, -dir, Vec2::ZERO);
                }
                if t >= STUCK {
                    done(&mut cook, low, &mut anim, &mut commands, e);
                }
            }
            Act::Wrench => {
                hold(&mut anim, "wrench");
                k.body.vel.x = 0.0;
                if t >= WRENCH {
                    // Round, and back the way he came.
                    cook.again = false;
                    cook.dir = -cook.dir;
                    k.loco.facing = cook.dir;
                    set_off(&mut cook, me);
                    sounds.write(PlaySound::at("clang", me).pitch(0.9).volume(1.4));
                    sounds.write(PlaySound::at("snarl", me).pitch(0.62).volume(2.0));
                    sparks.emit(&GRIT, 16, me - Vec2::X * cook.dir * 22.0, Vec2::X * cook.dir, Vec2::ZERO);
                }
            }
            Act::Reel => {
                hold(&mut anim, "reel");
                k.body.vel.x *= 0.88;
                if t >= REELS {
                    done(&mut cook, low, &mut anim, &mut commands, e);
                }
            }
        }
    }
}

fn set_off(cook: &mut Cook, me: Vec2) {
    cook.enter(Act::Run);
    cook.from = me.x;
    cook.struck = false;
}

fn done(cook: &mut Cook, low: bool, anim: &mut Animator, commands: &mut Commands, e: Entity) {
    cook.enter(Act::No);
    cook.wait = if low { EVERY.1 } else { EVERY.0 };
    anim.force = None;
    commands.entity(e).try_remove::<Occupied>();
}

/// His knife, for what else it meets than you: crates, chairs, chains,
/// arrows (after the blades of the tick are cleared: `combat.rs`).
pub(crate) fn sweep(q: Query<(Entity, &Cook)>, mut blades: ResMut<LiveBlades>) {
    for (who, cook) in &q {
        let Some((hand, point)) = cook.knife else { continue };
        let low = Vec2::new(point.x, hand.y - 16.0);
        let cells = (0..=6).flat_map(|i| [hand.lerp(point, i as f32 / 6.0), hand.lerp(low, i as f32 / 6.0)]).collect();
        blades.0.push(LiveBlade { who, cells, damage: HURTS, knock: 260.0, dir: Vec2::new(cook.dir, 0.4).normalize() });
    }
}

/// Half done with, the pot goes over.
fn pot(mut sim: ResMut<SimWorld>, mut q: Query<(&mut Cook, &Kinematics, &Health)>, mut sounds: MessageWriter<PlaySound>, mut trauma: ResMut<crate::fx::Trauma>) {
    for (mut cook, k, health) in &mut q {
        let feet = CellPos::from_world(k.body.pos.x, k.body.pos.y - k.body.half.y + 3.0);
        let face = k.loco.facing as i32;
        match cook.tipped {
            None if health.hp < health.max * 0.5 && health.hp > 0.0 && k.loco.contacts.ground && cook.act == Act::No => {
                info!("manor: the cook tips the pot");
                cook.tipped = Some(0.0);
                sounds.write(PlaySound::at("strings_break", k.body.pos).pitch(0.6));
                sounds.write(PlaySound::at("groan", k.body.pos).pitch(0.7).volume(1.6));
                trauma.0 = (trauma.0 + 0.3).min(1.0);
            }
            Some(t) if t < CATCHES + 0.1 => {
                let was = t;
                cook.tipped = Some(t + DT);
                // It runs out ahead of him first, then behind.
                let step = |t: f32| (t / 0.05) as i32;
                if step(t + DT) != step(was) && was < 0.95 {
                    let out = (step(t + DT) * SPILL / 19).min(SPILL);
                    if let Some(oil) = sim.world.materials().id("oil") {
                        for (dx, r) in [(out * face, 3), (-out / 2 * face, 2)] {
                            sim.world.apply_edit(&WorldEdit::Paint { center: feet.offset(dx, 1), radius: r, material: oil, overwrite: false });
                        }
                    }
                }
                if was < CATCHES && t + DT >= CATCHES {
                    for dx in [SPILL - 8, SPILL / 2, -SPILL / 3] {
                        sim.world.apply_edit(&WorldEdit::Ignite { center: feet.offset(dx * face, 0), radius: 5 });
                    }
                    sounds.write(PlaySound::at("ignite", k.body.pos));
                    sounds.write(PlaySound::at("cast_fire", k.body.pos).pitch(0.6).volume(1.4));
                }
            }
            _ => {}
        }
    }
}
