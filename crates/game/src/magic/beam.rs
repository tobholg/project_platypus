//! Beams (`Carrier::Beam`): an instant line from the hand, held. Each tick
//! it's held it reaches from the hand to the first thing in its way (a
//! solid, a liquid: anything but air, gas, flame and tall grass; or a body,
//! its box or any part of it: a leg, a segment), and what it carries goes
//! off there: a fire ray heats and lights (and lights the trees it passes
//! in front of), a frost ray freezes (water to an ice bridge, lava to
//! stone), the vaporiser eats the cells it plays on, hardest last.
//!
//! Held, a beam has a life: it gathers at the staff for a moment
//! (`WINDUP`: nothing lands yet), snaps out thin and swells; let go, it
//! thins and breaks up. A player's, kept on one spot, focuses (`Hold`):
//! wider, brighter, harder, and at full focus through the first body it
//! meets into the next. Swept, it loses its focus.
//!
//! Drawn a cell at a time on a canvas above the light overlay (a beam is
//! light: it doesn't darken in the dark), each element's its own way
//! (`Look`: fire writhes and licks, frost crackles, light is a hard lance
//! with pulses running down it), a bloom where it plays on something, a
//! glow at the staff, with a light where it ends.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use platypus_sim::{CellPos, Kind, World};

use super::runes::{Cast, Emitter, Payload};
use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprite, CanvasSprites};
use crate::light::LightSource;
use crate::world::{ChunkLoader, SimWorld};

/// Above the light overlay (15), below glowing eyes.
const Z_BEAMS: f32 = 15.8;

/// How far past its box a body's parts (legs, segments) may reach: bodies
/// this near the line are looked at.
const PARTS_REACH: f32 = 24.0;

/// Where a beam from `from` along `dir` stops, out to `range`: at the
/// first cell in its way, or the first body (not `caster`'s) it meets, its
/// box or one of its parts (`touch`). The tip, and the body there.
pub fn trace(world: &World, bodies: impl Iterator<Item = (Entity, Vec2, Vec2)>, caster: Entity, from: Vec2, dir: Vec2, range: f32, touch: impl Fn(Entity, Vec2) -> bool) -> (Vec2, Option<Entity>) {
    let mats = world.materials();
    // Only bodies near the line are worth looking at, each step (its box's
    // corner and its parts can be further from its middle than its side).
    let near: Vec<(Entity, Vec2, Vec2)> = bodies
        .filter(|&(e, pos, half)| {
            let t = (pos - from).dot(dir).clamp(0.0, range);
            e != caster && (from + dir * t).distance(pos) <= half.length() + PARTS_REACH
        })
        .collect();
    let steps = (range * 2.0) as i32;
    for i in 1..=steps {
        let p = from + dir * (i as f32 * 0.5);
        if let Some(&(e, ..)) = near.iter().find(|(e, pos, half)| ((p - *pos).abs() - *half).max_element() < 0.5 || touch(*e, p)) {
            return (p, Some(e));
        }
        // (Through tall grass, as a bolt goes: it plays on what's behind.)
        let open = world.get(CellPos::from_world(p.x, p.y)).is_some_and(|c| c.is_air() || matches!(mats.phys(c.material).kind, Kind::Gas | Kind::Fire | Kind::Empty | Kind::Plant));
        if !open {
            return (p, None);
        }
    }
    (from + dir * range, None)
}

/// How often a beam of light may turn (off a mirror, into or out of
/// something clear) before it's spent.
const TURNS: usize = 10;

