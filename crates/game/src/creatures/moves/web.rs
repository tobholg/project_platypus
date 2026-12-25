//! Silk: a move's `Web` act. A strand shot from the creature's spinnerets
//! (a point on its body: the spider turns its back and rears its abdomen
//! at you, `Rear::away`) at where its target will be, a little ahead of
//! them; it flies straight, out to its reach, only along a clear line
//! (the move's `line`). It sticks to its target and nothing else (a dash's
//! untouchable moment slips it), yanks them off their feet, and they're
//! reeled in to its jaws (`Tugged`: they can pull against it) for the
//! move's next phase, its bite. A dash, a blade across the strand or into
//! the spider, rock between them, or the spider struck senseless breaks
//! it. Missed, it lands where it hits (a little cobweb where it sticks)
//! or droops from the end of its reach.
//!
//! A `wrap` is the other thing it does with it: a wad of web, flung, that
//! wraps up who it strikes (`body::webbed`) and holds them there a couple of
//! seconds, or till they've fought it off.
//!
//! Either, struck in the air (a blade swung at it as it gets to them, a shot
//! or a spell through it), or cut the moment it catches, is parried, and a
//! thrown net (`nets`) as they are: it's gone, and its spider staggers (`Parried`). Fire
//! does more: it runs back along the silk (`Strand::fuse`) and singes it.
//!
//! What cuts a strand: a blade, an arrow, a bolt or a blast across it, or
//! any blow to its spider from who it holds.
//!
//! A strand is a thing of its own, its spider's (`by`): the move only
//! shoots it and reads how it's doing (`Hold`), and lets go of it as its
//! phase ends; let go, it's cut loose from the spinnerets, droops a
//! moment, fading, and is gone.

use bevy::prelude::*;
use serde::Deserialize;

use super::Quarry;
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprite, CanvasSprites};
use crate::creatures::body::legs::Legs;
use crate::creatures::{Kinematics, Tugged};
use crate::world::{ChunkLoader, SimWorld};

const DT: f32 = super::DT;
/// Aimed this share of the way to where they'll be (ahead of them a little:
/// keep going and it falls behind, stop or turn and it's on you).
const LEAD: f32 = 0.5;
/// Sticks to what its tip passes this near (cells, from their box).
const STICK: f32 = 2.0;
/// Reeled in no slower than this (cells/s), however near. Caught, the
/// first yank: toward its jaws and up off their feet (cells/s); held up a
/// moment (a step, a rise), a hop up over it.
const REEL_LEAST: f32 = 240.0;
const YANK: (f32, f32) = (240.0, 110.0);
const HOP: f32 = 170.0;
/// Let go, a strand still in the air falls this fast (cells/s²), and it's
/// gone after this long (s).
const FALL: f32 = 260.0;
const FADE: f32 = 0.7;
/// A little cobweb where a strand sticks to the rock (cells across).
const COBWEB: i32 = 2;
/// Caught, the strand snaps taut this long before it hauls (s), and at its
/// jaws they're held this long before it's let go for the bite: the moments
/// to cut it.
const TAUT: f32 = 0.14;
const JAWS: f32 = 0.14;
/// Parried, the spider's thrown back this hard (cells/s, away and up), and
/// does nothing for this long (s).
const STAGGER: (f32, f32, f32) = (120.0, 70.0, 0.85);
/// Struck down only once it's this far out (cells): not off its spinnerets.
const OFF: f32 = 12.0;
/// A web that gets to someone as they swing at it is parried: their blade on
/// its way, live, or live this long ago (s). And one cut this soon after it
/// caught them (s; before it hauls).
const PARRY: f32 = 0.06;
const LATE: f32 = 0.12;
/// Fire runs back along the silk this fast (cells/s), and does its spider
/// this much, setting this much of it alight.
const FUSE: f32 = 420.0;
const SINGE: (f32, f32) = (10.0, 0.3);
/// And where a wad does.
const SPLAT: i32 = 5;
/// A shot this near a strand cuts it (cells).
const CUTS: f32 = 3.5;
/// A spell cast as near along it as this (a cosine: 20 degrees) does too.
const ALONG: f32 = 0.94;

