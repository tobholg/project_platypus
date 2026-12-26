//! Cave bats: colonies asleep on the roofs of caves (a roost lair's, or a
//! few anywhere in the upper caves), guano heaped under them. Asleep, a
//! bat hangs upside down, wrapped in its wings, its eyes shut: nothing
//! shines back in the dark.
//!
//! - **Waking**: what it hears (mining, a fight, a blast, footsteps near; a
//!   crouch is quieter), a lamp near, someone right under it, a blow, a
//!   flash. It stirs, opens its eyes, and screeches, and the screech wakes
//!   the rest: the colony pours off the roof in a ripple.
//! - **Swarming**: awake, it circles what it's after with the rest, each its
//!   own way round, keeping off the others; now and then one (no more than
//!   three at once) holds, screeches, spreads its wings, its eyes flaring,
//!   backs off a little shivering (the tell), and dives straight at you,
//!   bites once, and pulls away up. It circles in the open: in a tunnel,
//!   no further out than the rock; pressed against it, it turns round.
//! - **A flash** (a blast, a flare, a radiant spell) knocks it senseless: it
//!   drops.
//! - With no one to hunt a while, it flies up to a roof and sleeps again.
//!
//! One blow kills one; a swing can take two. A swarm's dangerous as a
//! swarm: stand still in it and it bites you down.

use bevy::prelude::*;
use serde::Deserialize;

use super::watcher::{clear, trace};
use super::{CustomCreature, CustomSet};
use crate::creatures::body::animation::{Animator, Hug};
use crate::creatures::brain::hunter::HunterMind;
use crate::creatures::{Controls, Harm, Kinematics, Team};
use crate::world::SimWorld;

#[derive(Component, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct CaveBat {
    #[serde(skip)]
    doing: Doing,
    /// Till its next dive (s).
    #[serde(skip)]
    wait: f32,
    /// Its way round what it's after: angle, which way (±1), how far out.
    #[serde(skip)]
    orbit: (f32, f32, f32),
    /// How long it's had no one to hunt.
    #[serde(skip)]
    lost: f32,
    /// Its dive's way.
    #[serde(skip)]
    aim: Vec2,
    #[serde(skip)]
    clock: f32,
    #[serde(skip)]
    seed: f32,
    #[serde(skip)]
    started: bool,
    /// How long it's been pressed against rock, swarming.
    #[serde(skip)]
    pressed: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Doing {
    /// Flying up to a roof to sleep.
    #[default]
    Settle,
    /// Asleep, hanging.
    Roost,
    /// Woken, its eyes open, about to screech and go.
    Stir(f32),
    /// Circling with the rest.
    Swarm,
    /// Holding, screeching, its eyes flaring: about to dive.
    Tell(f32),
    /// Diving; whether it's bitten.
    Dive(f32, bool),
    /// Pulling away up after a dive.
    Pull(f32),
}

/// How a bat (any kind: `clay::bat`) holds itself as it flies.
#[derive(Component, Default)]
pub struct Wings {
    gliding: bool,
}

impl CustomCreature for CaveBat {
    const NAME: &'static str = "cave_bat";

    fn build(app: &mut App) {
        app.add_systems(FixedUpdate, (wake, think).chain().in_set(CustomSet::Think))
            .add_systems(Update, wings.before(crate::creatures::body::animation::animate));
    }
}

