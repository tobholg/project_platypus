//! Bows and arrows (SPEC 6.3). Anything wielding a bow draws it while it
//! asks (`DrawBow` each tick: the player holding the left button, an
//! archer's brain), and looses when it stops asking: an arrow at the speed,
//! damage and knockback of how far it was drawn (`weapons.ron`).
//!
//! Arrows are bodies of their own: they fly and fall a cell at a time,
//! turned to where they're going; strike a body (pixel against its frame,
//! as a blade does: one `Hit`) or stick in stone and earth, where they stay
//! until you walk near and take them back. Through fire or lava one catches
//! and burns (it lights its way and sets alight what it strikes); water
//! puts it out and slows it.
//!
//! An arrow that strikes a body stays in it (`Lodged`): its tip buried
//! where it struck (drawn without its head, the shaft standing out of the
//! wound), at the angle it came in, quivering a
//! moment; it goes where the body goes, turned as it turns. When the body's gone (dead, a
//! corpse of its own), it falls out, to be picked up as any stuck arrow.

use bevy::prelude::*;
use platypus_sim::{CellPos, Kind, WorldEdit};

use crate::creatures::body::animation::{Aiming, Animator, HandPos, pixel_at};
use crate::creatures::player::LocalPlayer;
use crate::creatures::{Health, Kinematics, Team};
use crate::combat::{Hit, Invulnerable, Stamina, Turned, Weapons, Wielding};
use crate::hands::items::{Inventory, Items};
use crate::light::LightSource;
use crate::light::torch::Flame;
use crate::world::{SimWorld, TICK_HZ, TickSet};

pub struct ArcheryPlugin;

impl Plugin for ArcheryPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<DrawBow>()
            .add_systems(FixedUpdate, nock.after(TickSet::Intent).before(TickSet::Bodies))
            .add_systems(FixedUpdate, fly.after(crate::combat::Hits).before(TickSet::Cells))
            .add_systems(Update, (take_back, show).after(crate::creatures::body::animation::animate))
            // (Where the body's drawn this frame, not last: fast, they trailed.)
            .add_systems(PostUpdate, lodged.after(crate::creatures::interpolate).before(bevy::transform::TransformSystems::Propagate));
    }
}

const DT: f32 = 1.0 / TICK_HZ as f32;
/// An arrow in flight this long without striking anything is gone.
const FLIGHT: f32 = 8.0;
/// Speed kept per cell of liquid an arrow goes through.
const WADE: f32 = 0.953;
/// Through a slime's goo, an arrow knocks off this many cells of it a
/// step, flung this fast (cells a tick).
const GOO_OFF: usize = 3;
const GOO_FLUNG: f32 = 2.8;
/// Too slow to fly on: it drops.
const SPENT: f32 = 38.0;
/// Enemy archers draw slower than the player (smooth readable raise, pull-back,
/// and pre-release glint telegraph) and loose slightly slower, parryable arrows.
pub const ENEMY_DRAW_SCALE: f32 = 1.65;
pub const ENEMY_ARROW_SPEED: f32 = 0.72;

/// Draw (or keep drawing) the bow, aimed at `at`. Stop asking to loose.
#[derive(Message, Clone, Copy, Debug)]
pub struct DrawBow {
    pub archer: Entity,
    pub at: Vec2,
}

/// A bow being drawn: which, for how long, at what.
#[derive(Component, Debug)]
pub struct Nocked {
    pub bow: usize,
    pub t: f32,
    pub at: Vec2,
    asked: bool,
    /// Full draw duration (s) for this archer (longer for enemy archers so
    /// players can read the draw animation and glint telegraph).
    pub full_draw: f32,
    /// Visual glint fired for enemy archers just before release.
    glinted: bool,
}

impl Arrow {
    pub fn burning(&self) -> bool {
        self.burning > 0.0
    }

    /// In the air (not stuck in anything).
    pub fn flying(&self) -> bool {
        self.stuck.is_none()
    }

    pub fn shooter(&self) -> Entity {
        self.shooter
    }

    pub fn team(&self) -> Option<Team> {
        self.team
    }

    /// Turned back the way it came (a repulsor), `by`'s now (and able to
    /// hit who shot it); its speed.
    pub fn turn_back(&mut self, by: Entity) -> Vec2 {
        self.vel = -self.vel;
        self.back = true;
        self.shooter = by;
        self.team = Some(Team::Player);
        self.age = 0.0;
        self.vel
    }
}