/// A `Web` act, as moves.ron writes it.
#[derive(Clone, Debug, Deserialize)]
pub struct Web {
    /// Shot from here on its body (cells from its grip, facing right, y
    /// up: its spinnerets), `speed` cells/s, out to `reach` cells.
    pub from: (f32, f32),
    pub speed: f32,
    pub reach: f32,
    /// Caught, they're reeled in to a point `at` cells toward them (its
    /// jaws) in about `reel` s, till they're within `near` of it.
    pub at: f32,
    pub reel: f32,
    #[serde(default = "near")]
    pub near: f32,
    /// A wad, not a strand: it holds who it strikes this long (s).
    #[serde(default)]
    pub wrap: f32,
}

fn near() -> f32 {
    6.0
}

/// A strand of silk out: whose, at whom, where it's from and to (the
/// world), and how it's doing.
#[derive(Component, Clone, Debug)]
pub struct Strand {
    def: Web,
    by: Entity,
    target: Entity,
    pub root: Vec2,
    pub tip: Vec2,
    /// Its tip last tick (drawn between), its flight, how far it's flown.
    was: Vec2,
    vel: Vec2,
    flown: f32,
    /// How fast it reels them in (set as it catches them), the nearest
    /// it's had them to its jaws, and how long they've come no nearer.
    reel: f32,
    closest: f32,
    stall: f32,
    /// Since it caught them, and held at its jaws for (s).
    caught: f32,
    held: f32,
    pub hold: Hold,
    /// What broke its catch free, if anything did (a readout).
    pub freed: Option<&'static str>,
    /// Alight: a flame runs back along it from its tip to its spider.
    pub fuse: bool,
    /// Let go: on something (it doesn't fall), and how long ago.
    landed: bool,
    gone: f32,
}

/// A web struck out of the air: whose, by whom.
#[derive(Message, Clone, Copy, Debug)]
pub struct Parried {
    pub spider: Entity,
    pub by: Entity,
}

/// Fire's run all the way back along a web: whose, whose fire, where.
#[derive(Message, Clone, Copy, Debug)]
pub struct Singed {
    pub spider: Entity,
    pub by: Entity,
    pub at: Vec2,
    pub dir: Vec2,
}

/// Its spider staggers, parried: thrown back, and nothing from it for a
/// while; singed, it's burnt.
#[allow(clippy::type_complexity)]
pub(crate) fn stagger(
    mut commands: Commands,
    time: Res<Time>,
    coatings: Res<crate::creatures::body::elements::Coatings>,
    (mut parried, mut singed): (MessageReader<Parried>, MessageReader<Singed>),
    mut spiders: Query<(&mut Kinematics, &mut super::Moves)>,
    them: Query<&Kinematics, Without<super::Moves>>,
    burns: Query<(&crate::creatures::Health, Option<&crate::creatures::body::elements::Coated>)>,
    mut hits: MessageWriter<crate::combat::Hit>,
) {
    for s in singed.read() {
        hits.write(crate::combat::Hit { by: Some(s.by), target: s.spider, damage: SINGE.0, harm: crate::creatures::Harm::Fire, knock: s.dir * 60.0, stun: 0.2, at: s.at, dir: s.dir, weight: 0.8, crit: false });
        if let Ok((h, coated)) = burns.get(s.spider) {
            crate::creatures::body::elements::catch_fire(&mut commands, s.spider, h, coated, &coatings, SINGE.1);
        }
    }
    for p in parried.read() {
        let Ok((mut k, mut moves)) = spiders.get_mut(p.spider) else { continue };
        let from = them.get(p.by).map_or(k.body.pos - Vec2::X * k.loco.facing, |t| t.body.pos);
        let way = (k.body.pos.x - from.x).signum();
        let k = &mut *k;
        k.loco.knock(&mut k.body, Vec2::new(way * STAGGER.0, STAGGER.1), STAGGER.2);
        moves.reel_till(time.elapsed_secs() + STAGGER.2 + 0.1);
    }
}

