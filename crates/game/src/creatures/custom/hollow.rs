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
    Roam,
    Sniff,
    Creep,
    Rake,
    Retreat,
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
    scent: f32,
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
    patrol: f32,
    descending: bool,
    trips: u32,
    samples: u8,
    landed: bool,
    agitated: f32,
    direction: Vec2,
    retreat_cd: f32,
    confidence: f32,
    swing: bool,
    last_pick: f32,
    rake_end: f32,
}

impl Default for Hollow {
    fn default() -> Self {
        Self { hearing: 1.0, reach: 108.0, windup: 0.35, damage: 23.0, scent: 56.0, mind: Mind::default() }
    }
}

/// Drives the articulated body at render rate. Timed actions are sampled
/// from the simulation, so breathing, sniffing and striking stay in sync.
#[derive(Default)]
pub(crate) struct Posture {
    pub rise: f32,
    pub ears: f32,
    pub sniff: f32,
    pub reach: f32,
    pub knock: f32,
    pub coil: f32,
    pub leap: f32,
    pub sweep: f32,
    pub far: bool,
    pub direction: Vec2,
    /// What it's heeding (the world), its head turned to it.
    pub heeds: Option<Vec2>,
}

impl Hollow {
    pub(crate) fn posture(&self) -> Posture {
        use Phase::*;
        let m = &self.mind;
        let t = m.time;
        let pulse = |center: f32, width: f32| {
            let u = ((t - center) / width).abs().min(1.0);
            1.0 - u * u * (3.0 - 2.0 * u)
        };
        let listening = matches!(m.phase, Listen | Search);
        let ears = if listening {
            1.0
        } else if matches!(m.phase, Sniff | Creep) {
            0.42
        } else {
            0.0
        };
        // Fold before knocking, poised to lift one wrist twice.
        let answer = m.phase == Listen && m.answer;
        let rise = if listening && m.tall {
            if answer {
                ((0.75 - t) / 0.3).clamp(0.0, 1.0)
            } else if m.phase == Search {
                ((1.40 - t) / 0.53).clamp(0.0, 1.0) * 0.68
            } else {
                0.9
            }
        } else {
            0.0
        };
        Posture {
            rise,
            ears,
            sniff: if m.phase == Sniff { pulse(0.21, 0.16) + pulse(0.53, 0.17) } else { 0.0 },
            reach: if matches!(m.phase, Sniff | Creep) { 1.0 } else { 0.0 },
            knock: if answer { pulse(0.68, 0.12) + pulse(0.94, 0.12) } else { 0.0 },
            coil: if m.phase == Coil {
                1.0
            } else if m.phase == Rake {
                pulse(0.12, 0.14)
            } else {
                0.0
            },
            leap: if m.phase == Leap { 1.0 } else { 0.0 },
            sweep: if m.phase == Rake {
                pulse(0.205, 0.126)
            } else if m.phase == Recover && m.rake_end > 0.0 {
                pulse(0.205 - m.rake_end, 0.126)
            } else {
                0.0
            },
            far: m.swing,
            direction: m.direction,
            heeds: (!matches!(m.phase, Rest | Roam | Retreat)).then_some(m.point),
        }
    }

    pub(crate) fn springing(&self) -> bool {
        self.mind.phase == Phase::Leap
    }

    /// On the wall behind: what its whole body turns to, listening or
    /// about to spring.
    pub(crate) fn turns_to(&self) -> Option<Vec2> {
        matches!(self.mind.phase, Phase::Listen | Phase::Coil).then_some(self.mind.point)
    }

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
    step: bool,
}

impl Noise {
    fn impact(at: Vec2, range: f32) -> Self {
        Self { at, range, pick: false, step: false }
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
        Some(Self { at: s.at?, range: range * s.volume, pick, step: false })
    }

    fn feet(k: &Kinematics) -> Option<Self> {
        let speed = k.body.vel.x.abs();
        (k.loco.grounded() && !k.loco.crouching && speed > 15.0)
            .then(|| Self { step: true, ..Self::impact(k.body.pos, (28.0 + speed * 1.25).min(260.0)) })
    }