impl Nocked {
    /// How far it's drawn, 0..1.
    pub fn drawn(&self, weapons: &Weapons) -> f32 {
        let dur = if self.full_draw > 0.01 { self.full_draw } else { weapons.bow(self.bow).draw.max(0.01) };
        (self.t / dur).min(1.0)
    }
}

/// An arrow struck into a body: where on it (from its middle, as it faces
/// right) and at what angle (likewise), how long since, which one it was
/// of those in it (the oldest go when there are too many).
#[derive(Component, Debug)]
pub struct Lodged {
    target: Entity,
    offset: Vec2,
    angle: f32,
    age: f32,
    shooter: Entity,
    team: Option<Team>,
}

/// How deep a tip goes in (cells), how many arrows a body holds at most,
/// and the quiver of one striking home (degrees, how fast, how soon it
/// dies away). (Its head out of sight: drawn without it, `arrow.ron`'s
/// `stuck`, the shaft ending where it went in, a cell further in.)
const DEPTH: f32 = 1.0;
/// From its turning point to where its shaft ends (`stuck`'s `entry`).
const SHAFT_AHEAD: f32 = 4.5;
const MOST_IN: usize = 10;
/// Arrows in the player fade away after this long (seconds), over the last
/// `FADE` of it. (In anything else they stay: yours come back when it dies.)
const IN_PLAYER: f32 = 15.0;
const FADE: f32 = 1.5;
const QUIVER: (f32, f32, f32) = (14.0, 46.0, 7.0);

/// An arrow: flying (`stuck` none) or stuck in something for `stuck` s.
#[derive(Component, Debug)]
pub struct Arrow {
    pub vel: Vec2,
    shooter: Entity,
    team: Option<Team>,
    damage: f32,
    crit: bool,
    knock: f32,
    stun: f32,
    /// Seconds it still burns.
    burning: f32,
    age: f32,
    stuck: Option<f32>,
    /// Which way it points (stuck, it keeps it).
    angle: f32,
    /// The share of time it flies at (a slow field's: `magic::field`).
    pub slow: f32,
    /// Turned back by a repulsor: it can hit who shot it.
    back: bool,
}

impl Arrow {
    /// Who shot it, whose side, how long it's flown (s), while it can hurt.
    pub fn coming(&self) -> Option<(Entity, Option<Team>, f32)> {
        (self.stuck.is_none() && self.damage > 0.0).then_some((self.shooter, self.team, self.age))
    }
}

type Bowman<'a> = (Entity, &'a Wielding, &'a Kinematics, Option<&'a HandPos>, Option<&'a Team>, Option<&'a mut Nocked>, Option<&'a mut Stamina>, (Option<&'a mut Inventory>, Option<&'a mut crate::gear::Equipment>), Option<&'a crate::gear::Stats>);