/// A net of web thrown (a phase spider's, a spell) is parried as a wad is: a
/// blade on it, or swung as it gets to them; a shot or fire through it.
#[allow(clippy::type_complexity)]
pub(crate) fn nets(
    mut commands: Commands,
    blades: Res<crate::combat::LiveBlades>,
    spells: Query<(Entity, &crate::magic::Spell)>,
    arrows: Query<(&crate::archery::Arrow, &Transform)>,
    swingers: Query<(Entity, &Kinematics, &crate::combat::Swing, &crate::creatures::Team)>,
    teams: Query<&crate::creatures::Team>,
    owners: Query<Entity, With<super::Moves>>,
    mut parried: MessageWriter<Parried>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut trauma: ResMut<crate::fx::Trauma>,
) {
    for (e, net) in spells.iter().filter(|(_, s)| s.silk() && owners.contains(s.caster())) {
        let (at, vel) = net.flight();
        let (a, b) = (at - vel * DT, at + vel * DT);
        let near = |p: Vec2| p.distance(a + (b - a) * ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0)) <= CUTS;
        let ours = |who: Entity| teams.get(who).is_ok_and(|t| t.hunted());
        let swung = swingers.iter().find(|(_, k, s, t)| t.hunted() && s.coming() && k.loco.facing * vel.x < 0.0 && ((k.body.pos - at).abs() - k.body.half).max(Vec2::ZERO).length() <= STICK + vel.length() * DT).map(|s| s.0);
        let shot = arrows.iter().find(|(w, t)| w.flying() && ours(w.shooter()) && near(t.translation.truncate())).map(|(w, _)| (w.shooter(), w.burning()));
        let shot = shot.or_else(|| spells.iter().find(|(o, s)| *o != e && ours(s.caster()) && near(s.at())).map(|(_, s)| (s.caster(), s.fire())));
        let cut = blades.0.iter().find(|bl| ours(bl.who) && bl.cells.iter().any(|c| near(*c))).map(|bl| bl.who);
        let by = match (cut, shot) {
            (Some(who), _) => (who, false),
            (None, Some(s)) => s,
            (None, None) => match swung {
                Some(who) => (who, false),
                None => continue,
            },
        };
        commands.entity(e).try_despawn();
        sounds.write(crate::sound::PlaySound::at("parry", at).pitch(1.15));
        sounds.write(crate::sound::PlaySound::at("snap", at).pitch(1.8).volume(0.8));
        sparks.emit(&shreds(!by.1), 26, at, -vel.normalize_or_zero(), Vec2::ZERO);
        trauma.0 = (trauma.0 + 0.15).min(1.0);
        parried.write(Parried { spider: net.caster(), by: by.0 });
    }
}

/// How a strand's doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    /// Flying.
    Out,
    /// Stuck to them, reeling them in.
    Caught(Entity),
    /// Reeled in to its jaws (its bite's next).
    Reeled(Entity),
    /// Missed (it landed, or flew its reach), broken free of, or let go:
    /// slack, fading.
    Spent { missed: bool },
}

impl Strand {
    /// How fast it flies (cells/s).
    pub fn pace(&self) -> f32 {
        self.def.speed
    }

    /// Let go (the move's done with it).
    pub fn let_go(&mut self) {
        if !matches!(self.hold, Hold::Spent { .. }) {
            self.hold = Hold::Spent { missed: false };
            self.vel = Vec2::ZERO;
        }
    }

    /// Whose it is.
    pub fn by(&self) -> Entity {
        self.by
    }
}

/// Where its spinnerets are: on its body as its legs carry it, or (no
/// legs, none drawn yet) beside its middle as it faces.
fn spinnerets(def: &Web, k: &Kinematics, legs: Option<&Legs>) -> Vec2 {
    let plain = k.body.pos + Vec2::new(def.from.0 * k.loco.facing, def.from.1);
    legs.map(|l| l.on_body(Vec2::new(def.from.0, def.from.1))).filter(|p| p.distance(k.body.pos) < 80.0).unwrap_or(plain)
}

/// A strand shot by `by` at `at`, from its spinnerets: toward where
/// they'll be when it gets there, a share of the way (`LEAD`).
pub(super) fn shoot(def: &Web, by: Entity, k: &Kinematics, legs: Option<&Legs>, at: &Quarry) -> Strand {
    let root = spinnerets(def, k, legs);
    let flight = root.distance(at.pos) / def.speed.max(1.0);
    let aim = (at.pos + at.vel * flight * LEAD - root).normalize_or(Vec2::X * k.loco.facing);
    Strand { def: def.clone(), by, target: at.e, root, tip: root, was: root, vel: aim * def.speed, flown: 0.0, reel: 0.0, closest: f32::MAX, stall: 0.0, caught: 0.0, held: 0.0, hold: Hold::Out, freed: None, fuse: false, landed: false, gone: 0.0 }
}

