//! Senses and alertness (BE `behaviour` stage 2): a hunter no longer knows
//! where you are from across the map, through rock, in the dark. It sees
//! (a clear line from its eye to you, out to its sight, less in the dark
//! unless it sees in the dark: daylight on you under open sky, a torch
//! or a flashlight you carry or a torch near you gives you away; less
//! behind it), hears (a
//! fight's blows, a blast, your footsteps when you run, your landings:
//! each a noise with a reach; crouched and creeping, Ctrl held, is under
//! what it hears, and lower to see over cover), and smells (a wounded quarry, within its smell, through rock).
//! Each hunter is `Idle` (wandering), `Suspicious` (it glimpsed or heard
//! something: it turns and comes to look, slowly; a glimpse held long
//! enough, or seen close, and it's hunting), `Hunting` (it knows where you
//! are and goes for you: only now does it attack), or `Searching` (it lost
//! you: where it last knew you were, a while, then it gives up; a
//! suspicious one, once it's been to look). Struck,
//! it hunts whatever's near enough to have done it. A "?" over its head
//! while it's suspicious or searching, a "!" as it starts hunting.

use bevy::prelude::*;
use serde::Deserialize;

use crate::creatures::{Health, Kinematics, Team};
use crate::world::SimWorld;

/// How a hunter senses (its brain's `senses`).
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct SensesDef {
    /// How far it sees in good light (cells; 0: its `aggro`).
    pub sight: f32,
    /// How well it sees in the dark (0: not at all past a quarter of its
    /// sight, 1: as by day: a spider, a machine's sensors).
    pub dark: f32,
    /// How well it hears (a noise's reach, times this).
    pub hearing: f32,
    /// How far it smells a wounded quarry (cells; 0: it doesn't).
    pub smell: f32,
    /// How long it goes on hunting what it no longer senses (s), before it
    /// searches.
    pub memory: f32,
    /// How far it sees behind it, against ahead, while it isn't hunting
    /// (hunting, it's turned to look).
    pub behind: f32,
}

impl Default for SensesDef {
    fn default() -> Self {
        SensesDef { sight: 0.0, dark: 0.25, hearing: 1.0, smell: 0.0, memory: 4.0, behind: 0.4 }
    }
}

/// How wary it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wary {
    #[default]
    Idle,
    Suspicious,
    Hunting,
    Searching,
}

/// A hunter's alertness: how wary, what it's after and where it last knew
/// that to be, whether it senses it now, seconds in this state and since
/// it last sensed it, how much it's glimpsed (to 1: hunting), its mark
/// over its head.
#[derive(Component, Debug, Default)]
pub struct Alert {
    pub wary: Wary,
    pub target: Option<Entity>,
    pub last: Vec2,
    pub senses_it: bool,
    since: f32,
    unseen: f32,
    glimpse: f32,
    mark: Option<Entity>,
    /// Seconds the "!" still shows.
    shout: f32,
    /// Told where its quarry is, always (a scenario's: as before senses,
    /// it knows).
    told: bool,
    /// Running for it: badly hurt (its tactics' `flee`), not cornered.
    pub fleeing: bool,
    /// How lit its quarry was when it last sensed it (0..1).
    pub quarry_lit: f32,
    /// Cornered and turned to fight: at bay till what it fights is well
    /// off again.
    at_bay: bool,
    /// On its way round to your far side (a flanker, `hunter.rs`): no move
    /// till it's there.
    pub flanking: bool,
    /// Kept off by the light on its quarry (`tactics`' `shun_light`):
    /// backing off out of it, rearing, hissing.
    pub cowering: bool,
}

impl Alert {
    /// Already hunting what's at `at`, and always told where it is (a
    /// scenario that wants it on you, not finding you out).
    pub fn hunting(at: Vec2) -> Alert {
        Alert { wary: Wary::Hunting, last: at, senses_it: true, told: true, ..default() }
    }

    /// Hunting what's at `at`, as one that's just seen it: from here on, its
    /// own senses keep it on it (or don't).
    pub fn spotted(at: Vec2) -> Alert {
        Alert { wary: Wary::Hunting, last: at, senses_it: true, glimpse: 1.0, ..default() }
    }

