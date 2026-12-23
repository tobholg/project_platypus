//! Arrows in bodies. One that strikes goes in as deep as it flew hard (less
//! into bone, shell and metal), its head out of sight, its shaft ending in
//! the wound; something thin it goes through, its point out the far side.
//! It hangs in what it struck: the limb drawn there (a humanoid's head, an
//! arm, its torso, at that pixel of it), the leg or segment (turning as it
//! turns), the body; it turns about the wound, quivering as it strikes and
//! swaying as the body's thrown about, its tail sagging after. The wound
//! drips a little. A dash snaps it off short. The body gone (or the limb),
//! it falls out, end over end.

use bevy::prelude::*;
use platypus_sim::Kind;

use super::{Arrow, DT, FLIGHT};
use crate::combat::{Dashed, Turned, Weapons};
use crate::creatures::body::animation::{Animator, body_at, pixel_at};
use crate::creatures::body::hurt::Bleeds;
use crate::creatures::body::marks::Tissue;
use crate::creatures::body::parts::{Limb, PartKind, Parts, Severed};
use crate::creatures::body::tumble::Tumble;
use crate::creatures::body::wounds::LayerMasks;
use crate::creatures::{Kinematics, Team};
use crate::world::SimWorld;

/// An arrow struck into a body.
#[derive(Component, Debug)]
pub struct Lodged {
    target: Entity,
    spot: Spot,
    /// Which way it points, as the spot it's in does (degrees).
    angle: f32,
    /// From the wound to where its picture turns, along it (cells).
    ahead: f32,
    look: Look,
    /// Right through: drawn behind what it's in, both ends showing.
    through: bool,
    age: f32,
    /// How far it's swung off its rest, and how fast (degrees, /s).
    sway: (f32, f32),
    /// The body's speed last frame.
    was: Vec2,
    /// Its wound (the world), and how many drops it's let.
    wound: Vec2,
    drops: u32,
    shooter: Entity,
    team: Option<Team>,
}

impl Lodged {
    /// Its wound, if it's in that body.
    pub(super) fn wound_in(&self, body: Entity) -> Option<Vec2> {
        (self.target == body).then_some(self.wound)
    }
}

/// What it's stuck in, and where on that.
#[derive(Clone, Debug)]
enum Spot {
    /// The body: from its middle, as it faces right.
    Body(Vec2),
    /// A layer of its picture: which (the limb it is, or its name), the
    /// pixel of it (from its top-left), and from its middle (for a pose
    /// that draws that limb otherwise).
    Layer { limb: Option<Limb>, name: String, at: IVec2, off: Vec2, else_: Vec2 },
    /// The how-manieth of its parts of that kind and limb, how far along
    /// it, how far to its side.
    Part { limb: Option<Limb>, nth: usize, along: f32, side: f32 },
    /// Its body's turned picture: from its grip, unturned.
    Shape(Vec2),
}

/// How it's drawn: its shaft to the wound, shallow or deep; snapped off
/// short; all of it (`arrow.ron`: `stuck`, `deep`, `stub`, `arrow`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Stuck,
    Deep,
    Stub,
    Whole,
}

impl Look {
    fn turned(self, w: &Weapons) -> Option<&Turned> {
        match self {
            Look::Stuck => w.arrow_in.first(),
            Look::Deep => w.arrow_in.get(1),
            Look::Stub => w.arrow_in.get(2),
            Look::Whole => w.arrow.as_ref(),
        }
        .or(w.arrow.as_ref())
    }

    /// From where it turns to its shaft's end (cells: its `entry`).
    fn ahead(self) -> f32 {
        match self {
            Look::Stuck => 4.5,
            Look::Deep | Look::Stub => 2.5,
            Look::Whole => 9.0,
        }
    }
}

