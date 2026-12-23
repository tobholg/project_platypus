//! The Hollow has no visual target. It remembers a point in the world.
//! Once the breath starts, even a louder noise cannot redirect the leap.
use super::{CustomCreature, CustomSet};
use crate::combat::{Felt, Hit};
use crate::creatures::body::animation::Animator;
use crate::creatures::brain::senses::{SoundAlert, wall_thickness};
use crate::creatures::brain::way::{Way, Ways};
use crate::creatures::def::Creatures;
use crate::creatures::moves::unwalled;
use crate::creatures::{Controls, Creature, Dormant, Harm, Health, Kinematics, Landed, MoveStats, Team};
use crate::sound::PlaySound;
use crate::world::SimWorld;
use bevy::prelude::*;
use serde::Deserialize;

const DT: f32 = 1.0 / crate::world::TICK_HZ as f32;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
enum Phase {
    #[default]
    Rest,
    Listen,
    Follow,
    Coil,
    Leap,
    Recover,
    Search,
}

#[derive(Component, Deserialize, Debug)]
#[require(Way)]
#[serde(default)]
pub struct Hollow {
    hearing: f32,
    reach: f32,
    windup: f32,
    damage: f32,
    #[serde(skip)]
    mind: Mind,
}

#[derive(Default, Debug)]
struct Mind {
    phase: Phase,
    time: f32,
    point: Vec2,
    age: f32,
    answer: bool,
    knocks: u8,
    flight: f32,
    launch_x: f32,
    tall: bool,
}

impl Default for Hollow {
    fn default() -> Self {
        Self {
            hearing: 1.0,
            reach: 98.0,
            windup: 0.43,
            damage: 13.0,
            mind: Mind::default(),
        }
    }
}

impl Hollow {
    pub(crate) fn activity(&self) -> (&'static str, Vec2) {
        (self.mind.clip(), self.mind.point)
    }
}

impl CustomCreature for Hollow {
    const NAME: &'static str = "hollow";

    fn build(app: &mut App) {
        app.add_systems(FixedUpdate, think.in_set(CustomSet::Think));
    }
}

#[derive(Clone, Copy)]
struct Noise {
    at: Vec2,
    range: f32,
    pick: bool,
}

impl Noise {
    fn impact(at: Vec2, range: f32) -> Self {
        Self { at, range, pick: false }
    }

    // Only physical impacts, not music, torches burning, the answering
    // knock, or a second sound for the ore in the same pick stroke.
    fn sound(s: &PlaySound) -> Option<Self> {
        let (range, pick) = match s.name.as_ref() {
            "mine_stone" | "mine_wood" => (340.0, true),
            "mine_dirt" | "mine_sand" => (205.0, true),
            "torch_land" | "arrow_stone" => (290.0, false),
            _ => return None,
        };
        Some(Self {
            at: s.at?,
            range: range * s.volume,
            pick,
        })
    }

    fn feet(k: &Kinematics) -> Option<Self> {
        let speed = k.body.vel.x.abs();
        (k.loco.grounded() && !k.loco.crouching && speed > 15.0).then(|| Self::impact(k.body.pos, (28.0 + speed * 1.25).min(260.0)))
    }

    fn strength(self, dist: f32, walls: u32, hearing: f32) -> f32 {
        if walls > 6 {
            return 0.0;
        }
        self.range * hearing * 0.69_f32.powi(walls as i32) - dist
    }
}

impl Mind {
    fn enter(&mut self, phase: Phase) {
        self.phase = phase;
        self.time = 0.0;
    }

    fn hear(&mut self, noise: Noise) {
        match self.phase {
            Phase::Coil | Phase::Leap | Phase::Recover => return,
            Phase::Rest | Phase::Search => {
                self.enter(Phase::Listen);
                self.answer = noise.pick;
                self.knocks = 0;
            }
            Phase::Listen | Phase::Follow => {}
        }
        self.point = noise.at;
        self.age = 0.0;
    }