    // The tunnel transmits a nearby footfall through its roof even when
    // the air path is blocked. Limit both lateral offset and rock depth.
    fn overhead(self, delta: Vec2, rock: u32, hearing: f32) -> f32 {
        if !self.step || delta.x.abs() > 78. || !(10.0..=112.).contains(&delta.y) || rock > 48 {
            return 0.;
        }
        (self.range * hearing).min(165.) - delta.length() - rock as f32 * 0.75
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
            Phase::Rake | Phase::Coil | Phase::Leap | Phase::Recover | Phase::Retreat => return,
            Phase::Rest | Phase::Roam | Phase::Sniff | Phase::Creep | Phase::Search => {
                self.enter(if self.agitated > 0.0 { Phase::Follow } else { Phase::Listen });
                self.samples = 0;
                self.answer = noise.pick;
                self.knocks = 0;
            }
            Phase::Listen | Phase::Follow => {}
        }
        if noise.pick && self.last_pick <= 0.0 {
            self.confidence = (self.confidence + 0.34).min(1.0);
            self.last_pick = 0.14;
        }
        self.point = noise.at;
        self.age = 0.0;
    }

    // Smell is sampled, never homing. One inhalation buys a short step
    // in a rough direction. It needs a fresh sample to take another.
    fn sniff(&mut self, pos: Vec2, at: Vec2) {
        let d = at - pos;
        let step = (d.length() - 19.0).clamp(0.0, 21.0);
        let angle = (d.to_angle() * 3.0).round() / 3.0;
        self.point = pos + Vec2::from_angle(angle) * step;
        self.samples = 0;
        self.enter(Phase::Sniff);
    }

    fn clip(&self) -> &'static str {
        match self.phase {
            Phase::Rest => "idle",
            Phase::Roam => "roam",
            Phase::Sniff => "sniff",
            Phase::Creep => "creep",
            Phase::Rake => "rake",
            Phase::Retreat => "retreat",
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
    if grounded && vy > 0.0 { (Vec2::Y * vy, delta.x / (duration - DT), duration) } else { (Vec2::new(delta.x / duration, vy), 0.0, duration) }
}