/// How deep its point goes (cells), barely loosed to full drawn, by its
/// speed (cells/s); in what's hard, this share of it.
const DEPTH: (f32, f32) = (7.0, 12.0);
const HARD: (f32, f32) = (250.0, 700.0);
/// Of that, what's out of sight past the shaft's end.
const HIDDEN: (f32, f32) = (6.0, 8.0);
/// Thinner than this (cells) and with this much of it to spare, it goes
/// right through; its point this far out the other side.
const THIN: f32 = 7.0;
const SPARE: f32 = 2.0;
const OUT: f32 = 4.5;
/// No two go in alike: off its line by up to this (degrees), and beside
/// where it struck by up to this (cells).
const ASKEW: f32 = 8.0;
const ASIDE: f32 = 2.6;
/// Its tail sags this much (degrees), this fast (1/s).
const SAG: (f32, f32) = (5.0, 2.5);
/// Its quiver: how far it swings striking home (degrees), how fast (rad/s),
/// how soon it dies away (1/s); how much the body's jolts swing it.
const QUIVER: (f32, f32, f32) = (14.0, 46.0, 7.0);
const JOLT: f32 = 3.0;
/// How many a body holds at most.
const MOST_IN: usize = 10;
/// Arrows in the player fade away after this long (seconds), over the last
/// `FADE` of it. (In anything else they stay: yours come back when it dies.)
const IN_PLAYER: f32 = 15.0;
const FADE: f32 = 1.5;
/// A wound drips this many times, further and further apart (s).
const DROPS: u32 = 6;
const DROP_EVERY: f32 = 0.35;
/// A dash doesn't snap one this fresh (s).
const FRESH: f32 = 0.15;

/// What's asked of a body to find a spot on it.
#[derive(Clone, Copy)]
pub struct Flesh<'a> {
    pub k: &'a Kinematics,
    pub anim: Option<&'a Animator>,
    pub parts: Option<&'a Parts>,
    pub tumble: Option<&'a Tumble>,
}

/// Where a spot is now, and how it's turned: first by `inner` (degrees),
/// then mirrored, then by `outer`.
struct Hold {
    at: Vec2,
    inner: f32,
    flip: bool,
    outer: f32,
}

impl Hold {
    fn out(&self, angle: f32) -> f32 {
        let a = angle + self.inner;
        (if self.flip { 180.0 - a } else { a }) + self.outer
    }

    fn back(&self, angle: f32) -> f32 {
        let a = angle - self.outer;
        (if self.flip { 180.0 - a } else { a }) - self.inner
    }
}

fn mirror(v: Vec2, flip: bool) -> Vec2 {
    if flip { Vec2::new(-v.x, v.y) } else { v }
}

impl Spot {
    /// The spot of a body at `at` (the world).
    fn on(f: Flesh, at: Vec2, masks: &mut LayerMasks) -> Spot {
        if let Some(parts) = f.parts
            && let Some(hit) = parts.touch(at, 1.5).filter(|p| p.kind != PartKind::Weak)
        {
            if hit.kind == PartKind::Body
                && let Some(b) = &parts.body
            {
                let turn = Vec2::from_angle(-Turned::angle_of(b.index).to_radians());
                return Spot::Shape(turn.rotate(mirror(at - b.grip, b.flip)));
            }
            let d = hit.b - hit.a;
            let axis = d.normalize_or(Vec2::X);
            let nth = parts.list.iter().filter(|p| p.kind == hit.kind && p.limb == hit.limb).position(|p| std::ptr::eq(p, hit)).unwrap_or(0);
            return Spot::Part { limb: hit.limb, nth, along: (at - hit.a).dot(axis) / d.length().max(0.1), side: (at - hit.a).dot(axis.perp()) };
        }
        let flip = f.k.loco.facing < 0.0;
        let turn = f.tumble.map_or(0.0, |t| t.angle);
        let off = mirror(Vec2::from_angle(-turn).rotate(at - f.k.body.pos), flip);
        if let Some(anim) = f.anim
            && let Some(cuts) = layers(anim, masks)
        {
            let level = f.k.body.pos + Vec2::from_angle(-turn).rotate(at - f.k.body.pos);
            let (x, y) = pixel_at(&anim.def, f.k, level);
            let p = IVec2::new(x, y);
            let near = |c: &&crate::creatures::body::ragdoll::Cut| (-2..=2).any(|dy| (-2..=2).any(|dx| c.covers(p + IVec2::new(dx, dy))));
            if let Some(c) = cuts.iter().rev().find(|c| c.covers(p)).or_else(|| cuts.iter().rev().find(near)) {
                return Spot::Layer { limb: c.limb(), name: c.name.clone(), at: p - c.origin, off: p.as_vec2() - c.middle(), else_: off };
            }
        }
        Spot::Body(off)
    }