/// Each strand, a tick: flown on (stuck to its target, or landed), its
/// catch reeled in (or broken free of), or, let go, falling and fading.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fly(
    mut commands: Commands,
    sim: Res<SimWorld>,
    blades: Res<crate::combat::LiveBlades>,
    mut dashed: MessageReader<crate::combat::Dashed>,
    (mut hits, mut blasts, mut wraps, mut casts): (MessageReader<crate::combat::Hit>, MessageReader<crate::fx::Explosion>, MessageWriter<crate::creatures::body::webbed::Wrapped>, MessageReader<crate::magic::SpellCastFired>),
    (arrows, bolts, teams): (Query<(&crate::archery::Arrow, &Transform)>, Query<&crate::magic::Spell>, Query<&crate::creatures::Team>),
    mut strands: Query<(Entity, &mut Strand)>,
    bodies: Query<(&Kinematics, Option<&Legs>, Has<crate::combat::Invulnerable>)>,
    (swings, mut lately): (Query<&crate::combat::Swing>, Local<std::collections::HashMap<Entity, f32>>),
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut recoils: MessageWriter<crate::combat::Recoil>,
    (mut parried, mut singed, mut sparks, mut trauma): (MessageWriter<Parried>, MessageWriter<Singed>, ResMut<crate::vfx::Sparks>, ResMut<crate::fx::Trauma>),
    book: Res<crate::magic::Spellbook>,
) {
    let dashers: Vec<Entity> = dashed.read().map(|d| d.0).collect();
    // (Whose blades have been live, and how long ago.)
    lately.retain(|_, ago| {
        *ago += DT;
        *ago <= PARRY
    });
    lately.extend(blades.0.iter().map(|b| (b.who, 0.0)));
    // (Swinging at what comes at them along `way`.)
    let meets = |who: Entity, k: &Kinematics, way: Vec2| (lately.contains_key(&who) || swings.get(who).is_ok_and(|s| s.coming())) && (k.loco.facing * way.x < 0.0 || way.x.abs() < way.y.abs() * 0.5);
    let struck_by: Vec<(Entity, Entity)> = hits.read().filter(|h| h.damage > 0.0).filter_map(|h| Some((h.target, h.by?))).collect();
    let blasts: Vec<(Vec2, f32)> = blasts.read().map(|b| (b.at, b.radius)).collect();
    // (Rays, jets and lightning are there at once: whose, from where, which
    // way, whether it's fire.)
    let hot = |i: usize| book.spells.get(i).is_some_and(|s| s.element == Some(crate::magic::spells::Element::Fire));
    let rays: Vec<(Entity, Vec2, Vec2, bool)> = casts.read().map(|c| (c.by, c.from, (c.toward - c.from).normalize_or_zero(), hot(c.spell))).collect();
    // (What's been shot by one a spider hunts: its way this tick, whether
    // it's fire.)
    let ours = |e: Entity| teams.get(e).is_ok_and(|t| t.hunted());
    let shots: Vec<(Vec2, Vec2, bool)> = if strands.is_empty() {
        Vec::new()
    } else {
        let arrows = arrows.iter().filter(|(a, _)| a.flying() && ours(a.shooter())).map(|(a, t)| (t.translation.truncate(), a.vel, a.burning()));
        arrows.chain(bolts.iter().filter(|b| ours(b.caster())).map(|b| (b.at(), b.flight().1, b.fire()))).map(|(p, v, hot)| (p - v * DT, p, hot)).collect()
    };
    // (What went through it, if anything did: whether that was fire.)
    let shot_through = |a: Vec2, b: Vec2| -> Option<bool> {
        let off = |p: Vec2| {
            let ab = b - a;
            p.distance(a + ab * ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0))
        };
        shots.iter().find(|(p, q, _)| (0..=6).any(|i| off(p.lerp(*q, i as f32 / 6.0)) < CUTS)).map(|s| s.2).or_else(|| blasts.iter().any(|(p, r)| off(*p) < *r).then_some(false))
    };
    let solid = |p: Vec2| sim.world.is_solid(platypus_sim::CellPos::from_world(p.x, p.y));
    for (me, mut s) in &mut strands {
        let s = &mut *s;
        s.was = s.tip;
        // (From its spinnerets, till it's let go: then it's cut loose
        // there. Its spider gone, it's let go.)
        let spider = bodies.get(s.by).ok();
        match spider {
            _ if matches!(s.hold, Hold::Spent { .. }) => {}
            Some((k, legs, _)) => s.root = spinnerets(&s.def, k, legs),
            None => s.let_go(),
        }
        // Struck out of the air: by what (whether it's fire).
        let struck_down = (s.hold == Hold::Out && s.flown > OFF)
            .then(|| {
                let (a, b) = (s.was - s.vel * DT, s.tip + s.vel * DT);
                let there = bodies.get(s.target).is_ok_and(|(k, ..)| ((k.body.pos - s.tip).abs() - k.body.half).max(Vec2::ZERO).length() <= STICK + s.vel.length() * DT && meets(s.target, k, s.vel));
                there.then_some(false).or_else(|| blades.across(a, b, s.by).map(|_| false)).or_else(|| shot_through(s.was, s.tip)).or_else(|| rays.iter().find(|(by, from, way, _)| *by == s.target && way.dot((s.tip - *from).normalize_or_zero()) > ALONG).map(|r| r.3))
            })
            .flatten();
        match s.hold {
            // (Parried.)
            Hold::Out if let Some(fire) = struck_down => {
                sounds.write(crate::sound::PlaySound::at("parry", s.tip).pitch(1.15));
                sounds.write(crate::sound::PlaySound::at("snap", s.tip).pitch(1.8).volume(0.8));
                sparks.emit(&shreds(!fire), 26, s.tip, -s.vel.normalize_or_zero(), Vec2::ZERO);
                trauma.0 = (trauma.0 + 0.15).min(1.0);
                parried.write(Parried { spider: s.by, by: s.target });
                (s.hold, s.fuse) = (Hold::Spent { missed: true }, fire);
                s.freed = Some(if fire { "burnt down" } else { "struck down" });
                s.vel *= 0.1;
            }
            Hold::Out => {
                let step = s.vel * DT;
                let n = (step.length() / 1.5).ceil().max(1.0) as i32;
                let quarry = bodies.get(s.target).ok().filter(|(_, _, safe)| !safe).map(|(k, ..)| (k.body.pos, k.body.half));
                let (start, mut next) = (s.tip, None);
                for i in 1..=n {
                    let p = start + step * (i as f32 / n as f32);
                    // (Only its target: it passes over anything else.)
                    if let Some((tp, th)) = quarry
                        && ((tp - p).abs() - th).max(Vec2::ZERO).length() <= STICK
                    {
                        s.tip = p;
                        next = Some(Hold::Caught(s.target));
                        break;
                    }
                    if solid(p) {
                        next = Some(Hold::Spent { missed: true });
                        break;
                    }
                    s.tip = p;
                }
                s.flown += step.length();
                match next {
                    Some(Hold::Caught(who)) if s.def.wrap > 0.0 => {
                        wraps.write(crate::creatures::body::webbed::Wrapped { who, secs: s.def.wrap });
                        s.hold = Hold::Spent { missed: false };
                        s.gone = FADE;
                        sounds.write(crate::sound::PlaySound::at("spit", s.tip).pitch(0.5));
                    }
                    Some(Hold::Caught(who)) => {
                        // (About `reel` s in, from where it caught them.)
                        let jaws = jaws(s, spider.map(|b| b.0), s.tip);
                        s.reel = (s.tip.distance(jaws) / s.def.reel.max(0.05)).max(REEL_LEAST);
                        s.hold = Hold::Caught(who);
                        sounds.write(crate::sound::PlaySound::at("spit", s.tip).pitch(0.6).volume(0.8));
                    }
                    Some(_) => {
                        // Landed on rock: a little cobweb where it sticks.
                        s.hold = Hold::Spent { missed: true };
                        s.landed = true;
                        s.vel = Vec2::ZERO;
                        if let Some(web) = sim.world.materials().id("cobweb") {
                            let at = platypus_sim::CellPos::from_world(s.tip.x, s.tip.y);
                            let radius = if s.def.wrap > 0.0 { SPLAT } else { COBWEB };
                            commands.queue(move |world: &mut World| {
                                world.resource_mut::<SimWorld>().queue(platypus_sim::WorldEdit::Paint { center: at, radius, material: web, overwrite: false });
                            });
                        }
                        sounds.write(crate::sound::PlaySound::at("step_dirt", s.tip).pitch(1.6).volume(0.4));
                    }
                    None if s.flown >= s.def.reach => {
                        // (Its reach flown: it droops.)
                        s.hold = Hold::Spent { missed: true };
                        s.vel *= 0.15;
                    }
                    None => {}
                }
            }
            Hold::Caught(who) => {
                let Ok((tk, ..)) = bodies.get(who) else {
                    s.let_go();
                    continue;
                };
                let (tp, th) = (tk.body.pos, tk.body.half);
                s.tip = tp;
                let spider = spider.map(|b| b.0);
                let stunned = spider.is_some_and(|k| k.loco.state == platypus_physics::MoveState::Stunned);
                // Broken free: a dash, a blade across it or into the spider
                // (not its own), rock between, the spider senseless.
                let struck = spider.is_some_and(|k| blades.0.iter().filter(|b| b.who != s.by).any(|b| b.cells.iter().any(|c| ((*c - k.body.pos).abs() - k.body.half).max_element() <= 1.0)));
                let free = if dashers.contains(&who) {
                    Some("a dash")
                } else if stunned {
                    Some("the spider senseless")
                } else if struck || blades.across(s.root, tp, s.by).is_some() {
                    Some("a blade")
                } else if let Some(fire) = shot_through(s.root, tp) {
                    s.fuse = fire;
                    Some("a shot")
                } else if let Some(r) = rays.iter().find(|(by, from, way, _)| *by == who && [Some(s.root), spider.map(|k| k.body.pos)].into_iter().flatten().any(|at| way.dot((at - *from).normalize_or_zero()) > ALONG)) {
                    // (Cast along it, or at the spider.)
                    s.fuse = r.3;
                    Some("a spell")
                } else if struck_by.contains(&(s.by, who)) {
                    Some("a blow to the spider")
                } else if !super::clear(&sim, s.root, tp) {
                    Some("rock between")
                } else {
                    None
                };
                let jaws = jaws(s, spider, tp);
                let was = s.caught;
                s.caught += DT;
                if free.is_some() {
                    s.let_go();
                    s.freed = free;
                    // (Cut as it caught them: parried, all but late.)
                    if was <= LATE && matches!(free, Some("a blade" | "a shot" | "a spell")) {
                        s.freed = Some(if s.fuse { "burnt down" } else { "struck down" });
                        sounds.write(crate::sound::PlaySound::at("parry", tp).pitch(1.15));
                        sparks.emit(&shreds(!s.fuse), 26, tp, (s.root - tp).normalize_or_zero(), Vec2::ZERO);
                        trauma.0 = (trauma.0 + 0.15).min(1.0);
                        parried.write(Parried { spider: s.by, by: who });
                    }
                    commands.entity(who).try_remove::<Tugged>();
                    sounds.write(crate::sound::PlaySound::at("snap", tp).pitch(1.8).volume(0.7));
                } else if s.caught < TAUT {
                    // (Taut, not hauling yet.)
                } else if was < TAUT {
                    // Yanked off their feet.
                    let to = (jaws.x - tp.x).signum();
                    recoils.write(crate::combat::Recoil { who, add: Vec2::new(to * YANK.0, YANK.1) - tk.body.vel, pogo: None, dive: None });
                    sounds.write(crate::sound::PlaySound::at("silk", tp).pitch(1.5));
                } else if s.held >= JAWS {
                    s.hold = Hold::Reeled(who);
                    commands.entity(who).try_remove::<Tugged>();
                } else if s.held > 0.0 || ((jaws - tp).abs() - th).max_element() <= s.def.near {
                    s.held += DT;
                    commands.entity(who).try_insert(Tugged { to: jaws, speed: s.reel, left: 0.1 });
                } else {
                    commands.entity(who).try_insert(Tugged { to: jaws, speed: s.reel, left: 0.1 });
                    // (Held up a moment, not rising: hopped up over it.)
                    let gap = jaws.distance(tp);
                    s.stall = if gap > s.closest - 0.3 { s.stall + DT } else { 0.0 };
                    s.closest = s.closest.min(gap);
                    if s.stall > 0.08 && tk.body.vel.y <= 0.0 {
                        s.stall = 0.0;
                        recoils.write(crate::combat::Recoil { who, add: Vec2::Y * (HOP - tk.body.vel.y), pogo: None, dive: None });
                    }
                }
            }
            Hold::Reeled(who) => {
                if let Ok((tk, ..)) = bodies.get(who) {
                    s.tip = tk.body.pos;
                }
            }
            // Alight: the flame runs back up it, and its spider's singed.
            Hold::Spent { .. } if s.fuse => {
                let Some((k, legs, _)) = spider else {
                    s.fuse = false;
                    continue;
                };
                let to = spinnerets(&s.def, k, legs);
                s.root = to;
                let step = FUSE * DT;
                sparks.trail(&flame(), 4.0, s.tip, (s.tip - to).normalize_or_zero() * FUSE, Vec2::ZERO);
                if s.tip.distance(to) > step {
                    s.tip += (to - s.tip).normalize_or_zero() * step;
                } else {
                    let dir = (to - s.was).normalize_or(Vec2::X);
                    singed.write(Singed { spider: s.by, by: s.target, at: to, dir });
                    sparks.emit(&flame(), 22, to, dir, Vec2::ZERO);
                    sounds.write(crate::sound::PlaySound::at("sizzle", to));
                    commands.entity(me).despawn();
                }
            }
            Hold::Spent { .. } => {
                s.gone += DT;
                if s.gone >= FADE {
                    commands.entity(me).despawn();
                    continue;
                }
                // (Still in the air: it falls till it's on something, its
                // cut end too.)
                if !s.landed {
                    s.vel = s.vel * (1.0 - 3.0 * DT) - Vec2::Y * FALL * DT;
                    let to = s.tip + s.vel * DT;
                    if solid(to) {
                        s.landed = true;
                    } else {
                        s.tip = to;
                    }
                }
                let to = s.root - Vec2::Y * FALL * s.gone * DT;
                if !solid(to) {
                    s.root = to;
                }
            }
        }
    }
}