/// A beam of light's way from `from` along `dir`, `range` long in all: as
/// `trace`, but light. Through what's clear (water, glass: the materials'
/// `optics`) it goes on, bent as light bends going in and coming out
/// (kept in, where it would come out too flat); off a mirror's face
/// (crystal, ice: `Optics::mirror`) it glances whole. Its corners, from
/// `from` to its tip; the body at its tip; and the way it was going there.
pub fn trace_light(world: &World, bodies: impl Iterator<Item = (Entity, Vec2, Vec2)>, caster: Entity, from: Vec2, dir: Vec2, range: f32, touch: impl Fn(Entity, Vec2) -> bool) -> (Vec<Vec2>, Option<Entity>, Vec2) {
    let mats = world.materials();
    // (It may turn anywhere: every body within its range of the staff.)
    let near: Vec<(Entity, Vec2, Vec2)> = bodies.filter(|&(e, pos, half)| e != caster && from.distance(pos) <= range + half.length() + PARTS_REACH).collect();
    let optics = |p: CellPos| world.get(p).filter(|c| !c.is_air()).and_then(|c| mats.def(c.material).optics.map(|o| (c.material, o)));
    // The face of what's `inside` round `p`, as what's coming along `d`
    // meets it: the way out of it, toward where `d` comes from.
    let face = |p: CellPos, d: Vec2, inside: &dyn Fn(CellPos) -> bool| -> Vec2 {
        let mut g = Vec2::ZERO;
        for dy in -3..=3 {
            for dx in -3..=3 {
                if inside(p.offset(dx, dy)) {
                    g += Vec2::new(dx as f32, dy as f32);
                }
            }
        }
        let n = (-g).normalize_or(-d);
        if n.dot(d) > 0.0 { -n } else { n }
    };
    let mut path = vec![from];
    let (mut at, mut dir) = (from, dir);
    // (What it's in: nothing, or something clear and how it bends light.)
    let mut within: Option<(platypus_sim::MaterialId, f32)> = None;
    let (mut left, mut turns) = (range, 0);
    while left > 0.0 {
        let p = at + dir * 0.5;
        left -= 0.5;
        if let Some(&(e, ..)) = near.iter().find(|(e, pos, half)| ((p - *pos).abs() - *half).max_element() < 0.5 || touch(*e, p)) {
            path.push(p);
            return (path, Some(e), dir);
        }
        let cell = CellPos::from_world(p.x, p.y);
        let Some(c) = world.get(cell) else {
            path.push(p);
            return (path, None, dir);
        };
        let open = c.is_air() || matches!(mats.phys(c.material).kind, Kind::Gas | Kind::Fire | Kind::Empty | Kind::Plant);
        let clear = optics(cell);
        if !open && clear.is_none() {
            path.push(p);
            return (path, None, dir);
        }
        let next = clear.filter(|(_, o)| !o.mirror).map(|(m, o)| (m, o.ior));
        let mirror = clear.is_some_and(|(_, o)| o.mirror);
        if !mirror && next.map(|n| n.0) == within.map(|w| w.0) {
            at = p;
            continue;
        }
        if turns >= TURNS {
            path.push(p);
            return (path, None, dir);
        }
        turns += 1;
        path.push(at);
        if mirror {
            let n = face(cell, dir, &|q| optics(q).is_some_and(|(_, o)| o.mirror));
            dir = (dir - 2.0 * dir.dot(n) * n).normalize_or(-dir);
            continue;
        }
        // Into something clear, out of it, or from one to another: bent
        // at its face, by how much each bends light.
        let (n1, n2) = (within.map_or(1.0, |w| w.1), next.map_or(1.0, |n| n.1));
        let n = match next {
            Some((m, _)) => face(cell, dir, &|q| world.get(q).is_some_and(|c| c.material == m)),
            None => {
                let m = within.map(|w| w.0);
                -face(CellPos::from_world(at.x, at.y), -dir, &|q| world.get(q).is_some_and(|c| Some(c.material) == m))
            }
        };
        let n = if n.dot(dir) > 0.0 { -n } else { n };
        let (eta, cosi) = (n1 / n2, -dir.dot(n));
        let k = 1.0 - eta * eta * (1.0 - cosi * cosi);
        if k < 0.0 {
            // (Too flat to get out: kept in.)
            dir = (dir + 2.0 * cosi * n).normalize_or(-dir);
            continue;
        }
        dir = (eta * dir + (eta * cosi - k.sqrt()) * n).normalize_or(dir);
        within = next;
        at = p;
    }
    path.push(at);
    (path, None, dir)
}

/// Whether a cast's beam is light (`trace_light`).
pub fn is_light(cast: &Cast) -> bool {
    Look::of(cast) == Look::Light
}

/// The point `d` along a beam's corners.
pub fn along(path: &[Vec2], mut d: f32) -> Vec2 {
    for w in path.windows(2) {
        let len = w[0].distance(w[1]);
        if d <= len {
            return w[0] + (w[1] - w[0]).normalize_or_zero() * d;
        }
        d -= len;
    }
    path.last().copied().unwrap_or_default()
}

/// How a beam's drawn, by what it's of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    /// A writhing rope of flame, licks peeling off it.
    Fire,
    /// A brittle, crackling line, crystals hanging by it.
    Frost,
    /// A hard straight lance, a halo round it, pulses running down it.
    Light,
}