    /// Where it is now (`None`: that part's gone).
    fn hold(&self, f: Flesh, masks: &mut LayerMasks) -> Option<Hold> {
        let flip = f.k.loco.facing < 0.0;
        let turn = f.tumble.map_or(0.0, |t| t.angle);
        let body = |off: Vec2| Hold { at: f.k.body.pos + Vec2::from_angle(turn).rotate(mirror(off, flip)), inner: 0.0, flip, outer: turn.to_degrees() };
        match self {
            Spot::Body(off) => Some(body(*off)),
            Spot::Shape(off) => {
                let b = f.parts?.body.as_ref()?;
                let inner = Turned::angle_of(b.index);
                Some(Hold { at: b.grip + mirror(Vec2::from_angle(inner.to_radians()).rotate(*off), b.flip), inner, flip: b.flip, outer: 0.0 })
            }
            Spot::Part { limb, nth, along, side } => {
                let p = f.parts?.list.iter().filter(|p| !matches!(p.kind, PartKind::Weak | PartKind::Body) && p.limb == *limb).nth(*nth)?;
                let axis = (p.b - p.a).normalize_or(Vec2::X);
                Some(Hold { at: p.a + (p.b - p.a) * *along + axis.perp() * *side, inner: 0.0, flip: false, outer: axis.to_angle().to_degrees() })
            }
            Spot::Layer { limb, name, at, off, else_ } => {
                let Some((anim, cuts)) = f.anim.and_then(|a| Some((a, layers(a, masks)?))) else { return Some(body(*else_)) };
                let same = |c: &&crate::creatures::body::ragdoll::Cut| if limb.is_some() { c.limb() == *limb } else { c.name == *name };
                // (That very drawing of it: that pixel. Drawn otherwise in
                // this pose: the nearest of it.)
                let p = match cuts.iter().rev().find(same) {
                    Some(c) if c.name == *name && !c.turned => c.origin + *at,
                    Some(c) => c.nearest(c.middle() + *off),
                    None => return Some(body(*else_)),
                };
                let def = &anim.def;
                let (fw, fh) = (def.sprite.frame.0 as f32, def.sprite.frame.1 as f32);
                let local = Vec2::new((p.x as f32 + 0.5 - fw / 2.0) * f.k.loco.facing, fh / 2.0 - 0.5 - p.y as f32) * def.scale;
                let at = f.k.body.pos + Vec2::from_angle(turn).rotate(body_at(def, f.k) + local);
                Some(Hold { at, ..body(Vec2::ZERO) })
            }
        }
    }

    fn limb(&self) -> Option<Limb> {
        match self {
            Spot::Layer { limb, .. } | Spot::Part { limb, .. } => *limb,
            _ => None,
        }
    }
}

/// The layers of the frame a body's showing (a humanoid's).
fn layers(anim: &Animator, masks: &mut LayerMasks) -> Option<std::sync::Arc<Vec<crate::creatures::body::ragdoll::Cut>>> {
    let file = anim.def.art_file.as_ref().filter(|f| !f.poses.is_empty())?;
    let frame = anim.def.rig.as_ref()?.names.get(anim.shown)?;
    Some(masks.cuts(file, frame)).filter(|c| !c.is_empty())
}