    fn clip(&self) -> &'static str {
        match self.phase {
            Phase::Rest => "idle",
            Phase::Listen if self.answer && self.knocks > 0 => "knock",
            Phase::Listen | Phase::Search if self.tall => "listen",
            Phase::Listen | Phase::Search => "low",
            Phase::Follow => "crawl",
            Phase::Coil => "coil",
            Phase::Leap => "leap",
            Phase::Recover => "recover",
        }
    }
}

// The committed attack uses ordinary collision and gravity. A near target
// gets a short rake, a distant target a long bound. Missing leaves it open.
fn spring(delta: Vec2, gravity: f32, grounded: bool) -> (Vec2, f32, f32) {
    // Round to simulation steps. Gravity is applied before each move.
    let duration = ((delta.length() / 352.0).clamp(0.14, 0.31) / DT).ceil() * DT;
    let vy = (delta.y / duration + gravity * 0.5 * (duration + DT)).clamp(-320.0, 390.0);
    // Collision solves x before y. Lift the feet clear of small lips
    // before applying the locked horizontal impulse on the second tick.
    if grounded && vy > 0.0 {
        (Vec2::Y * vy, delta.x / (duration - DT), duration)
    } else {
        (Vec2::new(delta.x / duration, vy), 0.0, duration)
    }
}

// The extended forearm runs from the jaw to the longest fingertip,
// 12..36 cells ahead. The torso behind it never does contact damage.
fn claw(paw: Vec2, center: Vec2, half: Vec2) -> bool {
    let gap = ((center - paw).abs() - half).max(Vec2::ZERO);
    gap.length_squared() <= 12.0 * 12.0
}