// Release the ceiling downwards before driving sideways. The ground
// trajectory would first arc into the roof and catch on the next lip.
fn drop_from_roof(delta: Vec2, gravity: f32) -> (Vec2, f32, f32) {
    let away = 175.0;
    let g = gravity.max(1.);
    let fall = ((away * away + 2. * g * (-delta.y).max(0.)).sqrt() - away) / g;
    let duration = (fall.max(delta.x.abs() / 540. + DT).clamp(0.12, 0.34) / DT).ceil() * DT;
    let vy = (delta.y / duration + g * 0.5 * (duration + DT)).clamp(-320., -away);
    (Vec2::Y * vy, delta.x / (duration - DT), duration)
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
        (Entity, &mut Hollow, &mut Kinematics, &mut Controls, &mut Animator, &MoveStats, &Creature, &mut Way, &Health),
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
    mut picks: MessageReader<crate::hands::PickStrike>,
    mut hits: MessageWriter<Hit>,
) {
    if hunters.is_empty() {
        audio.p0().clear();
        landings.clear();
        blows.clear();
        blasts.clear();
        alerts.clear();
        picks.clear();
        return;
    }
    let mut noises: Vec<_> = audio.p0().read().filter_map(Noise::sound).collect();
    noises.extend(picks.read().map(|p| Noise { at: p.from, range: if p.hard { 365.0 } else { 230.0 }, pick: true, step: false }));
    noises.extend(blasts.read().map(|b| Noise::impact(b.at, 270.0 + b.radius * 12.0)));
    noises.extend(alerts.read().map(|a| Noise::impact(a.at, a.reach)));
    let mut hurt = Vec::new();
    for f in blows.read().filter(|f| f.dealt > 0.0) {
        noises.push(Noise::impact(f.at, 254.0));
        if hunters.contains(f.target) {
            hurt.push((f.target, f.at - f.dir * 18.0, f.dealt));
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
        let Hollow { hearing, reach, windup, damage, scent, mind: m } = &mut *hollow;
        let k = &mut *k;
        let pos = k.body.pos;
        use Phase::*;
        let jumping = c.0.jump;
        c.0 = default();
        m.time += DT;
        m.age += DT;
        m.agitated -= DT;
        m.retreat_cd -= DT;
        m.last_pick -= DT;
        m.confidence = (m.confidence - DT * 0.11).max(0.0);
        let frantic = hp.hp < hp.max * 0.32;
        let cling = k.loco.clinging();
        let held = k.loco.grounded() || cling.is_some();
        let stunned = k.loco.state == platypus_physics::MoveState::Stunned;
        let receptive = matches!(m.phase, Rest | Roam | Listen | Follow | Search | Sniff | Creep);

        if let Some((_, from, dealt)) = hurt.iter().filter(|(e, _, _)| *e == entity).max_by(|a, b| a.2.total_cmp(&b.2)) {
            // A light tap no longer sends the animal back to listening.
            // Its own ballistic launch also uses the stunned move state.
            m.agitated = 2.9;
            if (stunned && m.phase != Leap || *dealt >= 32.0) && m.retreat_cd <= 0.0 && !frantic {
                m.point = *from;
                m.retreat_cd = 3.6;
                m.enter(Retreat);
            } else if receptive {
                m.point = *from;
                m.age = 0.0;
                m.enter(Follow);
            }
        } else if receptive {
            let loudest = noises
                .iter()
                .filter_map(|n| {
                    let d = pos.distance(n.at);
                    if d > n.range * *hearing {
                        return None;
                    }
                    // A shallow ledge can block the straight ray along the floor.
                    // A second path above the stones still respects thick walls.
                    let mut walls = wall_thickness(&sim, pos, n.at);
                    if walls > 1 && n.pick {
                        let mid = pos.lerp(n.at, 0.5) + Vec2::Y * 13.0;
                        walls = walls.min(wall_thickness(&sim, pos, mid) + wall_thickness(&sim, mid, n.at));
                    }
                    let mut strength = n.strength(d, walls, *hearing);
                    if strength <= 0. && n.overhead(n.at - pos, 0, *hearing) > 0. {
                        // The ordinary sound ray stops counting at seven
                        // samples. Measure the short vibration path in cells.
                        let dir = (n.at - pos) / d;
                        let depth = (1..d.ceil() as u32)
                            .filter(|i| {
                                let q = pos + dir * (*i as f32);
                                sim.world.is_solid(platypus_sim::CellPos::from_world(q.x, q.y))
                            })
                            .take(49)
                            .count();
                        strength = n.overhead(n.at - pos, depth as u32, *hearing);
                    }
                    (strength > 0.0).then_some((*n, strength))
                })
                .max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((n, _)) = loudest {
                m.hear(n);
                if n.step && pos.distance(n.at) <= 122. && m.phase == Listen {
                    m.enter(Follow);
                }
            } else if !matches!(m.phase, Listen | Follow | Creep | Sniff) {
                let closest = living
                    .iter()
                    .filter_map(|(_, b, _, health)| {
                        let at = b.body.pos;
                        let d = at.distance(pos);
                        let radius = *scent * if health.hp < health.max * 0.65 { 1.4 } else { 1.0 };
                        (d < radius && unwalled(&sim, pos, at)).then_some((d, at))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((d, at)) = closest {
                    // Player separation stops a planted animal around 34
                    // cells away. It can reach with a forearm at that gap.
                    let sampled = m.phase == Search && m.samples == 2;
                    let overhead = cling == Some(Vec2::Y) && (at.x - pos.x).abs() < 19. && at.y < pos.y;
                    if d < 23.0 || (sampled || m.agitated > 0.0) && (d < 36.0 || overhead) {
                        m.samples = 0;
                        m.point = at;
                        m.age = 0.0;
                        m.enter(Follow);
                    } else {
                        m.sniff(pos, at);
                    }
                }
            }
        }

        if !matches!(m.phase, Rest | Roam) || !(k.loco.contacts.wall_left || k.loco.contacts.wall_right) {
            m.descending = false;
        }
        let to = m.point - pos;
        if !matches!(m.phase, Rest | Roam | Leap | Recover | Retreat) {
            c.0.aim = m.point;
            if to.x.abs() > 1.0 {
                k.loco.facing = to.x.signum();
            }
        }
        if matches!(m.phase, Listen | Search) {
            m.tall = k.loco.grounded()
                && [-9.0, 0.0, 9.0].into_iter().all(|x| {
                    let at = pos + Vec2::X * x;
                    unwalled(&sim, at, at + Vec2::Y * 46.0)
                });
        }
        let mut walk = None;
        match m.phase {
            Rest if m.time > 2.1 + 0.36 * (m.trips % 4) as f32 => {
                // Vary its route between excursions, independent of prey.
                m.trips += 1;
                if m.patrol == 0.0 {
                    m.patrol = k.loco.facing;
                }
                if m.trips.is_multiple_of(3) {
                    m.patrol = -m.patrol;
                }
                m.enter(Roam);
            }
            Roam | Retreat => {
                let fleeing = m.phase == Retreat;
                if fleeing {
                    m.patrol = if to.x > 0.0 { -1.0 } else { 1.0 };
                }
                let contact = k.loco.contacts;
                let speed = if fleeing {
                    1.0
                } else if m.time < 0.69 {
                    0.28
                } else if m.time < 0.91 {
                    0.0
                } else {
                    0.89
                };
                if !fleeing && m.time >= 0.91 && m.time < 0.91 + DT {
                    sound.write(PlaySound::at("hollow_scrape", pos));
                }
                // Trace the inside corner in both directions. Once committed
                // downward, keep going until grounded, even across a rest.
                if !fleeing && cling == Some(Vec2::Y) && (contact.wall_left && m.patrol < 0. || contact.wall_right && m.patrol > 0.) {
                    m.descending = true;
                }
                if m.descending && !fleeing && (contact.wall_left || contact.wall_right) {
                    let away = if contact.wall_right { -1. } else { 1. };
                    m.patrol = away;
                    c.0.move_x = away * speed;
                    if contact.ground {
                        m.descending = false;
                    } else {
                        c.0.move_y = -speed;
                    }
                } else if contact.ceiling || cling == Some(Vec2::Y) {
                    if contact.wall_left {
                        m.patrol = 1.0;
                    }
                    if contact.wall_right {
                        m.patrol = -1.0;
                    }
                    c.0.move_x = m.patrol * speed;
                } else {
                    c.0.move_x = m.patrol * speed;
                    if contact.wall_left && m.patrol < 0.0 || contact.wall_right && m.patrol > 0.0 || cling.is_some() {
                        c.0.move_y = speed;
                    }
                }
                if m.time > (if fleeing { 0.64 } else { 2.02 }) && (!m.descending || fleeing || m.time > 3.) {
                    m.enter(if fleeing { Search } else { Rest });
                }
            }
            Sniff => {
                if m.samples < 2 && m.time >= 0.10 + 0.32 * m.samples as f32 {
                    sound.write(PlaySound::at("hollow_sniff", pos).pitch(if m.samples == 0 { 0.88 } else { 1.16 }));
                    m.samples += 1;
                }
                if m.time > 0.74 {
                    m.enter(Creep);
                }
            }
            Creep => {
                if to.length() < 3.0 || m.time > 0.88 {
                    m.enter(Search);
                } else {
                    // Short scent steps need finer control than a path node.
                    c.0.move_x = (to.x / 6.0).clamp(-1., 1.) * 0.19;
                    if cling.is_some() {
                        c.0.move_y = (to.y / 6.0).clamp(-1., 1.) * 0.19;
                    }
                }
            }
            Listen => {
                if m.answer && m.knocks < 2 && m.time >= 0.80 + 0.26 * m.knocks as f32 {
                    sound.write(PlaySound::at("hollow_knock", pos).pitch(if m.knocks == 0 { 0.9 } else { 1.05 }));
                    m.knocks += 1;
                }
                if m.time > if m.answer { 1.32 - m.confidence * 0.21 } else { 0.52 } {
                    m.enter(Follow);
                }
            }
            Follow => {
                let aim = m.point - to.normalize_or_zero() * 6.0;
                // Its head can see over a lip while the hips are still
                // pressed to the face. Keep climbing until the whole
                // body rounds the edge before launching across it.
                let lip = cling.is_some_and(|face| face.x * to.x > 0.)
                    && !k.loco.contacts.ceiling && to.y > -k.body.half.y;
                if m.age > 4.5 {
                    m.enter(Search);
                } else if lip {
                    c.0.move_x = to.x.signum();
                    c.0.move_y = 1.;
                } else if held && to.length() <= *reach && unwalled(&sim, pos, aim) {
                    m.direction = to.normalize_or(Vec2::X * k.loco.facing);
                    if to.length() < 38.0 && k.loco.grounded() {
                        m.swing = !m.swing;
                        m.enter(Rake);
                        sound.write(PlaySound::at("hollow_rake", pos));
                    } else {
                        m.enter(Coil);
                        sound.write(PlaySound::at("hollow_breath", pos));
                    }
                } else {
                    walk = Some(if frantic { 1.17 } else { 1.0 });
                }
            }
            Coil => {
                let delay = *windup
                    * if frantic {
                        0.65
                    } else if m.agitated > 0.0 {
                        0.81
                    } else {
                        1.0
                    };
                if m.time >= delay && !stunned {
                    let phys = tempo.apply(&stats.0, false);
                    let gravity = phys.gravity * phys.fall_gravity;
                    let (start, launch_x, t) =
                        if cling == Some(Vec2::Y) { drop_from_roof(to, gravity) } else { spring(to, gravity, k.loco.grounded()) };
                    m.launch_x = launch_x;
                    k.loco.knock(&mut k.body, start, t);
                    m.flight = t;
                    m.enter(Leap);
                    sound.write(PlaySound::at("hollow_cry", pos));
                }
            }
            Leap | Rake => {
                let rake = m.phase == Rake;
                if !rake && m.launch_x != 0.0 {
                    k.body.vel.x = std::mem::take(&mut m.launch_x);
                }
                let dir = m.direction;
                let paw = pos + dir * if rake { 19.0 } else { 24.0 };
                let struck = living.iter().find(|(_, b, ..)| {
                    (!rake || (0.175..0.30).contains(&m.time)) && claw(paw, b.body.pos, b.body.half) && unwalled(&sim, pos, b.body.pos)
                });
                if let Some((target, b, ..)) = struck {
                    hits.write(Hit {
                        by: Some(entity),
                        target: *target,
                        damage: if rake { 13.0 } else { *damage },
                        harm: Harm::Slash,
                        knock: dir * if rake { 110.0 } else { 185.0 } + Vec2::Y * 68.0,
                        stun: 0.12,
                        at: paw.lerp(b.body.pos, 0.35),
                        dir,
                        weight: 0.89,
                        crit: false,
                    });
                    m.point = b.body.pos;
                    m.age = 0.0;
                    m.agitated = 2.1;
                }
                let ended = if rake {
                    m.time >= 0.34
                } else {
                    m.time >= m.flight || (m.time > 0.05 && k.body.vel.x.abs() < 2.0 && to.x.abs() > 9.0 && dir.x.abs() > 0.35)
                };
                if struck.is_some() || ended {
                    k.body.vel.x *= 0.24;
                    m.rake_end = if rake { m.time } else { 0.0 };
                    m.landed = struck.is_some();
                    m.enter(Recover);
                }
            }
            Recover => {
                let delay = if m.landed { 0.30 } else { 0.79 };
                if m.time > delay * if frantic { 0.72 } else { 1.0 } {
                    // One follow-up at the point of contact. No player lock.
                    m.enter(if m.landed { Follow } else { Search });
                }
            }
            Search if m.time > 1.4 => {
                m.samples = 0;
                m.enter(Rest);
            }
            _ => {}
        }
        if let Some(pace) = walk {
            let goal = m.point - Vec2::Y * k.body.half.y;
            // A stale climb step can press back into the wall at its
            // foot. Walk away as soon as the floor to the sound is clear.
            let contact = k.loco.contacts;
            let wall = if contact.wall_left {
                -1.
            } else if contact.wall_right {
                1.
            } else {
                0.
            };
            // After a jump into a shaft the navigation grid can ask for
            // another jump from the wall. A clinging animal already has
            // purchase there. Keep going while the shaft is open above.
            let climbing = wall != 0.
                && to.y > 13.
                && !contact.ceiling
                && (!contact.ground || to.x * wall > 0.)
                && [-0.85, 0., 0.85].iter().all(|dx| {
                    let at = pos + Vec2::new(dx * k.body.half.x, k.body.half.y - 1.);
                    unwalled(&sim, at, at + Vec2::Y * 10.)
                });
            if climbing {
                c.0.move_x = wall * pace;
                c.0.move_y = pace;
            } else if k.loco.grounded()
                && crate::creatures::brain::way::straight(&sim.world, pos - Vec2::Y * k.body.half.y, goal, k.body.half, stats.0.step_height as f32, &anim.def.dread(), false)
            {
                c.0.move_x = to.x.signum() * pace;
            } else if let Some(s) = ways.steer(&sim.world, &defs, &tempo, creature, k, &mut way, goal, false, sim.world.tick()) {
                c.0.move_x = s.move_x * pace;
                c.0.move_y = s.move_y * pace;
                c.0.jump = (s.jump || jumping && s.hold) && pace > 0.5;
            } else {
                c.0.move_x = (to.x / 9.0).clamp(-1.0, 1.0) * pace;
                c.0.move_y = if to.y.abs() > 12.0 { to.y.signum() * pace } else { 0.0 };
            }
        }
        let clip = match m.clip() {
            "roam" | "creep" | "retreat" => "crawl",
            "sniff" => "low",
            "rake" => "leap",
            clip => clip,
        };
        if anim.force.as_deref() != Some(clip) {
            anim.play(clip);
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
    fn nose_gives_one_short_step_and_noise_takes_priority() {
        let mut m = Mind::default();
        let pos = Vec2::new(92., 13.);
        m.sniff(pos, pos + Vec2::new(-48., 6.));
        assert_eq!(m.phase, Phase::Sniff);
        assert!(m.point.x < pos.x && (pos.distance(m.point) - 21.).abs() < 0.01);
        let decoy = Noise::impact(pos + Vec2::X * 80., 290.);
        m.enter(Phase::Creep);
        m.hear(decoy);
        assert_eq!(m.phase, Phase::Listen);
        assert_eq!(m.point, decoy.at);
    }

    #[test]
    fn sniff_has_two_distinct_inhales_and_no_upright_listening() {
        let mut h = Hollow::default();
        h.mind.sniff(Vec2::ZERO, Vec2::X * 40.);
        for (t, expected) in [(0., 0.), (0.21, 1.), (0.37, 0.), (0.53, 1.), (0.74, 0.)] {
            h.mind.time = t;
            let pose = h.posture();
            assert!((pose.sniff - expected).abs() < 0.025);
            assert_eq!(pose.rise, 0.);
        }
    }

    #[test]
    fn vibrations_and_impact_count_as_one_stroke() {
        let mut m = Mind::default();
        let pick = Noise::sound(&PlaySound::at("mine_stone", Vec2::X * 45.)).unwrap();
        m.hear(pick);
        m.hear(pick);
        assert_eq!(m.confidence, 0.34);
        m.last_pick = 0.;
        m.hear(pick);
        assert!(m.confidence > 0.6);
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
    fn roof_release_clears_a_lip_before_claws_reach_the_miner() {
        let gravity = 2640.;
        for x in [-67., 0., 67.] {
            let target = Vec2::new(x, -32.);
            let (mut v, vx, flight) = drop_from_roof(target, gravity);
            let mut pos = Vec2::ZERO;
            let mut hit = false;
            for i in 0..(flight / DT).round() as usize {
                v.y -= gravity * DT;
                pos += v * DT;
                if i == 0 {
                    assert!(pos.y < -3.5 && pos.x == 0.);
                }
                v.x = vx;
                hit |= claw(pos + target.normalize() * 24., target, Vec2::new(5.5, 14.5));
            }
            assert!(hit);
        }
    }

    #[test]
    fn only_local_overhead_steps_transmit_through_the_roof() {
        let noise = Noise::impact(Vec2::ZERO, 220.);
        let step = Noise { step: true, ..noise };
        let near = Vec2::new(10., 90.);
        assert!(step.overhead(near, 42, 1.) > 0.);
        assert!(step.overhead(near, 60, 1.) <= 0.);
        assert!(step.overhead(-near, 1, 1.) <= 0.);
        assert!(step.overhead(Vec2::new(110., 30.), 12, 1.) <= 0.);
        assert!(noise.overhead(near, 38, 1.) <= 0.);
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