/// A web parried: bits of silk (`silk`), or burning ones.
fn shreds(silk: bool) -> crate::magic::runes::Emitter {
    let colors = if silk { vec![(255, 255, 255), (226, 226, 220), (170, 172, 180)] } else { vec![(255, 230, 150), (255, 140, 40), (150, 40, 10)] };
    crate::magic::runes::Emitter { count: 0.0, life: (0.2, 0.7), colors, speed: 130.0, spread: 1.4, gravity: 120.0, drag: 2.4, size: 1.3, jitter: 2.0, glow: true }
}

fn flame() -> crate::magic::runes::Emitter {
    crate::magic::runes::Emitter { count: 1.0, life: (0.12, 0.4), colors: vec![(255, 236, 160), (255, 150, 40), (200, 50, 10)], speed: 30.0, spread: 3.1, gravity: -60.0, drag: 2.0, size: 1.4, jitter: 1.5, glow: true }
}

/// Where it reels its catch to: `at` cells from its middle toward them.
fn jaws(s: &Strand, spider: Option<&Kinematics>, them: Vec2) -> Vec2 {
    spider.map_or(s.root, |k| k.body.pos + (them - k.body.pos).normalize_or(Vec2::X * k.loco.facing) * s.def.at)
}

/// The strands' canvas, over the bodies.
#[derive(Resource)]
pub struct SilkCanvas(Canvas);