impl CaveBat {
    /// What it's doing, in a word (a scenario's log).
    pub fn doing(&self) -> &'static str {
        match self.doing {
            Doing::Settle => "settle",
            Doing::Roost => "roost",
            Doing::Stir(_) => "stir",
            Doing::Swarm => "swarm",
            Doing::Tell(_) => "tell",
            Doing::Dive(..) => "dive",
            Doing::Pull(_) => "pull",
        }
    }

    fn awake(&self) -> bool {
        !matches!(self.doing, Doing::Settle | Doing::Roost | Doing::Stir(_))
    }
}

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
/// Hearing: a sound this loud (its volume 1) wakes it from this far (cells);
/// footsteps carry this share of that, a blast this many times it.
const HEAR: f32 = 90.0;
const STEPS: f32 = 0.35;
const BLAST: f32 = 2.5;
/// Someone this near wakes it (crouching, this near; under it counts half
/// as far: it looks down); a lamp this near and this bright.
const NEAR: (f32, f32) = (34.0, 14.0);
const LAMP: (f32, f32) = (30.0, 0.3);
/// Woken, it stirs this long (s, from..to: the colony ripples awake).
const STIR: (f32, f32) = (0.12, 0.7);
/// Hunting what's this near; giving up after this long with no one, and
/// going back up to sleep.
const HUNT: f32 = 420.0;
const GIVE_UP: f32 = 8.0;
/// Circling: how far out (from..to), how high over them, how fast round
/// (rad/s, from..to); keeping this far off the others.
const RING: (f32, f32) = (34.0, 62.0);
const OVER: f32 = 26.0;
const ROUND: (f32, f32) = (1.2, 2.2);
const APART: f32 = 9.0;
/// Its dives: every so often (s, from..to), no more than this many of a
/// swarm at once; its tell this long; diving this fast, this long at most;
/// its bite (damage, knock); pulling away this long.
const DIVE_EVERY: (f32, f32) = (1.3, 3.0);
const DIVING: usize = 3;
const TELL: f32 = 0.65;
const DIVE: (f32, f32) = (250.0, 0.65);
/// Its tell: backing off this fast (cells/s), shivering this hard.
const BACK_OFF: f32 = 28.0;
const SHIVER: f32 = 40.0;
/// Circling, it keeps this far off rock (cells); pressed against rock this
/// long, it turns the other way round.
const OFF_ROCK: f32 = 7.0;
const PRESSED: f32 = 0.5;
const BITE: (f32, f32) = (8.0, 160.0);
const PULL: f32 = 0.45;
/// A flash this near and this bright knocks it senseless this long.
const FLASH: (f32, f32, f32) = (80.0, 1.0, 1.4);

fn between(seed: f32, (lo, hi): (f32, f32)) -> f32 {
    lo + (hi - lo) * seed
}

type Winged<'a> = (Entity, &'a mut Animator, &'a Kinematics, Option<&'a CaveBat>, Option<&'a HunterMind>, Option<&'a mut Wings>, Option<&'a mut Hug>);

/// The kinds drawn as `clay::bat` draws them.
const KINDS: [&str; 3] = ["cave_bat", "vampire_bat", "ember_bat"];
/// Sinking faster than this it glides, till slower than that; rising faster
/// than the last it beats hard (cells/s).
const GLIDES: (f32, f32) = (32.0, 6.0);
const CLIMBS: f32 = 55.0;
/// It turns the way it dives this fast (1/s), else this fast; at most this
/// steep (rad).
const TILTS: (f32, f32) = (26.0, 9.0);
const STEEP: f32 = 1.35;

/// Every bat's picture: beating, gliding down, rearing up to dive, diving
/// along its line, biting, limp as it drops, asleep on a roof; leaning the
/// way it goes.
fn wings(mut commands: Commands, time: Res<Time>, sim: Res<SimWorld>, mut q: Query<Winged, Without<crate::creatures::Dormant>>) {
    let (dt, tick) = (time.delta_secs(), sim.world.tick());
    for (e, mut anim, k, cave, mind, wings, hug) in &mut q {
        if !anim.def.art.as_deref().is_some_and(|a| KINDS.contains(&a)) {
            continue;
        }
        let (Some(mut wings), Some(mut hug)) = (wings, hug) else {
            commands.entity(e).insert((Wings::default(), Hug::default()));
            continue;
        };
        let v = k.body.vel;
        wings.gliding = v.y < -if wings.gliding { GLIDES.1 } else { GLIDES.0 };
        let air = if wings.gliding { "glide" } else if v.y > CLIMBS { "climb" } else { "fly" };
        let swoop = mind.and_then(|m| m.swooping(tick));
        let clip = match cave.map(|c| c.doing) {
            _ if k.loco.state == platypus_physics::MoveState::Stunned => "limp",
            Some(Doing::Roost) => "hang",
            Some(Doing::Stir(_)) => "stir",
            Some(Doing::Tell(_)) => "tell",
            Some(Doing::Dive(..)) => "dive",
            Some(Doing::Pull(t)) if t < 0.16 => "bite",
            Some(Doing::Pull(_) | Doing::Settle) => "climb",
            Some(Doing::Swarm) => air,
            None => match swoop {
                Some(false) => "tell",
                Some(true) => "dive",
                None if k.loco.contacts.ceiling && v.length() < 14.0 => "hang",
                None => air,
            },
        };
        if anim.force.as_deref() != Some(clip) {
            anim.play(clip);
        }
        // Leaning: along its dive; else a little the way it goes.
        let along = v.y.atan2(v.x.abs().max(1.0)) * k.loco.facing;
        let (want, fast) = match clip {
            "hang" | "stir" => (0.0, 60.0),
            "dive" => (along.clamp(-STEEP, STEEP), TILTS.0),
            "tell" | "bite" => (0.0, TILTS.1),
            _ => ((v.y * 0.0022 - v.x.abs() * 0.0016).clamp(-0.4, 0.4) * k.loco.facing, TILTS.1),
        };
        hug.0 += (want - hug.0) * (fast * dt).min(1.0);
    }
}