/// Drawing while asked; loosing when not.
#[allow(clippy::too_many_arguments)]
fn nock(
    mut commands: Commands,
    mut asks: MessageReader<DrawBow>,
    weapons: Option<Res<Weapons>>,
    items: Option<Res<Items>>,
    sim: Res<crate::world::SimWorld>,
    mut archers: Query<Bowman>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    ids: Query<&crate::creatures::Stable>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut recoils: MessageWriter<crate::drift::Recoil>,
) {
    let Some(weapons) = weapons else { return };
    for ask in asks.read() {
        let Ok((_, wielding, k, hand, _, nocked, _, (inv, _), stats)) = archers.get_mut(ask.archer) else { continue };
        let Some(bow) = wielding.0.as_deref().and_then(|id| weapons.bow_index(id)) else { continue };
        let speed = stats.map_or(1.0, |s| s.mult(crate::gear::Stat::AttackSpeed));
        match nocked {
            Some(mut n) => {
                let was = n.drawn(&weapons);
                n.t += DT * speed;
                let now_d = n.drawn(&weapons);
                let at = hand.and_then(|h| h.at).unwrap_or(k.body.pos);
                if inv.is_some() {
                    // Player fully drawn: a tactile tick and glint at the hand.
                    if was < 1.0 && now_d >= 1.0 {
                        sounds.write(crate::sound::PlaySound::at("bow_ready", at).volume(0.5));
                        sparks.emit(&READY, READY.count as usize, at, Vec2::Y, Vec2::ZERO);
                    }
                } else if !n.glinted && now_d >= 0.80 {
                    // Enemy archer telegraph: bright arrow-tip glint + crisp nock
                    // tick ~0.18s before loose so the player can dash, parry, or swing!
                    n.glinted = true;
                    let dir = (n.at - at).normalize_or(Vec2::X * k.loco.facing);
                    let tip = at + dir * 9.0;
                    sounds.write(crate::sound::PlaySound::at("bow_ready", tip).pitch(1.18).volume(0.62));
                    sparks.emit(&READY, (READY.count as usize) + 4, tip, dir, Vec2::ZERO);
                }
                n.at = ask.at;
                n.asked = true;
            }
            None => {
                let base_draw = weapons.bow(bow).draw.max(0.01);
                let full_draw = if inv.is_some() { base_draw } else { base_draw * ENEMY_DRAW_SCALE };
                commands.entity(ask.archer).insert(Nocked { bow, t: 0.0, at: ask.at, asked: true, full_draw, glinted: false });
                let at = hand.and_then(|h| h.at).unwrap_or(k.body.pos);
                sounds.write(crate::sound::PlaySound::at("bow_draw", at).volume(if inv.is_some() { 1.0 } else { 0.85 }));
            }
        }
    }
    let tick = sim.world.tick();
    for (e, _, k, hand, team, nocked, stamina, (inv, eq), stats) in &mut archers {
        let Some(mut n) = nocked else { continue };
        if n.asked {
            n.asked = false;
            commands.entity(e).insert(Aiming { at: n.at, left: 0.1 });
            continue;
        }
        // Let go: loose, if there's an arrow to (the player's pack; others
        // don't run out).
        commands.entity(e).remove::<Nocked>();
        // (An arrow: from the ammo slots first, then the pack.)
        let is_player = inv.is_some();
        if let (Some(inv), Some(items)) = (inv, items.as_ref()) {
            let took = match eq {
                Some(mut eq) => eq.take_ammo(Some(inv.into_inner()), items, "arrow"),
                None => {
                    let mut inv = inv;
                    items.id("arrow").filter(|&a| inv.take_item(items, a, 1))
                }
            };
            if took.is_none() {
                continue;
            }
        }
        let def = weapons.bow(n.bow);
        let d = n.drawn(&weapons);
        if d < 0.1 {
            continue;
        }
        let _ = stamina;
        let lerp = |(a, b): (f32, f32)| a + (b - a) * d;
        let from = hand.and_then(|h| h.at).unwrap_or(k.body.pos);
        let dir = (n.at - from).normalize_or(Vec2::X * k.loco.facing);
        let roll = (platypus_sim::rng::hash(&[tick, crate::creatures::stable(&ids, e), n.t.to_bits() as u64]) % 10_000) as f32 / 10_000.0;
        let keen = def.crit.0 + if d >= 0.99 { def.crit.1 } else { 0.0 };
        let (damage, knock, crit) = stats.cloned().unwrap_or_default().strike(lerp(def.damage), lerp(def.knock), roll, keen);
        let arrow_speed = lerp(def.speed) * if is_player { 1.0 } else { ENEMY_ARROW_SPEED };
        spawn_arrow(&mut commands, &weapons, from + dir * 4.5, dir * arrow_speed, e, team.copied(), (damage, crit), knock, def.stun);
        // (Standing on a drifter, it kicks it the other way.)
        recoils.write(crate::drift::Recoil { who: e, from, push: -dir * crate::drift::KICK_ARROW * d, turns: true });
        sounds.write(crate::sound::PlaySound::at("bow", from).volume(0.5 + 0.5 * d));
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_arrow(commands: &mut Commands, weapons: &Weapons, at: Vec2, vel: Vec2, shooter: Entity, team: Option<Team>, (damage, crit): (f32, bool), knock: f32, stun: f32) {
    let Some(turned) = weapons.arrow.as_ref() else { return };
    let angle = vel.y.atan2(vel.x).to_degrees();
    commands.spawn((
        Name::new("Arrow"),
        Arrow { vel, shooter, team, damage, crit, knock, stun, burning: 0.0, age: 0.0, stuck: None, angle, slow: 1.0, back: false },
        turned.sprite(angle),
        Transform::from_translation(at.extend(12.0)),
    ));
}

type Target<'a> = (Entity, &'a Kinematics, &'a Health, Option<&'a Team>, Option<&'a Animator>, Has<Invulnerable>, Option<&'a crate::creatures::body::parts::Parts>);

/// Arrows fly a cell at a time: fall, catch fire, wade, stick, strike.
#[allow(clippy::too_many_arguments)]
fn fly(
    mut commands: Commands,
    weapons: Option<Res<Weapons>>,
    mut sim: ResMut<SimWorld>,
    mut hits: MessageWriter<Hit>,
    mut arrows: Query<(Entity, &mut Arrow, &mut Transform)>,
    targets: Query<Target>,
    factions: Query<&crate::creatures::factions::Faction>,
    mut guards: Query<(&mut crate::gear::shield::Guard, &mut Stamina, &crate::gear::Equipment)>,
    items: Option<Res<Items>>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    (blades, mut stop): (Res<crate::combat::LiveBlades>, ResMut<crate::combat::HitStop>),
    (mut murks, mut caves): (ResMut<crate::murk::Murks>, ResMut<crate::cave_murk::CaveMurks>),
) {
    let Some(def) = weapons.as_ref().and_then(|w| w.arrow_def().cloned()) else { return };
    for (e, mut a, mut tf) in &mut arrows {
        let was_burning = a.burning > 0.0;
        a.burning = (a.burning - DT).max(0.0);
        if let Some(left) = a.stuck {
            let left = left - DT;
            a.stuck = Some(left);
            let tip = tf.translation.truncate() + Vec2::from_angle(a.angle.to_radians()) * 6.0;
            let held = sim.world.get(CellPos::from_world(tip.x, tip.y)).is_some_and(|c| matches!(sim.world.materials().phys(c.material).kind, Kind::Static | Kind::Powder));
            if left <= 0.0 {
                commands.entity(e).despawn();
            } else if !held {
                // What held it is gone: it falls.
                a.stuck = None;
                a.vel = Vec2::ZERO;
            }
            if was_burning != (a.burning > 0.0) {
                commands.entity(e).remove::<(Flame, LightSource)>();
            }
            continue;
        }
        let dt = DT * a.slow;
        a.age += dt;
        if a.age > FLIGHT {
            commands.entity(e).despawn();
            continue;
        }
        a.vel.y -= def.gravity * sim.world.gravity(tf.translation.y) * dt;
        let step = a.vel * dt;
        let n = step.length().ceil().max(1.0) as usize;
        let mut pos = tf.translation.truncate();
        let dir = a.vel.normalize_or(Vec2::X);
        a.angle = dir.y.atan2(dir.x).to_degrees();
        'flight: for _ in 0..n {
            let prev_tip = pos + dir * 6.0;
            pos += step / n as f32;
            let tip = pos + dir * 6.0;
            // Active melee weapon swing (`LiveBlades`): bats incoming arrows
            // harmlessly out of the air with sparks, a crisp clink, and a micro hitstop!
            if a.damage > 0.0
                && let Some((hit_at, bdir)) = blades.0.iter().filter(|bl| bl.who != a.shooter || a.back).find_map(|bl| {
                    let ab = tip - prev_tip;
                    let ab_sq = ab.length_squared();
                    bl.cells.iter().find_map(|&c| {
                        let k = if ab_sq > 1e-6 { ((c - prev_tip).dot(ab) / ab_sq).clamp(0.0, 1.0) } else { 0.0 };
                        (c.distance(prev_tip + ab * k) <= 5.5).then_some((c, bl.dir))
                    })
                })
            {
                let nv = Vec2::new(-dir.x * 78.0 + bdir.x * 52.0, 96.0 + bdir.y * 42.0);
                a.vel = nv;
                a.damage = 0.0;
                a.angle = nv.y.atan2(nv.x).to_degrees();
                pos = hit_at + nv.normalize_or(Vec2::Y) * 3.0;
                stop.hit(0.022);
                sounds.write(crate::sound::PlaySound::at("clink", hit_at).pitch(1.25).volume(0.82));
                sparks.emit(
                    &crate::magic::runes::Emitter {
                        count: 10.0,
                        life: (0.10, 0.22),
                        colors: vec![(255, 248, 215), (255, 212, 125)],
                        speed: 135.0,
                        spread: 1.1,
                        gravity: 190.0,
                        drag: 1.8,
                        size: 1.3,
                        jitter: 0.0,
                        glow: true,
                    },
                    10,
                    hit_at,
                    nv.normalize_or(Vec2::Y),
                    Vec2::ZERO,
                );
                break 'flight;
            }
            let p = CellPos::from_world(tip.x, tip.y);
            if let Some(c) = sim.world.get(p) {
                let ph = *sim.world.materials().phys(c.material);
                if ph.kind == Kind::Fire || (ph.hot && ph.kind == Kind::Liquid) {
                    a.burning = def.burn;
                } else if ph.kind == Kind::Liquid {
                    a.vel *= WADE;
                    // (Through a slime's goo: it knocks some off, the way
                    // it's going; the slime's only hurt where its core is.)
                    if c.flags & platypus_sim::cell::flags::HELD != 0 && a.damage > 0.0 {
                        sim.world.slosh([tip.x, tip.y], [dir.x, dir.y + 0.5], GOO_OFF, GOO_FLUNG, 0.7);
                    }
                    if ph.flammability == 0 {
                        a.burning = 0.0;
                    }
                }
                if matches!(ph.kind, Kind::Static | Kind::Powder) {
                    a.stuck = Some(def.stuck);
                    let mname = sim.world.materials().def(c.material).name.as_str();
                    let hit_sfx = if mname.contains("wood") || mname.contains("plank") || mname.contains("log") || mname.contains("platform") {
                        "arrow_wood"
                    } else if ph.kind == Kind::Powder || mname.contains("dirt") || mname.contains("mud") || mname.contains("clay") || mname.contains("grass") || mname.contains("moss") || mname.contains("snow") {
                        "arrow_dirt"
                    } else {
                        "arrow_stone"
                    };
                    sounds.write(crate::sound::PlaySound::at(hit_sfx, tip).volume((a.vel.length() / 260.0).clamp(0.45, 1.0)));
                    if a.burning > 0.0 {
                        sim.world.apply_edit(&WorldEdit::Ignite { center: p, radius: 1 });
                    }
                    break 'flight;
                }
            } else {
                // Off the loaded world.
                commands.entity(e).despawn();
                break 'flight;
            }
            // (Into a murk's thick: it stops there, tearing what it meets.)
            if a.damage > 0.0 && (murks.thick(tip) || caves.thick(tip)) {
                let hit = crate::murk::MurkHit { at: tip, dir, damage: a.damage, blast: 0.0, shown: true };
                if murks.thick(tip) {
                    murks.struck(hit);
                } else {
                    caves.struck(hit);
                }
                commands.entity(e).despawn();
                break 'flight;
            }
            for (te, tk, health, tteam, anim, safe, parts) in &targets {
                // (One fallen out of a body strikes nothing on its way down.)
                // (Not who shot it, unless it came back at them.)
                if (te == a.shooter && !a.back) || safe || a.damage <= 0.0 {
                    continue;
                }
                // (Not its own side, unless their factions are at war.)
                if te != a.shooter
                    && let (Some(x), Some(y)) = (a.team, tteam)
                    && x.allied(*y)
                    && !crate::creatures::factions::hostile(factions.get(a.shooter).ok(), factions.get(te).ok())
                {
                    continue;
                }
                // (Its body, or one of its parts: a leg, a segment.)
                let on_part = parts.is_some_and(|p| p.touch(tip, 0.0).is_some());
                // (Off its box, it may still be on its picture: a head drawn
                // above it.)
                let near_box = (tip - tk.body.pos).abs().cmple(tk.body.half + 3.0).all();
                let in_frame = anim.is_some_and(|an| {
                    let (lo, hi) = crate::creatures::body::animation::picture_bounds(an, tk);
                    tip.cmpge(lo).all() && tip.cmple(hi).all()
                });
                if !on_part && !near_box && !in_frame {
                    continue;
                }
                let struck = on_part
                    || match anim.and_then(|an| an.def.rig.as_ref().map(|r| (an, r))) {
                        Some((an, rig)) => {
                            let (px, py) = pixel_at(&an.def, tk, tip);
                            rig.frames.get(an.shown).is_some_and(|f| f.opaque(px, py))
                        }
                        None => (tip - tk.body.pos).abs().cmple(tk.body.half).all(),
                    };
                if !struck {
                    continue;
                }
                // Guarding or timed-parrying an incoming arrow strictly from the front!
                if let (Ok((mut g, mut st, eq)), Some(items)) = (guards.get_mut(te), items.as_deref())
                    && g.raised
                    && crate::gear::shield::active_def(items, eq, &g).is_some()
                    && dir.x * tk.loco.facing < -0.05
                {
                    if g.parry > 0.0 {
                        // PERFECT ARROW DEFLECT: send it right back at the shooter!
                        g.parry = 0.0;
                        g.riposte = crate::gear::shield::RIPOSTE_WINDOW;
                        st.cur = (st.cur + 10.0).min(st.max);
                        let nv = a.turn_back(te) * 1.35;
                        a.vel = nv;
                        a.damage *= 1.5;
                        a.angle = nv.y.atan2(nv.x).to_degrees();
                        pos += nv.normalize_or(Vec2::X) * 6.0;
                        sounds.write(crate::sound::PlaySound::at("parry", tip).pitch(1.35));
                        sparks.emit(&crate::magic::runes::Emitter {
                            count: 14.0,
                            life: (0.12, 0.28),
                            colors: vec![(255, 245, 200), (255, 210, 120)],
                            speed: 140.0,
                            spread: 0.85,
                            gravity: 160.0,
                            drag: 1.5,
                            size: 1.4,
                            jitter: 0.0,
                            glow: true,
                        }, 16, tip, -dir, Vec2::ZERO);
                        break 'flight;
                    } else if let Some(sdef) = crate::gear::shield::active_def(items, eq, &g) {
                        // Held guard blocks the arrow cleanly (stamina cost, deflects away).
                        let (_, cost, broke) = crate::gear::shield::catch(sdef, st.cur, a.damage * 0.7);
                        st.spend(cost);
                        if broke {
                            crate::gear::shield::break_guard(&mut g);
                        }
                        a.vel = Vec2::new(-dir.x * 55.0, 48.0);
                        a.damage = 0.0;
                        sounds.write(crate::sound::PlaySound::at("clang", tip).pitch(1.15));
                        break 'flight;
                    }
                }
                let push = (Vec2::new(dir.x, 0.0).normalize_or(Vec2::X) + Vec2::new(0.0, 0.3)).normalize() * a.knock;
                hits.write(Hit { by: Some(a.shooter), target: te, damage: a.damage, harm: crate::creatures::Harm::Pierce, knock: push, stun: a.stun, at: tip, dir, weight: a.damage / 12.0, crit: a.crit });
                if a.burning > 0.0 {
                    sim.world.apply_edit(&WorldEdit::Ignite { center: p, radius: 1 });
                }
                // The hit above pays the damage once. Spent shafts skip off
                // plate if at least half the point was stopped.
                let pierce = crate::creatures::Harm::Pierce;
                if !a.crit && health.hearts.is_none() && health.ward.armor >= crate::creatures::ARMOR_HALF
                    && health.ward.through(pierce) * health.nature.of(pierce) <= 0.5 {
                    a.vel = Vec2::new(-dir.x * 70.0, 52.0);
                    a.damage = 0.0;
                    break 'flight;
                }
                // It stays in it: its head in where it struck (out of sight),
                // the shaft standing out of the wound.
                let facing = tk.loco.facing;
                let middle = tip + dir * DEPTH - dir * SHAFT_AHEAD - tk.body.pos;
                let angle = if facing < 0.0 { 180.0 - a.angle } else { a.angle };
                let mut lodge = commands.entity(e);
                lodge.remove::<(Arrow, Flame, LightSource)>().insert(Lodged { target: te, offset: Vec2::new(middle.x * facing, middle.y), angle, age: 0.0, shooter: a.shooter, team: a.team });
                if let Some(stuck) = weapons.as_ref().and_then(|w| w.arrow_stuck.as_ref()) {
                    lodge.insert(stuck.sprite(a.angle));
                }
                break 'flight;
            }
        }
        if a.stuck.is_none() && a.vel.length() < SPENT && a.age > 0.3 {
            a.vel = Vec2::new(a.vel.x * 0.5, a.vel.y.min(0.0));
        }
        tf.translation = pos.extend(tf.translation.z);
        // Burning: fire at its tip, and light.
        match (was_burning, a.burning > 0.0) {
            (false, true) => {
                commands.entity(e).try_insert((Flame::at(Vec2::ZERO), LightSource { color: [1.0, 0.55, 0.2], flicker: 1.0 }));
            }
            (true, false) => {
                commands.entity(e).remove::<(Flame, LightSource)>();
            }
            _ => {}
        }
    }
}