impl Default for SilkCanvas {
    fn default() -> Self {
        SilkCanvas(Canvas::new("Silk", 10.75))
    }
}

/// Each strand, a cell at a time, from its spinnerets: taut and straight
/// in flight (a brighter bead at its tip); held, a little sag; let go,
/// slack and sagging more as it fades.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    mut commands: Commands,
    mut canvas: ResMut<SilkCanvas>,
    mut images: ResMut<Assets<Image>>,
    time: Res<Time<Fixed>>,
    camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>,
    strands: Query<&Strand>,
    spiders: Query<(&Kinematics, Option<&Legs>)>,
    bodies: Query<&Transform, Without<CanvasSprite>>,
    mut sprites: CanvasSprites,
) {
    let Ok((cam, loader)) = camera.single() else { return };
    let any = !strands.is_empty();
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, any) else { return };
    let a = time.overstep_fraction();
    for s in &strands {
        // (Alight, a wad's only its flame.)
        if s.fuse && s.def.wrap > 0.0 {
            continue;
        }
        // A wad: a ragged ball of it, a few wisps trailing.
        if s.def.wrap > 0.0 {
            let tip = s.was.lerp(s.tip, a);
            let fade = 1.0 - s.gone / FADE;
            let back = -s.vel.normalize_or(Vec2::Y);
            for y in -4..=4i32 {
                for x in -4..=4i32 {
                    let d = Vec2::new(x as f32, y as f32).length();
                    if d < 3.0 || d < 4.4 && (x * 3 + y * 5 + (s.flown * 0.2) as i32).rem_euclid(3) == 0 {
                        let p = (tip + Vec2::new(x as f32, y as f32)).floor().as_ivec2();
                        let c = if d < 2.0 { [250, 250, 244] } else { [204, 206, 210] };
                        px.put(p.x, p.y, [c[0], c[1], c[2], (250.0 * fade).clamp(0.0, 255.0) as u8]);
                    }
                }
            }
            for w in 0..3 {
                for i in 3..16 + w * 3 {
                    let wave = ((i as f32) * 0.5 + s.flown * 0.12 + w as f32 * 2.0).sin() * (1.0 + i as f32 * 0.12);
                    let p = (tip + back * i as f32 + back.perp() * wave).floor().as_ivec2();
                    px.put(p.x, p.y, [214, 214, 212, ((210 - i * 9) as f32 * fade).clamp(0.0, 255.0) as u8]);
                }
            }
            continue;
        }
        // (From the spinnerets as they're drawn this frame; let go, from
        // where it was cut loose.)
        let root = match s.hold {
            Hold::Spent { .. } => s.root,
            _ => spiders.get(s.by).map_or(s.root, |(k, legs)| spinnerets(&s.def, k, legs)),
        };
        let (tip, sag, fade) = match s.hold {
            Hold::Out => (s.was.lerp(s.tip, a), 0.0, 1.0),
            Hold::Caught(who) | Hold::Reeled(who) => (bodies.get(who).map_or(s.tip, |t| t.translation.truncate()), 2.0 + root.distance(s.tip) * 0.02, 1.0),
            Hold::Spent { .. } => (s.was.lerp(s.tip, a), 3.0 + s.gone * 18.0, 1.0 - s.gone / FADE),
        };
        let alpha = (fade.clamp(0.0, 1.0) * 235.0) as u8;
        let (silk, shade) = ([236, 234, 226, alpha], [168, 166, 160, alpha / 2]);
        let mid = (root + tip) / 2.0 - Vec2::Y * sag;
        let steps = (root.distance(tip) * 1.5).ceil().max(1.0) as i32 + (sag * 2.0) as i32;
        let mut last = IVec2::MAX;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let c = root.lerp(mid, t).lerp(mid.lerp(tip, t), t).floor().as_ivec2();
            if c == last {
                continue;
            }
            last = c;
            // (A thread, a fainter one under it: it reads on dark rock
            // and on pale.)
            px.put(c.x, c.y, silk);
            px.put(c.x, c.y - 1, shade);
        }
        if s.hold == Hold::Out {
            let b = tip.floor().as_ivec2();
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1), (-1, 0), (0, -1)] {
                px.put(b.x + dx, b.y + dy, [250, 250, 244, 255]);
            }
        }
    }
}
/// What's wrapped round a body, over it.
#[derive(Resource)]
pub struct WrapCanvas(Canvas);