/// What wakes the sleepers (sounds, someone near, a lamp, a blow, a flash),
/// and what knocks the awake out of the air (a flash).
#[allow(clippy::type_complexity)]
fn wake(
    sim: Res<SimWorld>,
    // (Not the far ones, at rest (`Dormant`): nothing that wakes a bat
    // reaches a sixth as far, and every bat in the world asked every tick
    // was what a world explored cost most.)
    mut q: Query<(Entity, &mut CaveBat, &mut Kinematics), Without<crate::creatures::Dormant>>,
    hunted: Query<(&Kinematics, &Team, Option<&Controls>), Without<CaveBat>>,
    lamps: Query<(&GlobalTransform, &crate::light::LightSource), Without<crate::magic::Spell>>,
    (mut heard, mut struck, mut flashes): (MessageReader<crate::sound::PlaySound>, MessageReader<crate::combat::Hit>, MessageReader<crate::fx::Flare>),
) {
    // (Ambient beds, drips, music: not what wakes a bat.)
    let noises: Vec<(Vec2, f32)> = heard
        .read()
        .filter_map(|s| {
            let at = s.at?;
            let name = s.name.as_ref();
            if name.ends_with("_bed") || name.starts_with("music") || name == "drip" {
                return None;
            }
            let loud = if name.starts_with("step") {
                STEPS
            } else if name == "boom" || name == "thunder" {
                BLAST
            } else {
                1.0
            };
            Some((at, HEAR * loud * s.volume))
        })
        .collect();
    let blows: Vec<Entity> = struck.read().map(|h| h.target).collect();
    let flashes: Vec<Vec2> = flashes.read().filter(|f| f.color.iter().copied().fold(0.0f32, f32::max) >= FLASH.1).map(|f| f.at).collect();
    let lamps: Vec<Vec2> = lamps.iter().filter(|(_, l)| l.color.iter().copied().fold(0.0f32, f32::max) >= LAMP.1).map(|(t, _)| t.translation().truncate()).collect();
    // (Who a bat might wake to, found once: not every creature in the
    // world gone through again for every bat.)
    let hunted: Vec<(Vec2, bool)> = hunted.iter().filter(|(_, t, _)| t.hunted()).map(|(hk, _, c)| (hk.body.pos, hk.loco.crouching || c.is_some_and(|c| c.0.crouch))).collect();
    for (e, mut o, mut k) in &mut q {
        if !o.started {
            continue;
        }
        let pos = k.body.pos;
        let flashed = flashes.iter().any(|&f| f.distance(pos) < FLASH.0 && clear(&sim, f, pos));
        if o.awake() {
            // Knocked senseless: it drops.
            if flashed {
                let k = &mut *k;
                let drop = Vec2::new(k.body.vel.x * 0.3, -20.0);
                k.loco.knock(&mut k.body, drop, FLASH.2);
                o.doing = Doing::Swarm;
                o.wait = o.wait.max(FLASH.2 + 0.5);
            }
            continue;
        }
        let near = hunted.iter().any(|&(at, crouched)| {
            let d = at - pos;
            let below = if d.y < 0.0 { 0.5 } else { 1.0 };
            Vec2::new(d.x, d.y * below).length() < if crouched { NEAR.1 } else { NEAR.0 }
        });
        let woken = flashed || near || blows.contains(&e) || noises.iter().any(|&(at, far)| at.distance(pos) < far) || lamps.iter().any(|l| l.distance(pos) < LAMP.0);
        if woken && matches!(o.doing, Doing::Roost | Doing::Settle) {
            o.doing = Doing::Stir(between(o.seed, STIR));
        }
    }
}