/// How an arrow that struck at `tip`, going `vel`, is stuck: where its
/// wound is, how it's drawn, whether it's right through, and from its
/// wound to where it turns. `thick`: how much body is ahead of it (cells).
fn sink(tip: Vec2, vel: Vec2, thick: f32, tissue: Tissue) -> (Vec2, Look, bool, f32) {
    let dir = vel.normalize_or(Vec2::X);
    let hard = ((vel.length() - HARD.0) / (HARD.1 - HARD.0)).clamp(0.0, 1.0);
    let give = match tissue {
        Tissue::Flesh => 1.0,
        Tissue::Shell => 0.85,
        Tissue::Bone => 0.8,
        Tissue::Metal => 0.65,
    };
    let depth = (DEPTH.0 + (DEPTH.1 - DEPTH.0) * hard) * give;
    if thick <= THIN && depth >= thick + SPARE {
        return (tip + dir * thick * 0.5, Look::Whole, true, thick * 0.5 + OUT - Look::Whole.ahead());
    }
    let over = (depth - (HIDDEN.0 + (HIDDEN.1 - HIDDEN.0) * hard)).clamp(0.0, (thick - 1.0).max(0.0));
    let look = if hard * give > 0.4 { Look::Deep } else { Look::Stuck };
    (tip + dir * over, look, false, -look.ahead())
}

/// An arrow struck into a body at `tip`: what it becomes. `solid`: whether
/// the body's there; `others`: the wounds of those in it already.
#[allow(clippy::too_many_arguments)]
pub(super) fn lodge(commands: &mut Commands, weapons: &Weapons, arrow: Entity, a: &Arrow, target: Entity, f: Flesh, tip: Vec2, masks: &mut LayerMasks, others: &[Vec2], solid: impl Fn(Vec2) -> bool) {
    let dir = a.vel.normalize_or(Vec2::X);
    // (How thick it is there: a gap or two between ribs is no end.)
    let mut thick = 0.0;
    for d in 1..=16 {
        if solid(tip + dir * d as f32) {
            thick = d as f32;
        } else if d as f32 > thick + 2.0 {
            break;
        }
    }
    let tissue = Tissue::of(f.anim.and_then(|an| an.def.kind.as_deref()));
    let (wound, look, through, ahead) = sink(tip, a.vel, thick, tissue);
    let roll = |salt: u64| (platypus_sim::rng::hash(&[arrow.to_bits(), a.vel.x.to_bits() as u64, salt]) % 2001) as f32 / 1000.0 - 1.0;
    // (Beside it by a little: of a few places, the one furthest from those
    // in it already.)
    let apart = |p: Vec2| others.iter().map(|o| o.distance(p)).fold(ASIDE * 2.0, f32::min);
    let wound = (4..9).map(|n| wound + dir.perp() * roll(n) * ASIDE).filter(|&p| solid(p)).max_by(|&a, &b| apart(a).total_cmp(&apart(b))).unwrap_or(wound);
    let spot = Spot::on(f, wound, masks);
    let world = a.angle + roll(2) * ASKEW;
    let angle = spot.hold(f, masks).map_or(world, |h| h.back(world));
    let hard = ((a.vel.length() - HARD.0) / (HARD.1 - HARD.0)).clamp(0.4, 1.0);
    debug!("lodged: {look:?} at {wound:.1} ({thick} thick, through: {through}) in {spot:?}");
    let Some(turned) = look.turned(weapons) else { return };
    commands.entity(arrow).remove::<(Arrow, crate::light::torch::Flame, crate::light::LightSource)>().insert((
        Lodged { target, spot, angle, ahead, look, through, age: 0.0, sway: (0.0, QUIVER.0 * QUIVER.1 * hard * roll(3).signum()), was: f.k.body.vel, wound, drops: 0, shooter: a.shooter, team: a.team },
        turned.sprite(world),
    ));
}

type Body<'a> = (&'a Kinematics, &'a Transform, Has<crate::creatures::player::LocalPlayer>, Option<&'a Animator>, Option<&'a Parts>, Option<&'a Tumble>, Option<&'a Severed>, (Option<&'a crate::creatures::Health>, Option<&'a Visibility>));