    /// Looking, not chasing: suspicious or searching (it goes slower).
    pub fn looking(&self) -> bool {
        matches!(self.wary, Wary::Suspicious | Wary::Searching)
    }

    /// It's hunting and senses its quarry now, and isn't running for it:
    /// it may attack.
    pub fn engaged(&self) -> bool {
        self.wary == Wary::Hunting && self.senses_it && !self.fleeing
    }

    /// Where it's going, if anywhere: its quarry's last known place
    /// (hunting, suspicious or searching).
    pub fn goal(&self) -> Option<Vec2> {
        (self.wary != Wary::Idle).then_some(self.last)
    }

    fn set(&mut self, wary: Wary) {
        if self.wary != wary {
            if wary == Wary::Hunting {
                self.shout = 0.9;
            }
            self.wary = wary;
            self.since = 0.0;
        }
    }
}

/// What `perceive` reads of each hunter.
type Perceiver<'a> = (
    Entity,
    &'a super::hunter::Hunter,
    &'a Kinematics,
    &'a Transform,
    Option<&'a mut Alert>,
    Option<&'a crate::clock::Keeps>,
    (Option<&'a Health>, Option<&'a super::tactics::Pack>, Option<&'a crate::creatures::Creature>, Option<&'a crate::creatures::factions::Faction>),
);

/// One starting to hunt, calling: from where, how far its kind hear it
/// (its `call`; its pack always do), its pack, its kind, what it's after
/// and where.
struct Call {
    from: Entity,
    at: Vec2,
    reach: f32,
    pack: Option<u64>,
    kind: Option<String>,
    target: Option<Entity>,
    last: Vec2,
}

/// Cornered: a wall at its back and what it fights within this (cells).
const CORNERED: f32 = 60.0;

/// An audible world event (clanking hanging chains, crashing iron cages)
/// that nearby guards can hear through `senses::perceive`.
#[derive(Message, Clone, Copy, Debug)]
pub struct SoundAlert {
    pub at: Vec2,
    pub reach: f32,
    pub sure: f32,
}

/// A noise this tick: where, how far it carries (cells), and how much
/// it makes a listener sure something's there (a share of the way to
/// hunting: a lump for a noise once, a second's worth for one going on).
struct Noise {
    at: Vec2,
    reach: f32,
    sure: f32,
}

/// How sure a noise makes it: a landing, once; running feet, each second
/// it goes on (less what fades, 0.4 a second: under a second of running
/// in its hearing and it hunts the sound). Blows and blasts only
/// make it come and look (a lure).
const SURE_LANDED: f32 = 0.3;
const SURE_RUNNING: f32 = 1.6;

/// Count how many 3-cell samples along `a..b` pass through solid walls or
/// closed doors so sound, smell, and alert shouts naturally muffle through
/// closed doors and stop at thick stone walls.
pub(crate) fn wall_thickness(sim: &SimWorld, a: Vec2, b: Vec2) -> u32 {
    let d = b - a;
    let dist = d.length();
    if dist < 4.0 {
        return 0;
    }
    let step = 3.0f32;
    let n = (dist / step).floor() as i32;
    let dir = d / dist;
    let mut hits = 0u32;
    for i in 1..n {
        let p = a + dir * (i as f32 * step);
        if sim.world.is_solid(platypus_sim::CellPos::from_world(p.x, p.y)) {
            hits += 1;
            if hits > 6 {
                break;
            }
        }
    }
    hits
}

/// How lit a spot is for seeing it (0 dark, 1 broad day): daylight under
/// open sky near the surface (no rock over it), and light sources near it
/// (a torch carried or planted, glowing things).
fn lit(sim: &SimWorld, day: &crate::light::Daylight, lights: &[(Vec2, f32)], at: Vec2) -> f32 {
    let sky = day.sky.iter().copied().fold(0.0f32, f32::max).clamp(0.0, 1.0);
    let open = sim.generator.surface_hint(at.x as i32).is_none_or(|s| at.y > s as f32 - 20.0) && crate::creatures::moves::clear(sim, at, at + Vec2::Y * SKY_ROOF);
    let near = lights.iter().map(|(p, b)| b * (1.0 - p.distance(at) / 70.0).max(0.0)).fold(0.0f32, f32::max);
    (if open { sky } else { 0.0 }).max(near.min(1.0))
}