#[allow(clippy::type_complexity)]
fn think(
    sim: Res<SimWorld>,
    mut q: Query<(Entity, &mut CaveBat, &mut Kinematics, &mut Controls), Without<crate::creatures::Dormant>>,
    hunted: Query<(Entity, &Kinematics, &Team), Without<CaveBat>>,
    (mut hits, mut sounds, mut flares): (MessageWriter<crate::combat::Hit>, MessageWriter<crate::sound::PlaySound>, MessageWriter<crate::fx::Flare>),
) {
    // (Where the swarm is, and how many of it are diving.)
    let flock: Vec<(Entity, Vec2)> = q.iter().filter(|x| x.1.awake()).map(|(e, _, k, ..)| (e, k.body.pos)).collect();
    let mut diving = q.iter().filter(|x| matches!(x.1.doing, Doing::Tell(_) | Doing::Dive(..))).count();
    // (Who there is to hunt, found once, in the order they were found in
    // for every bat before.)
    let hunted: Vec<(Entity, &Kinematics, &Team)> = hunted.iter().filter(|(_, _, t)| t.hunted()).collect();
    for (e, mut o, mut k, mut c) in &mut q {
        let pos = k.body.pos;
        if !o.started {
            o.started = true;
            o.seed = (e.to_bits() % 1009) as f32 / 1009.0;
            o.orbit = (o.seed * std::f32::consts::TAU, if o.seed < 0.5 { 1.0 } else { -1.0 }, between(o.seed, RING));
            o.wait = between((o.seed * 7.3).fract(), DIVE_EVERY);
        }
        o.clock += DT;
        o.wait -= DT;
        // (Somehow in the rock: out to where it fits.)
        let (lo, hi) = k.body.cells_at(pos);
        if platypus_physics::body::overlaps_solid(&crate::creatures::WorldGrid(&sim.world), lo, hi)
            && let Some(free) = crate::creatures::free_spot(&sim.world, pos, k.body.half, 16)
        {
            k.body.pos = free;
            k.prev_pos = free;
        }
        let pos = k.body.pos;
        let target = hunted.iter().copied().filter(|(_, tk, _)| tk.body.pos.distance(pos) < HUNT).min_by(|a, b| a.2.off(a.1.body.pos.distance(pos)).total_cmp(&b.2.off(b.1.body.pos.distance(pos))));
        let tp = target.map(|(_, tk, _)| tk.body.pos);
        if o.awake() {
            o.lost = if tp.is_some() { 0.0 } else { o.lost + DT };
        }
        // (Knocked senseless: nothing to do but fall.)
        let stunned = k.loco.state == platypus_physics::MoveState::Stunned;
        let doing = o.doing;
        let mut next = doing;
        match doing {
            Doing::Settle => {
                if k.loco.contacts.ceiling {
                    next = Doing::Roost;
                }
            }
            Doing::Roost => {
                // (Its roof gone from over it: up to another.)
                if !k.loco.contacts.ceiling {
                    next = Doing::Settle;
                }
            }
            Doing::Stir(t) => {
                if t <= 0.0 {
                    // The screech: it wakes the rest.
                    sounds.write(crate::sound::PlaySound::at("bat_screech", pos).volume(0.9).pitch(0.9 + o.seed * 0.3));
                    next = Doing::Swarm;
                } else {
                    next = Doing::Stir(t - DT);
                }
            }
            Doing::Swarm => {
                if o.lost > GIVE_UP {
                    next = Doing::Settle;
                } else if let Some(tp) = tp
                    && o.wait <= 0.0
                    && diving < DIVING
                    && !stunned
                    && clear(&sim, pos, tp)
                {
                    diving += 1;
                    sounds.write(crate::sound::PlaySound::at("bat_screech", pos).volume(0.6).pitch(1.3 + o.seed * 0.2));
                    next = Doing::Tell(0.0);
                }
            }
            Doing::Tell(t) => {
                if let Some((_, tk, _)) = target {
                    // (Where they'll be as it gets there, near enough.)
                    o.aim = (tk.body.pos + tk.body.vel * 0.12 - pos).normalize_or(Vec2::NEG_Y);
                }
                next = if t + DT >= TELL { Doing::Dive(0.0, false) } else { Doing::Tell(t + DT) };
            }
            Doing::Dive(t, bit) => {
                let mut bit = bit;
                if !bit && let Some((who, _, _)) = target.filter(|(_, tk, _)| ((pos - tk.body.pos).abs() - tk.body.half - k.body.half).max_element() <= 1.5) {
                    hits.write(crate::combat::Hit { by: Some(e), target: who, damage: BITE.0, harm: Harm::Pierce, knock: o.aim * BITE.1, stun: 0.08, at: pos, dir: o.aim, weight: 0.3, crit: false });
                    sounds.write(crate::sound::PlaySound::at("snap", pos).pitch(1.7).volume(0.45));
                    bit = true;
                }
                // (Off its line: it struck rock.)
                let blocked = t > 0.03 && (k.body.vel - o.aim * DIVE.0).length() > DIVE.0 * 0.3;
                next = if bit || blocked || stunned || t + DT >= DIVE.1 { Doing::Pull(0.0) } else { Doing::Dive(t + DT, bit) };
            }
            Doing::Pull(t) => {
                next = if t + DT >= PULL {
                    o.wait = between((o.seed * 13.7 + o.clock * 0.37).fract(), DIVE_EVERY);
                    Doing::Swarm
                } else {
                    Doing::Pull(t + DT)
                };
            }
        }
        o.doing = next;
        // Its flight.
        c.0.jump = false;
        c.0.aim = Vec2::ZERO;
        match next {
            Doing::Settle => {
                // Straight up, a little this way and that.
                c.0.move_x = (o.clock * 1.7 + o.seed * 9.0).sin() * 0.4;
                c.0.move_y = 1.0;
            }
            Doing::Roost | Doing::Stir(_) => {
                // Pressed to the roof, still.
                c.0.move_x = 0.0;
                c.0.move_y = 0.6;
                k.body.vel.x = 0.0;
            }
            Doing::Swarm | Doing::Pull(_) => {
                // Round what it's after, each its own way, high over them,
                // off the others, jittering (a bat never flies straight).
                let mut steer = Vec2::new((o.clock * 0.9 + o.seed * 5.0).sin(), (o.clock * 0.6).cos() * 0.5);
                if let Some(tp) = tp {
                    // (Pressed against rock a while: the other way round.)
                    let c = &k.loco.contacts;
                    o.pressed = if c.wall_left || c.wall_right || c.ceiling || c.ground { o.pressed + DT } else { 0.0 };
                    if o.pressed > PRESSED {
                        o.orbit.1 = -o.orbit.1;
                        o.pressed = 0.0;
                    }
                    o.orbit.0 += o.orbit.1 * between(o.seed, ROUND) * DT;
                    let (a, r) = (o.orbit.0, o.orbit.2);
                    let want = tp + Vec2::new(a.cos() * r, OVER + a.sin() * r * 0.45);
                    // (Round them in the open: where that's in the rock (a
                    // tunnel), as far out as the open goes, short of it.)
                    let (dir, far) = ((want - tp).normalize_or(Vec2::Y), want.distance(tp));
                    let rock = trace(&sim, tp, dir, far).distance(tp);
                    let want = if rock < far { tp + dir * (rock - OFF_ROCK).max(0.0) } else { want };
                    steer = (want - pos) / 20.0;
                }
                for &(other, at) in &flock {
                    let d = pos.distance(at);
                    if other != e && d < APART && d > 0.01 {
                        steer += (pos - at) / d * (1.0 - d / APART) * 2.0;
                    }
                }
                steer += Vec2::new((o.clock * 7.0 + o.seed * 31.0).sin(), (o.clock * 5.3 + o.seed * 17.0).cos()) * 0.35;
                // Pulling away: up and back the way it came (along the roof,
                // where there is one).
                if matches!(next, Doing::Pull(_)) {
                    let up = if k.loco.contacts.ceiling { -0.2 } else { 1.0 };
                    steer = Vec2::new(-o.aim.x.signum() * if up < 0.0 { 1.0 } else { 0.6 }, up);
                }
                let s = steer.clamp_length_max(1.0);
                c.0.move_x = s.x;
                c.0.move_y = s.y;
            }
            Doing::Tell(t) => {
                // Holding, its wings spread and its eyes flaring, facing its
                // dive: backing off a little, shivering, then it comes.
                let across = Vec2::new(-o.aim.y, o.aim.x);
                k.body.vel = -o.aim * BACK_OFF + across * (o.clock * 60.0).sin() * SHIVER;
                c.0.move_x = 0.0;
                c.0.move_y = 0.05;
                c.0.aim = pos + o.aim * 20.0;
                if t == 0.0 {
                    flares.write(crate::fx::Flare { at: pos, color: [0.9, 0.12, 0.08], life: TELL });
                }
            }
            Doing::Dive(..) => {
                k.body.vel = o.aim * DIVE.0;
                c.0.move_x = o.aim.x;
                c.0.move_y = o.aim.y;
                c.0.aim = pos + o.aim * 20.0;
            }
        }
    }
}