type Prey<'a> = (Entity, &'a Kinematics, &'a Team, &'a Health);

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn think(
    mut hunters: Query<
        (
            Entity,
            &mut Hollow,
            &mut Kinematics,
            &mut Controls,
            &mut Animator,
            &MoveStats,
            &Creature,
            &mut Way,
            &Health,
        ),
        Without<Dormant>,
    >,
    prey: Query<Prey, (Without<Hollow>, Without<Dormant>, Without<crate::creatures::brain::villager::Hiding>)>,
    sim: Res<SimWorld>,
    tempo: Res<crate::tempo::Tempo>,
    defs: Res<Creatures>,
    mut ways: ResMut<Ways>,
    mut audio: ParamSet<(MessageReader<PlaySound>, MessageWriter<PlaySound>)>,
    mut landings: MessageReader<Landed>,
    mut blows: MessageReader<Felt>,
    mut blasts: MessageReader<crate::fx::Explosion>,
    mut alerts: MessageReader<SoundAlert>,
    mut hits: MessageWriter<Hit>,
) {
    if hunters.is_empty() {
        audio.p0().clear();
        landings.clear();
        blows.clear();
        blasts.clear();
        alerts.clear();
        return;
    }
    let mut noises: Vec<_> = audio.p0().read().filter_map(Noise::sound).collect();
    noises.extend(blasts.read().map(|b| Noise::impact(b.at, 270.0 + b.radius * 12.0)));
    noises.extend(alerts.read().map(|a| Noise::impact(a.at, a.reach)));
    let mut hurt = Vec::new();
    for f in blows.read().filter(|f| f.dealt > 0.0) {
        noises.push(Noise::impact(f.at, 254.0));
        if hunters.contains(f.target) {
            hurt.push((f.target, f.at - f.dir * 18.0));
        }
    }
    for l in landings.read() {
        if let Ok((_, k, team, hp)) = prey.get(l.entity)
            && team.hunted()
            && hp.hp > 0.0
            && l.drop > 6.0
        {
            noises.push(Noise::impact(k.body.pos, (85.0 + l.drop * 1.6).min(340.0)));
        }
    }
    let living: Vec<_> = prey.iter().filter(|(_, _, team, hp)| team.hunted() && hp.hp > 0.0).collect();
    noises.extend(living.iter().filter_map(|(_, k, ..)| Noise::feet(k)));
    let mut sound = audio.p1();
    for (entity, mut hollow, mut k, mut c, mut anim, stats, creature, mut way, hp) in &mut hunters {
        if hp.hp <= 0.0 {
            continue;
        }
        let Hollow {
            hearing,
            reach,
            windup,
            damage,
            mind: m,
        } = &mut *hollow;
        let k = &mut *k;
        let pos = k.body.pos;
        let before = m.phase;
        c.0 = default();
        m.time += DT;
        m.age += DT;
        if let Some((_, from)) = hurt.iter().find(|(e, _)| *e == entity) {
            // Hitting it can interrupt a windup. The impact supplies only
            // a direction, even when the shooter is far away.
            m.enter(Phase::Search);
            m.hear(Noise::impact(*from, 0.0));
        } else if matches!(m.phase, Phase::Rest | Phase::Listen | Phase::Follow | Phase::Search) {
            let loudest = noises
                .iter()
                .filter_map(|n| {
                    let d = pos.distance(n.at);
                    if d > n.range * *hearing {
                        return None;
                    }
                    let strength = n.strength(d, wall_thickness(&sim, pos, n.at), *hearing);
                    (strength > 0.0).then_some((*n, strength))
                })
                .max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((n, _)) = loudest {
                m.hear(n);
            } else if let Some((_, body, ..)) = living.iter().find(|(_, b, _, health)| {
                let gap = ((b.body.pos - pos).abs() - b.body.half - k.body.half).max(Vec2::ZERO).length();
                (gap <= 0.5 || (health.hp < health.max * 0.65 && gap < 25.0)) && unwalled(&sim, pos, b.body.pos)
            }) {
                m.hear(Noise::impact(body.body.pos, 0.0));
            }
        }

        let to = m.point - pos;
        if !matches!(m.phase, Phase::Rest | Phase::Leap | Phase::Recover) {
            c.0.aim = m.point;
            if to.x.abs() > 1.0 {
                k.loco.facing = to.x.signum();
            }
        }
        if matches!(m.phase, Phase::Listen | Phase::Search) && (before != m.phase || m.time <= DT) {
            m.tall = k.loco.grounded()
                && [-9.0, 0.0, 9.0].into_iter().all(|x| {
                    let at = pos + Vec2::X * x;
                    unwalled(&sim, at, at + Vec2::Y * 45.0)
                });
        }
        match m.phase {
            Phase::Rest => {}
            Phase::Listen => {
                if m.answer && m.knocks < 2 && m.time >= 0.55 + 0.22 * m.knocks as f32 {
                    sound.write(PlaySound::at("hollow_knock", pos).pitch(if m.knocks == 0 { 0.9 } else { 1.05 }));
                    m.knocks += 1;
                }
                if m.time > if m.answer { 1.06 } else { 0.48 } {
                    m.enter(Phase::Follow);
                }
            }
            Phase::Follow => {
                let held = k.loco.grounded() || k.loco.clinging().is_some();
                // A pick can land just inside solid stone. Approach the
                // open side of that surface, never strike through it.
                let aim = m.point - to.normalize_or_zero() * 6.0;
                if m.age > 4.5 {
                    m.enter(Phase::Search);
                } else if held && to.length() <= *reach && unwalled(&sim, pos, aim) {
                    m.enter(Phase::Coil);
                    sound.write(PlaySound::at("hollow_breath", pos));
                } else {
                    let goal = m.point - Vec2::Y * k.body.half.y;
                    let steer = ways.steer(&sim.world, &defs, &tempo, creature, k, &mut way, goal, sim.world.tick());
                    if let Some(s) = steer {
                        c.0.move_x = s.move_x;
                        c.0.move_y = s.move_y;
                        c.0.jump = s.jump;
                    } else {
                        c.0.move_x = (to.x / 12.0).clamp(-1.0, 1.0);
                        c.0.move_y = if to.y.abs() > 16.0 { to.y.signum() } else { 0.0 };
                    }
                }
            }
            Phase::Coil => {
                if m.time >= *windup && k.loco.state != platypus_physics::MoveState::Stunned {
                    let phys = tempo.apply(&stats.0, false);
                    let (start, launch_x, t) = spring(to, phys.gravity * phys.fall_gravity, k.loco.grounded());
                    m.launch_x = launch_x;
                    k.loco.knock(&mut k.body, start, t);
                    m.flight = t;
                    m.enter(Phase::Leap);
                    sound.write(PlaySound::at("hollow_cry", pos));
                }
            }
            Phase::Leap => {
                if m.launch_x != 0.0 {
                    k.body.vel.x = std::mem::take(&mut m.launch_x);
                }
                let dir = Vec2::new(k.loco.facing, 0.0);
                let paw = pos + dir * 24.0;
                let struck = living
                    .iter()
                    .find(|(_, b, ..)| claw(paw, b.body.pos, b.body.half) && unwalled(&sim, pos, b.body.pos));
                if let Some((target, b, ..)) = struck {
                    hits.write(Hit {
                        by: Some(entity),
                        target: *target,
                        damage: *damage,
                        harm: Harm::Slash,
                        knock: dir * 185.0 + Vec2::Y * 68.0,
                        stun: 0.12,
                        at: paw.lerp(b.body.pos, 0.35),
                        dir,
                        weight: 0.89,
                        crit: false,
                    });
                }
                if struck.is_some() || m.time >= m.flight || (m.time > 0.04 && k.body.vel.x.abs() < 2.0 && to.x.abs() > 9.0) {
                    // Plant the claws on landing. Otherwise the impulse
                    // carries the body a further half-leap along the floor.
                    k.body.vel.x *= 0.24;
                    m.enter(Phase::Recover);
                }
            }
            Phase::Recover if m.time > 0.91 => m.enter(Phase::Search),
            Phase::Search if m.time > 1.35 => m.enter(Phase::Rest),
            _ => {}
        }
        if anim.force.as_deref() != Some(m.clip()) {
            anim.play(m.clip());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commits_to_a_sound_and_cannot_track_a_silent_target() {
        let mut m = Mind::default();
        let rock = Noise::sound(&PlaySound::at("mine_stone", Vec2::X * 60.0)).unwrap();
        let torch = Noise::sound(&PlaySound::at("torch_land", Vec2::NEG_X * 100.0)).unwrap();
        m.hear(rock);
        assert_eq!(m.phase, Phase::Listen);
        assert!(m.answer);
        m.enter(Phase::Follow);
        m.hear(torch);
        for phase in [Phase::Coil, Phase::Leap, Phase::Recover] {
            m.enter(phase);
            m.hear(rock);
            assert_eq!(m.point, torch.at);
        }
        m.enter(Phase::Search);
        m.hear(rock);
        assert_eq!(m.point, rock.at);
    }

    #[test]
    fn only_the_extended_arm_can_rake_the_player() {
        let half = Vec2::new(5.5, 14.5);
        for dir in [Vec2::X, Vec2::NEG_X] {
            let paw = dir * 24.0;
            assert!(claw(paw, dir * 34.0, half));
            assert!(claw(paw, dir * 41.0, half));
            assert!(!claw(paw, dir * 42.0, half));
            assert!(!claw(paw, -dir * 12.0, half));
        }
    }

    #[test]
    fn takeoff_reaches_the_locked_position_in_both_directions() {
        let gravity = 2450.0;
        for x in [-95.0, -54.0, 28.0, 70.0] {
            let (v, launch_x, t) = spring(Vec2::X * x, gravity, true);
            assert_eq!(v.x, 0.0);
            let mut pos = Vec2::ZERO;
            let mut vy = v.y;
            for tick in 0..(t / DT).round() as i32 {
                vy -= gravity * DT;
                if tick > 0 {
                    pos.x += launch_x * DT;
                }
                pos.y += vy * DT;
                if tick == 0 {
                    assert!(pos.y > 1.0);
                }
            }
            assert!((pos.x - x).abs() < 0.01);
            assert!(pos.y.abs() < 0.01);
        }
    }

    #[test]
    fn no_self_trigger_and_thick_rock_blocks_noises() {
        for name in ["hollow_knock", "hollow_breath", "hollow_cry", "mine_ore", "drip"] {
            assert!(Noise::sound(&PlaySound::at(name, Vec2::ZERO)).is_none());
        }
        let n = Noise::impact(Vec2::ZERO, 250.0);
        assert!(n.strength(120.0, 1, 1.0) > 0.0);
        assert!(n.strength(120.0, 3, 1.0) < 0.0);
        assert_eq!(n.strength(1.0, 7, 1.0), 0.0);
    }
}