const NOISE_FIGHT: f32 = 260.0;

/// Crouched, it's seen this share of its half height lower than its
/// middle (a crouch is about a third lower).
const CROUCH_LOW: f32 = 0.6;

/// Where its mark sits in depth: over the lighting.
const MARK_Z: f32 = 20.0;

/// How high over a spot rock still shades it from the sky (cells).
const SKY_ROOF: f32 = 120.0;

/// How exposed the player is to eyes and ears right now (the cursor's eye:
/// `cursor`): the light on it (0 dark, 1 broad day or its own lamp), how far
/// its feet carry (cells; 0 quiet), and whether it's crouched.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct Exposure {
    pub light: f32,
    pub noise: f32,
    pub crouched: bool,
}

/// Too far from its home for it to bother with: off its leash, unless it's
/// right by it (it was stood on, and struck, and paid no heed), and that
/// not for ever.
fn beyond(home: Vec2, leash: f32, pos: Vec2, at: Vec2) -> bool {
    let d = at.distance(pos);
    at.distance(home) > leash && d > LEASH_TOUCH && (d > LEASH_NEAR || pos.distance(home) > leash + LEASH_PAST)
}

/// Off its leash it still goes for what's this near, till it's this far
/// past it itself; and for what's all but touching it, wherever (cells).
const LEASH_NEAR: f32 = 120.0;
const LEASH_PAST: f32 = 100.0;
const LEASH_TOUCH: f32 = 50.0;

/// Gone through a door, it's looked for so far on as it'd have got in this
/// long (s).
const WENT_ON: f32 = 0.6;

/// A shut door on the line from one to the other.
fn door_between(sim: &SimWorld, from: Vec2, to: Vec2) -> bool {
    let Some(door) = sim.world.materials().id("door") else { return false };
    let n = (from.distance(to) / 3.0).ceil().max(1.0) as i32;
    (0..=n).any(|i| {
        let p = from.lerp(to, i as f32 / n as f32);
        sim.world.get(platypus_sim::CellPos::from_world(p.x, p.y)).is_some_and(|c| c.material == door)
    })
}

/// Along from there, as far as it's open.
fn onward(sim: &SimWorld, at: Vec2, along: f32) -> Vec2 {
    let open = |d: f32| !sim.world.is_solid(platypus_sim::CellPos::from_world(at.x + d, at.y));
    let far = (1..=(along.abs() / 2.0) as i32).map(|i| i as f32 * 2.0 * along.signum()).take_while(|&d| open(d)).last();
    at + Vec2::X * far.unwrap_or(0.0)
}