/// Arrows in bodies go where they go, turned as they turn, swaying; too
/// many in one, the oldest go; the body gone, they fall out (arrows again,
/// to be picked up where they land). In the player, they fade away in time.
pub(super) fn hang(
    mut commands: Commands,
    time: Res<Time>,
    weapons: Option<Res<Weapons>>,
    mut masks: ResMut<LayerMasks>,
    mut arrows: Query<(Entity, &mut Lodged, &mut Transform, &mut Sprite, &mut Visibility), Without<Kinematics>>,
    bodies: Query<Body>,
) {
    let Some(weapons) = weapons else { return };
    let dt = time.delta_secs();
    let mut count: std::collections::HashMap<Entity, Vec<(f32, Entity)>> = Default::default();
    for (e, mut l, mut tf, mut sp, mut vis) in &mut arrows {
        l.age += dt;
        let there = bodies.get(l.target).ok().filter(|b| !l.spot.limb().is_some_and(|x| b.6.is_some_and(|s| s.has(x))));
        let held = there.and_then(|(k, body, player, anim, parts, tumble, _, shown)| {
            let h = l.spot.hold(Flesh { k, anim, parts, tumble }, &mut masks)?;
            // (Where the body's drawn this frame, between its ticks. Its
            // parts are where they're drawn already.)
            let ease = if matches!(l.spot, Spot::Part { .. } | Spot::Shape(_)) { Vec2::ZERO } else { body.translation.truncate() - k.body.pos };
            Some((h.at + ease, h, k.body.vel, body.translation.z, player, shown))
        });
        let Some((wound, h, vel, z, player, (health, seen))) = held else {
            *vis = Visibility::Inherited;
            if l.look == Look::Stub {
                commands.entity(e).despawn();
                continue;
            }
            // It falls out (its head again), turning over.
            debug!("lodged: out of {:?}, {}", l.spot, if there.is_some() { "its spot gone" } else { "its body or limb gone" });
            let angle = sp.texture_atlas.as_ref().map_or(0.0, |a| Turned::angle_of(a.index));
            if let Some(whole) = weapons.arrow.as_ref() {
                commands.entity(e).insert(whole.sprite(angle));
            }
            let spin = if e.to_bits() % 2 == 0 { 420.0 } else { -420.0 };
            tf.translation.z = 12.0;
            commands.entity(e).remove::<Lodged>().insert(Arrow { vel: Vec2::Y * 45.0, spin, ..Arrow::spent(l.shooter, l.team, angle, FLIGHT - 3.0) });
            continue;
        };
        if player {
            if l.age >= IN_PLAYER {
                commands.entity(e).despawn();
                continue;
            }
            // (Blinking as they do, just hit.)
            sp.color = sp.color.with_alpha(((IN_PLAYER - l.age) / FADE).min(1.0).min(health.map_or(1.0, crate::creatures::blink_alpha)));
        }
        vis.set_if_neq(seen.copied().unwrap_or_default());
        count.entry(l.target).or_default().push((l.age, e));
        l.wound = wound;
        let rest = h.out(l.angle);
        // Swinging about its wound: a spring, jolted as the body is.
        let jolt = (vel - l.was).clamp_length_max(150.0);
        l.was = vel;
        l.sway.1 += Vec2::from_angle(rest.to_radians()).perp().dot(jolt) * JOLT;
        let (steps, sub) = (4, dt.min(0.05) / 4.0);
        for _ in 0..steps {
            l.sway.1 -= (l.sway.0 * QUIVER.1 * QUIVER.1 + l.sway.1 * 2.0 * QUIVER.2) * sub;
            l.sway.0 = (l.sway.0 + l.sway.1 * sub).clamp(-22.0, 22.0);
        }
        // (Its tail down: a stub's too light, one right through held.)
        let sag = if l.through || l.look == Look::Stub { 0.0 } else { SAG.0 * rest.to_radians().cos() * (1.0 - (-l.age * SAG.1).exp()) };
        let sway = if l.through { l.sway.0 * 0.4 } else { l.sway.0 };
        let angle = rest + sag + sway;
        let at = wound + Vec2::from_angle(angle.to_radians()) * l.ahead;
        tf.translation = at.extend(z + if l.through { -0.05 } else { 0.07 });
        if let Some(atlas) = sp.texture_atlas.as_mut() {
            atlas.index = Turned::index((angle + 180.0).rem_euclid(360.0) - 180.0);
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

/// A dash snaps the arrows in it off short.
pub(super) fn snap(
    mut commands: Commands,
    mut dashed: MessageReader<Dashed>,
    weapons: Option<Res<Weapons>>,
    mut arrows: Query<(Entity, &mut Lodged)>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
) {
    let who: Vec<Entity> = dashed.read().map(|d| d.0).collect();
    let Some(weapons) = weapons.filter(|_| !who.is_empty()) else { return };
    let mut heard = false;
    for (e, mut l) in &mut arrows {
        if l.look == Look::Stub || l.age < FRESH || !who.contains(&l.target) {
            continue;
        }
        let Some(stub) = Look::Stub.turned(&weapons) else { return };
        l.look = Look::Stub;
        l.through = false;
        l.ahead = -Look::Stub.ahead();
        l.sway.1 += 500.0;
        commands.entity(e).insert(stub.sprite(0.0));
        sparks.emit(&SPLINTERS, SPLINTERS.count as usize, l.wound, Vec2::Y, Vec2::ZERO);
        if !heard {
            heard = true;
            sounds.write(crate::sound::PlaySound::at("arrow_wood", l.wound).pitch(1.5).volume(0.7));
        }
    }
}

/// A wound drips: a few drops, further and further apart.
pub(super) fn drip(mut sim: ResMut<SimWorld>, mut arrows: Query<(Entity, &mut Lodged)>, blood: Query<&Bleeds>) {
    for (e, mut l) in &mut arrows {
        let n = l.drops as f32 + 1.0;
        if l.drops >= DROPS || l.age < DROP_EVERY * n * (n + 1.0) * 0.5 {
            continue;
        }
        l.drops += 1;
        let Ok(b) = blood.get(l.target) else { continue };
        let mats = sim.world.materials().clone();
        if mats.phys(b.0).kind != Kind::Liquid {
            continue;
        }
        let mut rng = platypus_sim::rng::Rng::seeded(&[sim.world.tick(), e.to_bits(), 0xD21B]);
        let cell = mats.spawn(b.0, &mut rng);
        let vel = l.was * DT * 0.3;
        sim.world.emit(platypus_sim::Particle::new(l.wound.into(), [vel.x, vel.y - 0.1], cell, 240, platypus_sim::Landing::Settle));
    }
}

static SPLINTERS: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
    count: 7.0,
    life: (0.25, 0.5),
    colors: vec![(196, 156, 100), (150, 112, 66), (204, 62, 50)],
    speed: 70.0,
    spread: 1.4,
    gravity: 380.0,
    drag: 1.0,
    size: 1.0,
    jitter: 1.0,
    glow: false,
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arrow_goes_in_as_deep_as_it_flew_hard_and_through_whats_thin() {
        let shot = |speed: f32, thick: f32, t: Tissue| sink(Vec2::ZERO, Vec2::X * speed, thick, t);
        // Into a chest: a full draw's wound well inside, a weak one's at the edge.
        let (full, look, through, _) = shot(740.0, 14.0, Tissue::Flesh);
        assert!(full.x >= 3.5 && look == Look::Deep && !through, "{full} {look:?}");
        let (weak, look, through, _) = shot(280.0, 14.0, Tissue::Flesh);
        assert!(weak.x < 2.0 && look == Look::Stuck && !through, "{weak} {look:?}");
        // An arm: through it, its point out the other side; a weak one isn't.
        let (at, look, through, ahead) = shot(740.0, 4.0, Tissue::Flesh);
        assert!(through && look == Look::Whole && at.x + ahead + Look::Whole.ahead() > 7.0);
        assert!(!shot(280.0, 6.0, Tissue::Flesh).2);
        // It never ends beyond what it's in.
        for thick in [0.0, 1.0, 3.0, 8.0] {
            assert!(shot(740.0, thick, Tissue::Metal).0.x <= thick.max(1.0));
        }
    }

    #[test]
    fn a_hold_turned_and_turned_back_is_the_same() {
        for flip in [false, true] {
            let h = Hold { at: Vec2::ZERO, inner: 33.0, flip, outer: -71.0 };
            assert!((h.out(h.back(12.0)) - 12.0).abs() < 1e-3);
        }
    }
}