impl Default for WrapCanvas {
    fn default() -> Self {
        WrapCanvas(Canvas::new("Wrapped in silk", 11.22))
    }
}

pub fn draw_wrapped(
    mut commands: Commands,
    mut canvas: ResMut<WrapCanvas>,
    mut images: ResMut<Assets<Image>>,
    time: Res<Time>,
    camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>,
    wrapped: Query<(&crate::creatures::body::webbed::Webbed, &Transform, &Kinematics), Without<CanvasSprite>>,
    mut sprites: CanvasSprites,
) {
    let Ok((cam, loader)) = camera.single() else { return };
    let any = wrapped.iter().any(|w| w.0.held());
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, any) else { return };
    // Who's wrapped up: bands of it round them, slantwise, fewer as it
    // comes off.
    for (w, t, k) in wrapped.iter().filter(|w| w.0.held()) {
        let (c, h) = (t.translation.truncate(), k.body.half + Vec2::new(3.0, 1.0));
        let bands = (3.0_f32 + 8.0 * w.share()).round() as i32;
        // (Heaving at it, it shakes.)
        let shake = if w.torn > 0 { ((time.elapsed_secs() * 40.0).sin() * 0.8).round() } else { 0.0 };
        for b in 0..bands {
            let lean = if b % 2 == 0 { 1.0 } else { -1.0 } * (4.0 + (b * 5 % 7) as f32);
            let y = -h.y + 2.0 * h.y * (b as f32 + 0.5) / bands as f32;
            let n = (h.x * 2.6) as i32;
            for i in 0..=n {
                let u = i as f32 / n as f32 * 2.0 - 1.0;
                // (Round: bowed down over the front of them, in at its ends.)
                let p = c + Vec2::new(u * h.x * (1.0 - 0.25 * (y / h.y).powi(2)) + shake, y + lean * u * 0.5 - (1.0 - u * u) * 2.0);
                let p = p.floor().as_ivec2();
                let lit = if (i + b) % 5 == 0 { [250, 250, 244, 250] } else { [222, 222, 218, 225] };
                px.put(p.x, p.y, lit);
                if b % 3 == 0 {
                    px.put(p.x, p.y - 1, [176, 176, 176, 190]);
                }
            }
        }
    }
}