impl Look {
    fn of(cast: &Cast) -> Look {
        match cast.harm {
            crate::creatures::Harm::Fire => Look::Fire,
            crate::creatures::Harm::Frost => Look::Frost,
            _ => Look::Light,
        }
    }
}

/// A beam drawn this tick: its tip, cells across, colour, the tick; how
/// it looks, how long it's been held (s), its focus (0 to 1), whether it
/// plays on something, and whose it is.
#[derive(Clone)]
pub struct Line {
    /// It carries fire (`Cast::fiery`).
    pub fiery: bool,
    pub to: Vec2,
    pub width: f32,
    pub color: (u8, u8, u8),
    pub tick: u64,
    look: Look,
    age: f32,
    focus: f32,
    hit: bool,
    caster: Entity,
    /// Its corners, from the staff to its tip (light turns; the rest: two).
    pub(super) path: Vec<Vec2>,
}

/// A caster's beam as it's held: since when, when last, how focused, and
/// where its tip was.
struct Hold {
    since: u64,
    last: u64,
    focus: f32,
    spot: Vec2,
}

/// Seconds a beam gathers at the staff before it lands on anything.
pub const WINDUP: f32 = 0.1;
/// A beam that stops for no longer than this (ticks) is the same one held
/// (out of mana, it sputters: it doesn't gather again each time).
const HOLD_GAP: u64 = 15;
/// Seconds on one spot to full focus, and seconds of sweeping to lose it.
const FOCUS_IN: f32 = 1.2;
const FOCUS_OUT: f32 = 0.25;
/// Its tip moving no faster than this (cells a tick) is on one spot (a
/// creature walking, followed: still on it).
const STILL: f32 = 3.0;
/// At full focus: this much wider, and this much more of what it carries.
pub const FOCUS_WIDER: f32 = 0.7;
const FOCUS_HARDER: f32 = 1.0;
/// Seconds to swell to its width, and to break up once let go.
const SWELL: f32 = 0.18;
const FADE: f32 = 0.22;

/// The beams held now (each tick's), for drawing; each caster's hold; and
/// the ones let go, breaking up.
#[derive(Resource, Default)]
pub struct Beams {
    pub lines: Vec<Line>,
    holds: HashMap<Entity, Hold>,
    fading: Vec<(Line, f32)>,
}