/// Each hunter senses what's about it and grows more or less wary.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn perceive(
    mut commands: Commands,
    sim: Res<SimWorld>,
    day: Res<crate::light::Daylight>,
    mut hunters: Query<Perceiver, Without<crate::creatures::Dormant>>,
    quarry: Query<(Entity, &Kinematics, &Team, &Health, Option<&crate::creatures::factions::Faction>), Without<super::villager::Hiding>>,
    lights: Query<(&GlobalTransform, &crate::light::LightSource)>,
    (toggles, switched): (Res<crate::light::LightToggles>, Res<crate::light::switch::Switch>),
    me: Query<Entity, With<crate::creatures::player::LocalPlayer>>,
    mut felt: MessageReader<crate::combat::Felt>,
    mut blasts: MessageReader<crate::fx::Explosion>,
    mut landed: MessageReader<crate::creatures::Landed>,
    mut alerts: MessageReader<SoundAlert>,
    display: Res<crate::display::Display>,
    shroud: Res<crate::light::VisibilityShroud>,
    mut exposure: ResMut<Exposure>,
    (blind, creatures): (Query<(), With<crate::creatures::body::wounds::Blind>>, Res<crate::creatures::def::Creatures>),
) {
    let dt = (1.0 / crate::world::TICK_HZ) as f32;
    let lights: Vec<(Vec2, f32)> = lights.iter().map(|(t, l)| (t.translation().truncate(), l.color.iter().copied().fold(0.0f32, f32::max))).filter(|(_, b)| *b > 0.05).collect();
    // The noises made this tick: blows, blasts, landings, and quarry on the
    // run (its feet).
    let mut noises: Vec<Noise> = Vec::new();
    let mut struck: Vec<Entity> = Vec::new();
    for f in felt.read() {
        noises.push(Noise { at: f.at, reach: NOISE_FIGHT, sure: 0.0 });
        struck.push(f.target);
    }
    for b in blasts.read() {
        noises.push(Noise { at: b.at, reach: 200.0 + b.radius * 12.0, sure: 0.0 });
    }
    for a in alerts.read() {
        noises.push(Noise { at: a.at, reach: a.reach, sure: a.sure });
    }
    for l in landed.read() {
        if let Ok((_, k, t, ..)) = quarry.get(l.entity)
            && t.hunted()
        {
            noises.push(Noise { at: k.body.pos, reach: 40.0 + l.drop * 0.4, sure: SURE_LANDED });
        }
    }
    // What may be hunted: the player and the villagers (every hunter's),
    // and what's in a faction (its foes'). Each seen at its middle;
    // crouched, low, so cover a little under its height hides it.
    let hunted: Vec<(Entity, Vec2, f32, Vec2, bool, bool, Option<crate::creatures::factions::Faction>)> = quarry
        .iter()
        .filter(|(_, _, t, _, f)| t.hunted() || f.is_some())
        .map(|(e, k, t, h, f)| (e, k.body.pos - Vec2::Y * if k.loco.crouching { k.body.half.y * CROUCH_LOW } else { 0.0 }, h.hp / h.max.max(1.0), k.body.vel, k.loco.grounded(), t.hunted(), f.copied()))
        .collect();
    // How lit each is (the same for every eye on it): a flashlight in
    // the player's hand as bright as a torch (it's a lamp, at you; a torch
    // in the hand is a light source of its own).
    let lamp = matches!(toggles.carry, crate::light::Carry::SmallBeam | crate::light::Carry::BigBeam) && switched.hand.electric().0 > 0.3;
    let light: Vec<f32> = hunted.iter().map(|(q, at, ..)| if lamp && me.contains(*q) { 1.0 } else { lit(&sim, &day, &lights, *at) }).collect();
    let mut mine = Exposure::default();
    for (&(q, at, _, vel, grounded, ours, _), &light) in hunted.iter().zip(&light) {
        let run = vel.x.abs();
        let feet = if ours && grounded && run > 40.0 { 30.0 + run * 0.55 } else { 0.0 };
        if feet > 0.0 {
            noises.push(Noise { at, reach: feet, sure: SURE_RUNNING * dt });
        }
        if me.contains(q) {
            mine = Exposure { light, noise: feet, crouched: quarry.get(q).is_ok_and(|(_, k, ..)| k.loco.crouching) };
        }
    }
    *exposure = mine;
    // Calls: one starting to hunt brings its pack, and its kind near
    // (its tactics' `call`).
    let mut calls: Vec<Call> = Vec::new();
    let first = |q: Entity, d: f32| quarry.get(q).map_or(d, |(_, _, t, ..)| t.off(d));
    for (e, h, k, tf, alert, keeps, (health, pack, kind, faction)) in &mut hunters {
        let Some(mut a) = alert else {
            commands.entity(e).insert(Alert::default());
            continue;
        };
        let s = &h.senses;
        let pos = k.body.pos;
        let eye = pos + Vec2::Y * k.body.half.y * 0.6;
        // (Headless, `wounds::Blind`: it sees nothing; it still hears.)
        let sight = if blind.contains(e) { 0.0 } else if s.sight > 0.0 { s.sight } else { h.aggro };
        let home = keeps.filter(|_| h.leash > 0.0).map(|kp| Vec2::new(kp.0.0 as f32, kp.0.1 as f32));
        // What it senses: seen (in sight, in the light or seeing in the
        // dark, nothing in the way) or smelled (wounded, near enough).
        let mut best: Option<(Entity, Vec2, f32, bool, f32)> = None;
        let mut you = None;
        // (Its quarry: the player and the villagers; what its faction hunts.)
        let quarry_of = |q: Entity, ours: bool, their: Option<crate::creatures::factions::Faction>| q != e && (ours || faction.zip(their).is_some_and(|(f, t)| f.hunts(&t)));
        for (&(q, at, share, _, _, ours, their), &light) in hunted.iter().zip(&light) {
            if !quarry_of(q, ours, their) || home.is_some_and(|hm| beyond(hm, h.leash, pos, at)) {
                continue;
            }
            let d = at.distance(pos);
            let back = a.wary != Wary::Hunting && (at.x - pos.x) * k.loco.facing < 0.0;
            let see = sight * (0.25 + 0.75 * (s.dark + (1.0 - s.dark) * light)) * if back { s.behind } else { 1.0 };
            let seen = a.told && ours || d < see && crate::creatures::moves::clear(&sim, eye, at);
            // Scent doesn't pass freely through closed doors or solid walls.
            let smelled = s.smell > 0.0 && d < s.smell && share < 0.75 && wall_thickness(&sim, pos, at) <= 1;
            if seen || smelled {
                // (Close in its sight, or smelled: no doubt about it.)
                let it = (q, at, d, smelled || d < see * 0.45, light);
                if best.is_none_or(|b| d < b.2) {
                    best = Some(it);
                }
                if me.contains(q) {
                    you = Some(it);
                }
            }
        }
        // (You before any villager nearer; a foe of its own, or a raider's
        // village, it doesn't leave for you.)
        if !a.told && you.is_some() && best.is_some_and(|b| quarry.get(b.0).is_ok_and(|q| *q.2 == Team::Villager)) {
            best = you;
        }
        let was = a.wary;
        a.since += dt;
        a.shout = (a.shout - dt).max(0.0);
        match best {
            Some((q, at, _, sure, light)) => {
                a.quarry_lit = light;
                a.target = Some(q);
                a.last = at;
                a.unseen = 0.0;
                a.senses_it = true;
                match a.wary {
                    Wary::Hunting => {}
                    Wary::Searching => a.set(Wary::Hunting),
                    Wary::Idle | Wary::Suspicious => {
                        a.glimpse += dt * if sure { 6.0 } else { 1.6 };
                        let now = if a.glimpse >= 1.0 { Wary::Hunting } else { Wary::Suspicious };
                        a.set(now);
                    }
                }
            }
            None => {
                // (A door shut between them, that it can open: it saw which
                // way you went through it.)
                if a.senses_it
                    && a.wary == Wary::Hunting
                    && kind.and_then(|c| creatures.get(&c.kind)).is_some_and(|d| d.opens_doors())
                    && let Some(&(_, at, _, vel, ..)) = hunted.iter().find(|h| Some(h.0) == a.target)
                    && door_between(&sim, eye, at)
                {
                    a.last = onward(&sim, at, vel.x * WENT_ON);
                }
                a.senses_it = false;
                a.unseen += dt;
                a.glimpse = (a.glimpse - dt * 0.4).max(0.0);
                match a.wary {
                    Wary::Hunting if a.unseen > s.memory => a.set(Wary::Searching),
                    Wary::Searching if a.since > 5.0 => a.set(Wary::Idle),
                    // (Once it's had a look where it was: there, or long
                    // on the way.)
                    Wary::Suspicious if a.glimpse <= 0.0 && (a.since > 4.0 && a.last.distance(pos) < 40.0 || a.since > 10.0) => a.set(Wary::Idle),
                    _ => {}
                }
            }
        }
        // Heard: it comes to look (not when it's already on the hunt);
        // heard enough (feet running on), it hunts the sound. Solid walls &
        // closed doors naturally muffle footsteps and cap them at Suspicious
        // so enemies in sealed rooms don't blindly aggro through closed doors!
        if matches!(a.wary, Wary::Idle | Wary::Suspicious | Wary::Searching) && !a.senses_it {
            let mut best_noise: Option<(&Noise, f32, u32)> = None;
            for n in &noises {
                let d = n.at.distance(pos);
                let max_r = n.reach * s.hearing;
                if d >= max_r {
                    continue;
                }
                let walls = wall_thickness(&sim, pos, n.at);
                let muffle = if walls == 0 {
                    1.0
                } else if walls <= 3 {
                    // Thin wall / closed wooden door: heavily muffle footsteps,
                    // let loud combat/blasts carry faintly through.
                    if n.sure > 0.0 { 0.30 } else { 0.55 }
                } else {
                    // Thick stone wall: block footsteps; only huge blasts rumble through.
                    if n.sure == 0.0 && n.reach >= 250.0 { 0.35 } else { 0.0 }
                };
                if d < max_r * muffle && best_noise.is_none_or(|b| d < b.1) {
                    best_noise = Some((n, d, walls));
                }
            }
            if let Some((n, _, walls)) = best_noise {
                a.last = n.at;
                if walls == 0 {
                    a.glimpse += n.sure;
                    if a.glimpse >= 1.0 {
                        a.unseen = 0.0;
                        a.set(Wary::Hunting);
                    } else if a.wary == Wary::Idle {
                        a.set(Wary::Suspicious);
                    }
                } else {
                    // Muffled sound through a closed door/wall makes the creature
                    // alert inside its room without triggering full blind-rush Hunting.
                    a.glimpse = (a.glimpse + n.sure * 0.35).min(0.65);
                    if a.wary == Wary::Idle {
                        a.set(Wary::Suspicious);
                    }
                }
                a.since = 0.0;
            }
        }
        // Struck: it goes for whatever's near enough to have done it.
        if struck.contains(&e) {
            // (What could have: the player, a villager, a foe.)
            if let Some(&(q, at, ..)) = hunted
                .iter()
                .filter(|(q, at, _, _, _, ours, their)| *q != e && (*ours || crate::creatures::factions::hostile(faction, their.as_ref())) && at.distance(pos) < sight * 1.5)
                .min_by(|x, y| first(x.0, x.1.distance(pos)).total_cmp(&first(y.0, y.1.distance(pos))))
            {
                a.target = Some(q);
                a.last = at;
                a.senses_it = true;
                a.unseen = 0.0;
                a.glimpse = 1.0;
            }
            a.set(Wary::Hunting);
        }
        // Badly hurt: it runs for it, unless it's cornered (a wall at its
        // back, what it fights near).
        let share = health.map_or(1.0, |hp| hp.hp / hp.max.max(1.0));
        let away = (pos.x - a.last.x).signum();
        let backed = if away < 0.0 { k.loco.contacts.wall_left } else { k.loco.contacts.wall_right };
        let near = a.last.distance(pos);
        a.at_bay = (a.at_bay || backed && near < CORNERED) && near < CORNERED * 1.5;
        let cornered = a.at_bay;
        let fleeing = h.tactics.flee > 0.0 && share < h.tactics.flee && a.wary == Wary::Hunting && !cornered;
        if fleeing != a.fleeing && std::env::var("PLATYPUS_ALERTLOG").is_ok() {
            info!("alert: {e:?} {} at {:.0}% health{}", if fleeing { "flees" } else { "stops fleeing" }, share * 100.0, if cornered { " (cornered)" } else { "" });
        }
        a.fleeing = fleeing;
        if was != Wary::Hunting && a.wary == Wary::Hunting && !a.told && (pack.is_some() || h.tactics.call > 0.0) {
            calls.push(Call { from: e, at: pos, reach: h.tactics.call, pack: pack.map(|p| p.id), kind: kind.map(|c| c.kind.clone()), target: a.target, last: a.last });
        }
        if was != a.wary && std::env::var("PLATYPUS_ALERTLOG").is_ok() {
            info!("alert: {e:?} {was:?} → {:?} at {:?}", a.wary, a.last.round());
        }
        // Its mark: "?" suspicious or searching, "!" just begun hunting.
        // (Only with the option on: `display.rs`, and never floating over an
        // unseen shrouded room since `MARK_Z` draws above `Z_LIGHT`.)
        let visible_mark = shroud.at(pos).max(shroud.at(pos + Vec2::Y * k.body.half.y)) >= 0.15;
        let text = match a.wary {
            _ if !display.alert_marks || !visible_mark => None,
            Wary::Suspicious | Wary::Searching => Some("?"),
            Wary::Hunting if a.shout > 0.0 => Some("!"),
            _ => None,
        };
        // (Over the light, as damage numbers are: it reads in the dark.)
        let up = Vec3::new(0.0, k.body.half.y + 9.0, MARK_Z - tf.translation.z);
        match (a.mark, text) {
            (None, Some(t)) => {
                let mark = commands
                    .spawn((
                        Text2d::new(t),
                        TextFont { font_size: bevy::text::FontSize::Px(14.0), ..default() },
                        TextColor(mark_color(a.wary)),
                        bevy::sprite::Text2dShadow { offset: Vec2::new(1.0, -1.0), color: Color::srgba(0.0, 0.0, 0.0, 0.85) },
                        Transform::from_translation(up).with_scale(Vec3::splat(0.5)),
                    ))
                    .id();
                commands.entity(e).add_child(mark);
                a.mark = Some(mark);
            }
            (Some(m), t) => {
                let color = mark_color(a.wary);
                commands.entity(m).queue_silenced(move |mut ew: EntityWorldMut| {
                    if let Some(mut text) = ew.get_mut::<Text2d>() {
                        text.0 = t.unwrap_or("").to_string();
                    }
                    if let Some(mut c) = ew.get_mut::<TextColor>() {
                        c.0 = color;
                    }
                    if let Some(mut tf) = ew.get_mut::<Transform>() {
                        tf.translation = up;
                    }
                });
            }
            (None, None) => {}
        }
    }
    // The called: each not yet hunting that hears a call (its pack's, or
    // its kind's within the caller's `call`) hunts where the caller saw
    // its quarry, though it doesn't see it yet itself.
    if calls.is_empty() {
        return;
    }
    for (e, _, k, _, alert, _, (_, pack, kind, _)) in &mut hunters {
        let Some(mut a) = alert else { continue };
        if a.wary == Wary::Hunting {
            continue;
        }
        let heard = calls.iter().find(|c| {
            c.from != e
                && (pack.is_some_and(|p| c.pack == Some(p.id)) && c.at.distance(k.body.pos) < super::tactics::PACK_CALL
                    || c.reach > 0.0 && c.kind.is_some() && kind.map(|k| &k.kind) == c.kind.as_ref() && c.at.distance(k.body.pos) < c.reach)
                && wall_thickness(&sim, c.at, k.body.pos) <= 3
        });
        if let Some(c) = heard {
            a.target = c.target;
            a.last = c.last;
            a.unseen = 0.0;
            a.glimpse = 1.0;
            a.set(Wary::Hunting);
            if std::env::var("PLATYPUS_ALERTLOG").is_ok() {
                info!("alert: {e:?} called by {:?}: hunting at {:?}", c.from, c.last.round());
            }
        }
    }
}

fn mark_color(w: Wary) -> Color {
    match w {
        Wary::Hunting => Color::srgb(1.0, 0.25, 0.2),
        _ => Color::srgb(1.0, 0.9, 0.35),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lair's keeper off its leash still minds who's by it: standing on
    /// one 241 cells from its nest, it never stirred.
    #[test]
    fn off_its_leash_it_minds_who_is_by_it() {
        let home = Vec2::ZERO;
        let far = |pos: f32, at: f32| beyond(home, 240.0, Vec2::X * pos, Vec2::X * at);
        assert!(!far(200.0, 230.0), "within it");
        assert!(far(100.0, 250.0), "past it, well off");
        assert!(!far(200.0, 300.0), "past it, near");
        assert!(far(345.0, 420.0), "not chased for ever");
        assert!(!far(500.0, 520.0), "all but touching it, anywhere");
    }
}