/// A stuck arrow near the player comes back to it (as an item, picked up
/// like anything dropped).
fn take_back(
    mut commands: Commands,
    weapons: Option<Res<Weapons>>,
    items: Option<Res<Items>>,
    player: Query<&Kinematics, With<LocalPlayer>>,
    arrows: Query<(Entity, &Arrow, &Transform)>,
) {
    let (Some(weapons), Some(items), Ok(k)) = (weapons, items, player.single()) else { return };
    let (Some(def), Some(item)) = (weapons.arrow_def(), items.id("arrow")) else { return };
    for (e, a, tf) in &arrows {
        let at = tf.translation.truncate();
        if a.stuck.is_some() && at.distance(k.body.pos) < def.pickup {
            commands.entity(e).despawn();
            crate::hands::spawn_drop(&mut commands, &items, at, crate::hands::items::Stack::new(item, 1));
        }
    }
}

/// Arrows in bodies go where they go, turned as they turn, quivering a
/// moment as they strike; too many in one, the oldest go; the body gone,
/// they fall out (arrows again, falling, to be picked up where they land).
/// In the player, they fade away in time.
#[allow(clippy::type_complexity)]
fn lodged(
    mut commands: Commands,
    time: Res<Time>,
    weapons: Option<Res<Weapons>>,
    mut arrows: Query<(Entity, &mut Lodged, &mut Transform, &mut Sprite), Without<Kinematics>>,
    bodies: Query<(&Kinematics, &Transform, Has<crate::creatures::player::LocalPlayer>)>,
) {
    let Some(weapons) = weapons else { return };
    let dt = time.delta_secs();
    let mut count: std::collections::HashMap<Entity, Vec<(f32, Entity)>> = Default::default();
    for (e, mut l, mut tf, mut sp) in &mut arrows {
        l.age += dt;
        let Ok((k, body, player)) = bodies.get(l.target) else {
            // Its body's gone: it falls out.
            let angle = tf_angle(&sp);
            // (Its head again: it's out.)
            if let Some(whole) = weapons.arrow.as_ref() {
                commands.entity(e).insert(whole.sprite(angle));
            }
            commands.entity(e).remove::<Lodged>().insert(Arrow { vel: Vec2::ZERO, shooter: l.shooter, team: l.team, damage: 0.0, crit: false, knock: 0.0, stun: 0.0, burning: 0.0, age: FLIGHT - 3.0, stuck: None, angle, slow: 1.0, back: false });
            continue;
        };
        if player {
            if l.age >= IN_PLAYER {
                commands.entity(e).despawn();
                continue;
            }
            sp.color = sp.color.with_alpha(((IN_PLAYER - l.age) / FADE).min(1.0));
        }
        count.entry(l.target).or_default().push((l.age, e));
        let facing = k.loco.facing;
        let at = body.translation.truncate() + Vec2::new(l.offset.x * facing, l.offset.y);
        let (amp, rate, die) = QUIVER;
        let quiver = amp * (l.age * rate).sin() * (-l.age * die).exp();
        let angle = if facing < 0.0 { 180.0 - l.angle } else { l.angle } + quiver;
        tf.translation = at.extend(body.translation.z + 0.05);
        if weapons.arrow.is_some()
            && let Some(atlas) = sp.texture_atlas.as_mut()
        {
            atlas.index = Turned::index(angle);
        }
    }
    for (_, mut v) in count {
        if v.len() > MOST_IN {
            v.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, e) in v.drain(..v.len() - MOST_IN) {
                commands.entity(e).despawn();
            }
        }
    }
}

/// What angle a turned sprite shows (an arrow falling out keeps it).
fn tf_angle(sp: &Sprite) -> f32 {
    sp.texture_atlas.as_ref().map_or(0.0, |a| Turned::angle_of(a.index))
}

/// Arrows turned to where they point.
fn show(weapons: Option<Res<Weapons>>, mut arrows: Query<(&Arrow, &mut Sprite)>) {
    let Some(weapons) = weapons else { return };
    if weapons.arrow.is_none() {
        return;
    }
    for (a, mut sp) in &mut arrows {
        if let Some(atlas) = sp.texture_atlas.as_mut() {
            atlas.index = Turned::index(a.angle);
        }
    }
}

/// A bow fully drawn: a glint at the hand.
static READY: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
    count: 6.0,
    life: (0.12, 0.25),
    colors: vec![(255, 250, 220), (255, 225, 150)],
    speed: 40.0,
    spread: 3.14,
    gravity: 0.0,
    drag: 4.0,
    size: 1.0,
    jitter: 0.0,
    glow: true,
});