impl Beams {
    /// `caster` holds its beam this tick, its tip at `tip`: how long it's
    /// been held (s) and its focus (`ramps`: it focuses on one spot).
    pub fn held(&mut self, caster: Entity, tip: Vec2, tick: u64, ramps: bool) -> (f32, f32) {
        let dt = 1.0 / crate::world::TICK_HZ as f32;
        let h = self.holds.entry(caster).or_insert(Hold { since: tick, last: tick, focus: 0.0, spot: tip });
        if h.last + HOLD_GAP < tick {
            *h = Hold { since: tick, last: tick, focus: 0.0, spot: tip };
        }
        let age = (tick - h.since) as f32 * dt;
        if ramps && tick != h.last && age >= WINDUP {
            let on = tip.distance(h.spot) <= STILL;
            h.focus = (h.focus + if on { dt / FOCUS_IN } else { -dt / FOCUS_OUT }).clamp(0.0, 1.0);
        }
        h.spot = tip;
        h.last = tick;
        (age, h.focus)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add(&mut self, cast: &Cast, caster: Entity, path: Vec<Vec2>, width: f32, tick: u64, (age, focus): (f32, f32), hit: bool) {
        let Some(&to) = path.last() else { return };
        self.lines.push(Line { fiery: cast.fiery(), to, width, color: cast.color, tick, look: Look::of(cast), age, focus, hit, caster, path });
    }
}

/// `cast` as a focused beam carries it: its hurt, its heat and its bite
/// that much more (`FOCUS_HARDER` at full focus), and what it eats a cell
/// wider at full.
pub fn focused(cast: &Cast, focus: f32) -> Cast {
    let k = 1.0 + FOCUS_HARDER * focus;
    let mut c = cast.clone();
    for p in &mut c.payloads {
        match p {
            Payload::Damage(d) => *d *= k,
            Payload::Heat { amount, .. } => *amount = (*amount as f32 * k).clamp(i16::MIN as f32, i16::MAX as f32) as i16,
            Payload::Vaporise { radius, power, .. } => {
                *power = (*power as f32 * k).min(255.0) as u8;
                if focus >= 1.0 {
                    *radius += 1;
                }
            }
            _ => {}
        }
    }
    c
}

/// Motes drawn in to the staff while a beam gathers; what a beam that eats
/// throws back up itself; a full-focus beam's spray off what it's on.
pub fn mote(color: (u8, u8, u8), speed: f32, life: f32) -> Emitter {
    Emitter { count: 1.0, life: (life * 0.7, life), colors: vec![(255, 255, 255), color], speed, spread: 0.12, gravity: 0.0, drag: 0.0, size: 1.0, jitter: 0.0, glow: true }
}

#[derive(Resource)]
pub struct BeamCanvas(Canvas);

impl Default for BeamCanvas {
    fn default() -> Self {
        BeamCanvas(Canvas::new("Beams", Z_BEAMS))
    }
}

/// The lights at beams' tips (one each, kept for the next).
#[derive(Resource, Default)]
pub struct BeamLights(Vec<Entity>);

/// Draw the beams held this tick or the last (a frame between two ticks
/// still shows it), and the ones let go, breaking up; forget older ones.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    mut commands: Commands,
    sim: Res<SimWorld>,
    time: Res<Time>,
    mut beams: ResMut<Beams>,
    mut canvas: ResMut<BeamCanvas>,
    mut images: ResMut<Assets<Image>>,
    camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>,
    mut sprites: CanvasSprites,
    mut lights: ResMut<BeamLights>,
    mut glow: Query<(&mut LightSource, &mut Transform), Without<CanvasSprite>>,
) {
    let tick = sim.world.tick();
    let beams = &mut *beams;
    // (A beam let go: its last line breaks up.)
    let stale = |l: &Line| l.tick + 1 < tick;
    for l in beams.lines.iter().filter(|l| stale(l)) {
        let newest = beams.lines.iter().filter(|m| m.caster == l.caster).all(|m| m.tick <= l.tick);
        if newest && l.age >= WINDUP && !beams.fading.iter().any(|(f, _)| f.caster == l.caster && f.tick == l.tick) {
            beams.fading.push((l.clone(), 0.0));
        }
    }
    beams.lines.retain(|l| !stale(l));
    beams.holds.retain(|_, h| h.last + HOLD_GAP >= tick);
    for f in &mut beams.fading {
        f.1 += time.delta_secs();
    }
    beams.fading.retain(|f| f.1 < FADE);
    // (Of each caster's beam, the latest: two ticks in a frame drew two.)
    let mut lines: Vec<&Line> = Vec::new();
    for l in beams.lines.iter().rev() {
        if !lines.iter().any(|m| m.caster == l.caster) {
            lines.push(l);
        }
    }
    // A light at each tip, brighter focused.
    while lights.0.len() < lines.len() {
        lights.0.push(commands.spawn((Name::new("Beam light"), LightSource { color: [0.0; 3], flicker: 0.2 }, Transform::default())).id());
    }
    for (i, &e) in lights.0.iter().enumerate() {
        let Ok((mut light, mut tf)) = glow.get_mut(e) else { continue };
        match lines.get(i) {
            Some(l) if l.age >= WINDUP => {
                let (r, g, b) = l.color;
                let k = 2.2 * (1.0 + 0.8 * l.focus) / 255.0;
                light.color = [r as f32 * k, g as f32 * k, b as f32 * k];
                tf.translation = l.to.extend(0.0);
            }
            _ => light.color = [0.0; 3],
        }
    }
    let Ok((cam, loader)) = camera.single() else { return };
    let any = !lines.is_empty() || !beams.fading.is_empty();
    let Some(mut px) = canvas.0.frame(&mut commands, &mut images, &mut sprites, cam.translation().truncate(), loader.half_extent, any) else { return };
    let t = time.elapsed_secs();
    for (l, gone) in &beams.fading {
        paint(&mut px, l, t, Some(gone / FADE));
    }
    for l in &lines {
        paint(&mut px, l, t, None);
    }
}

/// A spent beam's end: the stretch it dies away over (cells, at most).
const SPENT: f32 = 70.0;

fn hash(a: u32, b: u32, c: u32) -> u32 {
    let mut h = a.wrapping_mul(73856093) ^ b.wrapping_mul(19349663) ^ c.wrapping_mul(83492791);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1e995);
    h ^ (h >> 15)
}

fn unit(a: u32, b: u32, c: u32) -> f32 {
    (hash(a, b, c) % 10_000) as f32 / 10_000.0
}

fn disc(px: &mut crate::canvas::Pixels, at: Vec2, r: f32, c: [u8; 4]) {
    let n = r.ceil() as i32;
    for dy in -n..=n {
        for dx in -n..=n {
            if (dx * dx + dy * dy) as f32 <= r * r + 0.3 {
                px.put(at.x.floor() as i32 + dx, at.y.floor() as i32 + dy, c);
            }
        }
    }
}

/// One beam, a cell at a time: its halo, its sheath, its core, in that
/// order (each over the last); then what its element adds, its bloom where
/// it plays on something, and the glow at the staff. `gone`: let go, this
/// far (0 to 1) through breaking up.
fn paint(px: &mut crate::canvas::Pixels, l: &Line, t: f32, gone: Option<f32>) {
    // (Each leg of it between two corners; the glow at the staff on the
    // first, the bloom on the last.)
    let legs = l.path.len().saturating_sub(1);
    for (i, w) in l.path.windows(2).enumerate() {
        leg(px, l, (w[0], w[1]), (i == 0, i + 1 == legs), i as u32, t, gone);
    }
}

fn leg(px: &mut crate::canvas::Pixels, l: &Line, (from, to): (Vec2, Vec2), (first, last): (bool, bool), nth: u32, t: f32, gone: Option<f32>) {
    let d = to - from;
    let len = d.length();
    if len < 0.5 {
        return;
    }
    let (dir, side) = (d / len, (d / len).perp());
    let frame = (t * 60.0) as u32;
    let id = (l.caster.to_bits() as u32).wrapping_add(nth.wrapping_mul(977));
    let (r, g, b) = l.color;
    let core = [(r as u16 + 510) / 3, (g as u16 + 510) / 3, (b as u16 + 510) / 3].map(|c| c.min(255) as u8);
    let gathering = l.age < WINDUP;
    let swell = {
        let k = ((l.age - WINDUP) / SWELL).clamp(0.0, 1.0);
        k * k * (3.0 - 2.0 * k)
    };
    let thin = gone.map_or(1.0, |f| 1.0 - f);
    let full = l.width * (1.0 + FOCUS_WIDER * l.focus) / 2.0;
    let half = if gathering { 0.5 } else { (full * (0.3 + 0.7 * swell) * thin).max(0.5) };
    // How far off its line it is, a way along it: fire writhes, frost
    // jags (anew every few frames), light is straight. None at its ends.
    let off = |s: f32| -> f32 {
        let ends = ((s / len) * (1.0 - s / len) * 4.0).clamp(0.0, 1.0).sqrt().min((s / 10.0).min(1.0));
        ends * match l.look {
            Look::Fire => (s * 0.13 - t * 11.0).sin() * 1.1 + (s * 0.047 + t * 6.3).sin() * 0.8,
            Look::Frost => {
                let (a, k) = ((s / 6.0).floor(), (s / 6.0).fract());
                let jag = |i: f32| (unit(i as u32, frame / 4, id) - 0.5) * 2.2;
                jag(a) * (1.0 - k) + jag(a + 1.0) * k
            }
            Look::Light => 0.0,
        }
    };
    // (Let go, it breaks into pieces: more of them gone as it goes.)
    let broken = |s: f32| gone.is_some_and(|f| unit((s / 5.0) as u32, id, 7) < f * 1.3);
    let steps = (len * 2.0) as i32;
    let passes: &[u8] = if gathering { &[1] } else { &[0, 1, 2] };
    // Spent (at the end of its reach, on nothing): it doesn't stop dead.
    // Over its last stretch it narrows to nothing, thins and breaks up,
    // the end of it never quite the same length twice.
    let spent = last && !l.hit && !gathering && gone.is_none();
    let tail = (len * 0.4).min(SPENT) * (0.85 + 0.15 * unit(frame / 3, id, 31));
    let left = |s: f32| if spent { ((len - s) / tail.max(1.0)).clamp(0.0, 1.0) } else { 1.0 };
    for &pass in passes {
        for i in 0..=steps {
            let s = i as f32 * 0.5;
            if broken(s) {
                continue;
            }
            let k = left(s);
            if k < 1.0 && unit(i as u32 / 3, frame / 2, id ^ 21) > k * 1.7 + 0.08 {
                continue;
            }
            let at = from + dir * s + side * off(s);
            // (Light: a pulse running down it, its core fatter there.)
            let pulse = l.look == Look::Light && (s - t * 300.0).rem_euclid(46.0) < 7.0;
            let reach = match pass {
                0 => half + if l.look == Look::Light { 2.5 } else { 1.5 } + l.focus,
                1 => half,
                _ => (half * 0.45).max(if half >= 1.0 { 0.5 } else { 0.0 }) + if pulse { 0.6 } else { 0.0 },
            } * k.powf(0.6);
            let mut o = -reach;
            while o <= reach + 0.01 {
                let p = (at + side * o).floor().as_ivec2();
                let h = hash(p.x as u32, p.y as u32, frame);
                let c = match pass {
                    0 => [r, g, b, (38.0 + 40.0 * l.focus + (h % 24) as f32) as u8],
                    1 if gathering => [r, g, b, 90 + (h % 60) as u8],
                    1 => [r, g, b, 170 + (h % 86) as u8],
                    _ => [core[0], core[1], core[2], 255],
                };
                let c = [c[0], c[1], c[2], (c[3] as f32 * k.sqrt()) as u8];
                px.put(p.x, p.y, c);
                o += 0.5;
            }
        }
    }
    if gathering || gone.is_some() {
        if gathering && first {
            disc(px, from, 1.0 + (t * 40.0).sin().abs(), [r, g, b, 200]);
        }
        return;
    }
    match l.look {
        // Licks of flame peeling off it, leaning back.
        Look::Fire => {
            for i in 0..(len / 11.0) as u32 {
                let s = unit(i, frame / 5, id) * len;
                let way = if hash(i, frame / 5, id ^ 9) & 1 == 0 { 1.0 } else { -1.0 };
                let tall = 2 + (hash(i, frame / 5, id ^ 5) % 3) as i32 + (2.0 * l.focus) as i32;
                let grow = ((frame % 5) as f32 + 1.0) / 5.0;
                for k in 0..(tall as f32 * grow).ceil() as i32 {
                    let p = from + dir * (s - k as f32 * 0.8) + side * (off(s) + way * (half + k as f32));
                    let a = 230 - (k * 190 / tall.max(1)).min(200);
                    px.put(p.x.floor() as i32, p.y.floor() as i32, [255, (190 - k * 28).max(70) as u8, 40, a as u8]);
                }
            }
        }
        // Crystals hanging by it, glinting.
        Look::Frost => {
            for i in 0..(len / 7.0) as u32 {
                let s = unit(i, frame / 6, id) * len;
                let out = (unit(i, frame / 6, id ^ 3) - 0.5) * 2.0 * (half + 3.5);
                let p = (from + dir * s + side * (off(s) + out)).floor().as_ivec2();
                px.put(p.x, p.y, [255, 255, 255, 235]);
                if hash(i, frame / 6, id ^ 11) % 3 == 0 {
                    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        px.put(p.x + dx, p.y + dy, [200, 235, 255, 150]);
                    }
                }
            }
        }
        Look::Light => {}
    }
    // Where it plays on something: a bloom, rays out of it.
    if l.hit && last {
        let bloom = 1.6 + half * 0.9 + unit(frame, id, 1) * 1.2;
        for i in 0..6 + (4.0 * l.focus) as u32 {
            let a = unit(i, frame / 2, id) * std::f32::consts::TAU;
            let far = bloom * (1.6 + 1.8 * unit(i, frame / 2, id ^ 2));
            let ray = Vec2::from_angle(a);
            let mut k = bloom * 0.6;
            while k < far {
                let p = (to + ray * k).floor().as_ivec2();
                px.put(p.x, p.y, [r, g, b, (230.0 * (1.0 - k / far)) as u8 + 20]);
                k += 0.5;
            }
        }
        disc(px, to, bloom, [r, g, b, 235]);
        disc(px, to, bloom * 0.55, [255, 255, 255, 255]);
    }
    // (A corner: a glint where it turns.)
    if !last {
        disc(px, to, half + 0.8, [255, 255, 255, 235]);
    }
    if !first {
        return;
    }
    // At the staff: a glow, bigger focused.
    disc(px, from, 1.2 + 1.0 * l.focus + 0.4 * unit(frame, id, 3), [r, g, b, 220]);
    disc(px, from, 0.5 + 0.5 * l.focus, [255, 255, 255, 255]);
}
