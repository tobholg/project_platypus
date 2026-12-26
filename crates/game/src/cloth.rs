//! Cloth: capes, cloaks, rags. A drape is a grid of points (`cols` ×
//! `rows`, `gap` cells apart) tied to their neighbours (across, down,
//! corner to corner, and every other one down, stiffer), its top row
//! pinned to its wearer (a span across its shoulders, in front-facing
//! terms: it swings to the other side as it turns). It falls, trails what
//! it hangs from, is pushed by a breeze, rests on rock. Drawn on a canvas
//! just behind the player (and in front of other creatures): each little
//! quad filled, darker where it's bunched into a fold, its lining where it
//! shows its inside, a darker edge; a torn hem (`torn`) ragged.
//!
//! A scarf's loose end (a creature file's `scarf`) hangs the same way, from
//! the art's `nape`, in the colours of the scarf it's drawn in.
//!
//! Worn: gear in the `Back` slot with a `cape` (gear.ron). Its own: a
//! creature's code can hang more on it (`Drapes::own`).

use std::sync::Arc;

use bevy::prelude::*;
use platypus_sim::rng::hash;
use platypus_sim::{CellPos, Kind};
use serde::Deserialize;

use crate::camera::MainCamera;
use crate::canvas::{Canvas, CanvasSprites};
use crate::creatures::def::Creatures;
use crate::creatures::ghosts::Terrified;
use crate::creatures::{Creature, Health, Kinematics};
use crate::creatures::body::animation::{Animator, animate, body_at};
use crate::gear::Equipment;
use crate::hands::items::Items;
use crate::world::{ChunkLoader, SimWorld, TickSet};

pub struct ClothPlugin;

impl Plugin for ClothPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ClothCanvas>()
            .init_resource::<ClothFront>()
            .add_systems(Update, (wear, draw.after(animate).after(wear)))
            .add_systems(FixedUpdate, hang.in_set(TickSet::Bodies).after(crate::creatures::move_creatures));
    }
}

/// A piece of cloth, as written (gear.ron `cape`, or a creature's code).
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct ClothDef {
    /// Its outside and its lining.
    pub color: (u8, u8, u8),
    pub lining: (u8, u8, u8),
    /// Points across and down, and how far apart (cells).
    pub cols: usize,
    pub rows: usize,
    pub gap: f32,
    /// Where its top is pinned, from its wearer's middle (cells; + is the
    /// way it faces, and up): across from `pin.0` to `pin.1`, at `pin.2`.
    pub pin: (f32, f32, f32),
    /// How torn its hem is (0: whole; 1: up to its whole length in rags).
    pub torn: f32,
    /// How heavy (1: a cape's; more falls harder, swings less).
    pub weight: f32,
    /// Drawn in front of its wearer (a cloak), not behind (a cape).
    pub front: bool,
    /// How hard it falls away behind its wearer (cells/s²: a cape off the
    /// shoulders, not straight down its back).
    pub behind: f32,
    /// Where it may hang from where it's pinned (degrees: 0 straight down,
    /// + behind its wearer, 90 straight out behind, 180 straight up): from
    /// `arc.0` (a little in front) to `arc.1` (up over its head, falling).
    /// Never round its front, however it's flung: it can't wind round.
    pub arc: (f32, f32),
}

impl Default for ClothDef {
    fn default() -> Self {
        ClothDef { color: (150, 38, 36), lining: (96, 26, 28), cols: 5, rows: 9, gap: 2.5, pin: (-4.0, 1.0, 5.0), torn: 0.0, weight: 1.0, front: false, behind: 0.0, arc: (-15.0, 165.0) }
    }
}

/// One drape hanging on something: its points and where they were.
#[derive(Clone, Debug)]
pub struct Drape {
    pub def: Arc<ClothDef>,
    /// Worn (from its gear: replaced as its gear changes) or its own.
    worn: bool,
    /// Its scarf's loose end (changes with its gear too).
    scarf: bool,
    idle_lift: f32,
    pts: Vec<Vec2>,
    prev: Vec<Vec2>,
    /// Each column's tear (quads off its hem); its seed.
    tears: Vec<usize>,
    /// Facing when last hung (it swings across as it turns).
    facing: f32,
    /// How much of it shows (a ghost's: less than all).
    pub alpha: f32,
    /// If set, measure the pin span from this moving point on the sprite.
    pub anchor: Option<&'static str>,
    /// Fraction of gravity offset at the hem, tapering to zero at the pins.
    pub lift: f32,
}

impl Drape {
    fn cape(def: &ClothDef, lift: f32, seed: u64) -> Self {
        let mut d = Self::new(Arc::new(def.clone()), seed);
        d.worn = true;
        d.idle_lift = lift;
        d
    }

    fn scarf(def: Arc<ClothDef>, seed: u64) -> Self {
        let mut d = Self::new(def, seed ^ 0x5CA2F);
        d.scarf = true;
        d.anchor = Some("nape");
        d.idle_lift = 1.1;
        d
    }

    pub fn new(def: Arc<ClothDef>, seed: u64) -> Drape {
        let tears = (0..def.cols).map(|i| ((hash(&[seed, i as u64, 0xC107]) % 1000) as f32 / 1000.0 * def.torn * (def.rows - 1) as f32) as usize).collect();
        Drape { def, worn: false, scarf: false, idle_lift: 0., pts: Vec::new(), prev: Vec::new(), tears, facing: 1.0, alpha: 1.0, anchor: None, lift: 0.0 }
    }

}

/// What's hanging on something.
#[derive(Component, Default)]
pub struct Drapes(pub Vec<Drape>);

impl Drapes {
    /// Hang `def` on it, its own (a creature's code).
    pub fn own(&mut self, def: Arc<ClothDef>, seed: u64) {
        self.0.push(Drape::new(def, seed));
    }

    /// Moved all at once, with what wears it (a blink): not dragged there.
    pub fn shift(&mut self, by: Vec2) {
        for d in &mut self.0 {
            for p in d.pts.iter_mut().chain(d.prev.iter_mut()) {
                *p += by;
            }
        }
    }
}

/// Its scarf's loose end, in the colours of the scarf it's drawn in: what's
/// worn over it last that recolours one (`F` lit, `f`), or its art's own.
fn scarf_of(def: &crate::creatures::def::CreatureDef, items: &Items, eq: &Equipment) -> Option<Arc<ClothDef>> {
    let cloth = def.scarf.as_ref()?;
    let art = def.art_file.as_ref()?;
    let looks: Vec<&platypus_art::dress::Skin> = crate::gear::look::skins_of(items, &eq.worn.iter().flatten().cloned().collect::<Vec<_>>());
    let dyed = |c: char| {
        let worn = looks.iter().rev().flat_map(|s| s.recolor.iter()).find_map(|r| r.colors.get(&c));
        worn.or_else(|| art.palette.get(&c)).map(|c| c.rgba()).map(|c| (c[0], c[1], c[2]))
    };
    Some(Arc::new(ClothDef { color: dyed('F')?, lining: dyed('f')?, ..cloth.clone() }))
}

/// Its gear changed: what it wears on its back hung on it (and what it
/// took off taken down), and its scarf's loose end (none over a cape) in
/// the colours it's now in.
fn wear(mut commands: Commands, items: Option<Res<Items>>, creatures: Res<Creatures>, mut q: Query<(Entity, &Creature, &Equipment, Option<&mut Drapes>), Changed<Equipment>>) {
    let Some(items) = items else { return };
    for (e, c, eq, drapes) in &mut q {
        let cape = eq.pieces(&items).find_map(|s| {
            let gear = items.def(s.item).gear.as_ref()?;
            Some((gear.cape.as_ref()?, gear.cape_lift))
        });
        let backed = crate::gear::look::backed(&items, eq.worn.iter().flatten());
        let scarf = creatures.get(&c.kind).filter(|_| !backed).and_then(|def| scarf_of(def, &items, eq));
        // Switching weapons must not reset cloth in mid-swing.
        let same = |x: &Drape| match (cape, &scarf) {
            (Some((def, lift)), _) if x.worn => *x.def == *def && x.idle_lift == lift,
            (_, Some(def)) if x.scarf => x.def == *def,
            _ => !x.worn && !x.scarf,
        };
        let hang = |d: &mut Drapes| {
            d.0.retain(same);
            if let Some((def, lift)) = cape
                && !d.0.iter().any(|x| x.worn)
            {
                d.0.push(Drape::cape(def, lift, e.to_bits()));
            }
            if let Some(def) = &scarf
                && !d.0.iter().any(|x| x.scarf)
            {
                d.0.push(Drape::scarf(def.clone(), e.to_bits()));
            }
        };
        if let Some(mut d) = drapes {
            hang(&mut d);
        } else if cape.is_some() || scarf.is_some() {
            let mut d = Drapes::default();
            hang(&mut d);
            commands.entity(e).insert(d);
        }
    }
}

const DT: f32 = (1.0 / crate::world::TICK_HZ) as f32;
/// At the edge of its arc, each column (from the back) this much less far
/// up than the one behind it (degrees).
const FAN: f32 = 10.0;
/// Flapping as its wearer rushes along: at this speed (cells/s) as hard
/// as this (cells/s²), more going faster.
const FLUTTER: (f32, f32) = (300.0, 2600.0);
/// How hard cloth falls (× its weight), how much of its swing it keeps a
/// tick, the breeze's push (cells/s²); ties pulled true this many times a
/// tick; pinned further than this from where it was (a teleport): hung
/// again from scratch.
const FALL: f32 = 700.0;
const KEEP: f32 = 0.982;
const BREEZE: f32 = 40.0;
const PASSES: usize = 8;
const JUMP: f32 = 40.0;

/// (`turn`: the wearer turned, weightless (`zerog::Turning`), as a unit
/// vector: the span across its shoulders turned with it.)
fn pin_at(def: &ClothDef, pos: Vec2, turn: Vec2, facing: f32, i: usize) -> Vec2 {
    let u = if def.cols > 1 { i as f32 / (def.cols - 1) as f32 } else { 0.5 };
    let x = def.pin.0 + (def.pin.1 - def.pin.0) * u;
    pos + turn.rotate(Vec2::new(x * facing, def.pin.2))
}

// The ends of the collar are authored on both torso parts. Their angle
// follows the player's lean, independent of the weapon arm and hitbox.
fn collar(a: &Animator, k: &Kinematics, turn: Vec2) -> Option<(Vec2, Vec2)> {
    Some((drawn_at(a, k, turn, "cape_outer")?, drawn_at(a, k, turn, "cape_inner")?))
}

/// A named point of the frame it shows, as it's drawn (turned with it).
fn drawn_at(a: &Animator, k: &Kinematics, turn: Vec2, key: &str) -> Option<Vec2> {
    let def = &a.def;
    let (w, h) = def.sprite.frame;
    let &(x, y) = def.rig.as_ref()?.anchors.get(key)?.get(&a.shown)?;
    let local = Vec2::new((x as f32 + 0.5 - w as f32 * 0.5) * a.drawn_facing(k), h as f32 * 0.5 - y as f32 - 0.5);
    Some(k.body.pos + turn.rotate(body_at(def, k) + local * def.scale))
}

fn seam((a, b): (Vec2, Vec2), cols: usize, i: usize) -> Vec2 {
    a.lerp(b, i as f32 / (cols - 1).max(1) as f32)
}

/// Each drape falls, swings and settles, pinned to its wearer (weightless,
/// it floats, nothing to blow it: `zerog`).
fn hang(
    sim: Res<SimWorld>,
    time: Res<Time>,
    mut q: Query<(&mut Drapes, &Kinematics, Option<&crate::zerog::Turning>, Option<&Animator>)>,
) {
    let t = time.elapsed_secs();
    let solid = |p: Vec2| sim.world.get(CellPos::from_world(p.x, p.y)).is_some_and(|c| !c.is_air() && matches!(sim.world.materials().phys(c.material).kind, Kind::Static | Kind::Powder));
    for (mut drapes, k, turning, anim) in &mut q {
        let (pos, facing) = (k.body.pos, k.loco.facing);
        let turn = Vec2::from_angle(turning.map_or(0.0, |t| t.angle));
        let g = crate::zerog::gravity_at(&sim, pos.y);
        // (Rushing through the air, it flaps: as hard as it goes.)
        let rush = (k.body.vel.length() / FLUTTER.0).min(1.5);
        for d in drapes.0.iter_mut() {
            let pos = d.anchor.zip(anim)
                .and_then(|(name, a)| if d.scarf { drawn_at(a, k, turn, name) } else { crate::creatures::custom::frame_anchor(a, k, name, "") })
                .unwrap_or(pos);
            let def = d.def.clone();
            let (cols, rows, gap) = (def.cols, def.rows, def.gap);
            let idx = |i: usize, j: usize| j * cols + i;
            let shoulders = anim.filter(|_| d.worn).and_then(|a| collar(a, k, turn));
            let facing = if d.worn || d.scarf { anim.map_or(facing, |a| a.drawn_facing(k)) } else { facing };
            let pin = |i| match shoulders {
                Some(span) => seam(span, cols, i),
                None => pin_at(&def, pos, turn, facing, i),
            };
            if d.idle_lift > 0. {
                // Briefly lift the loose ends in still air, with a long quiet interval.
                let pulse = ((t * 1.09 + 0.6 * (t * 0.47).sin()).cos() - 0.57).max(0.) / 0.43;
                d.lift = d.idle_lift * pulse * pulse * (1. - rush * 6.).max(0.);
            }
            let fresh = d.pts.len() != cols * rows || d.pts.first().is_some_and(|p| p.distance(pin(0)) > JUMP);
            if fresh {
                d.pts = (0..rows).flat_map(|j| (0..cols).map(move |i| (i, j))).map(|(i, j)| pin(i) - Vec2::Y * gap * j as f32).collect();
                d.prev = d.pts.clone();
            }
            d.facing = facing;
            // Fall, trail, the breeze.
            for j in 1..rows {
                for i in 0..cols {
                    let n = idx(i, j);
                    let v = (d.pts[n] - d.prev[n]) * KEEP;
                    let breeze = ((t * 1.7 + i as f32 * 0.6 + j as f32 * 0.35).sin() * 0.6 + (t * 0.53).sin() * 0.4) * BREEZE * if d.scarf { 3.0 } else { 1.0 } * (j as f32 / rows as f32);
                    d.prev[n] = d.pts[n];
                    let away = -facing * def.behind * (j as f32 / rows as f32);
                    let up = (j as f32 / rows as f32) * rush * FLUTTER.1;
                    let flap = Vec2::new((t * 19.0 + j as f32 * 1.3 + i as f32 * 0.7).sin(), (t * 23.0 + j as f32 * 0.9).cos() * 0.5) * up;
                    let weight = def.weight * (1.0 - d.lift * j as f32 / (rows - 1) as f32);
                    d.pts[n] += v + (Vec2::new(breeze * g + away, -FALL * weight * g) + flap) * DT * DT;
                }
            }
            // Ties pulled true; the top row held where it's pinned.
            let ties = |a: usize, b: usize, rest: f32, stiff: f32, pts: &mut Vec<Vec2>, top: usize| {
                let dlt = pts[b] - pts[a];
                let len = dlt.length().max(1e-4);
                let fix = dlt * ((1.0 - rest / len) * stiff);
                match (a < top, b < top) {
                    (true, true) => {}
                    (true, false) => pts[b] -= fix,
                    (false, true) => pts[a] += fix,
                    (false, false) => {
                        pts[a] += fix * 0.5;
                        pts[b] -= fix * 0.5;
                    }
                }
            };
            // Narrow gathers at the shoulder open into full-width pleats.
            let collar_gap = pin(0).distance(pin(cols - 1)) / (cols - 1).max(1) as f32;
            let width = |j: usize| {
                if !d.worn { return gap; }
                let u = j as f32 / (rows - 1) as f32;
                collar_gap + (gap - collar_gap) * (u * 1.45).min(1.)
            };
            for _ in 0..PASSES {
                for i in 0..cols {
                    d.pts[idx(i, 0)] = pin(i);
                }
                // (Out of rock as it's pulled true, too: what lies on the
                // ground slides along it.)
                for n in cols..cols * rows {
                    lift_out(&solid, &mut d.pts[n], &mut d.prev[n]);
                }
                for j in 0..rows {
                    let across = width(j);
                    let diag = if d.worn { gap.hypot((across + width(j + 1)) * 0.5) } else { gap * std::f32::consts::SQRT_2 };
                    for i in 0..cols {
                        if i + 1 < cols {
                            ties(idx(i, j), idx(i + 1, j), across, 1.0, &mut d.pts, cols);
                        }
                        if j + 1 < rows {
                            ties(idx(i, j), idx(i, j + 1), gap, 1.0, &mut d.pts, cols);
                            if i + 1 < cols {
                                ties(idx(i, j), idx(i + 1, j + 1), diag, 0.5, &mut d.pts, cols);
                                ties(idx(i + 1, j), idx(i, j + 1), diag, 0.5, &mut d.pts, cols);
                            }
                        }
                        if j + 2 < rows {
                            ties(idx(i, j), idx(i, j + 2), gap * 2.0, 0.3, &mut d.pts, cols);
                        }
                    }
                }
            }
            // Within its arc behind its wearer: a point swung past it (flung
            // over its head, round its front) is put back on its edge, its
            // swing that way gone.
            // (Fanned: the rearmost column may go furthest up, the rest a
            // little less each: at its edge it's still cloth, not a line.)
            // In a crawl the back lies nearly flat. Route the first folds
            // over the hips so the hem trails along the floor behind them.
            let low = (d.worn || d.scarf) && k.loco.crouching;
            let lo = if low { def.arc.0.max(48.) } else { def.arc.0 }.to_radians();
            for j in 1..rows {
                // (A scarf's end goes out over the shoulder and the pack,
                // then hangs.)
                let lo = if d.scarf && !low { lo * (1.0 - 0.5 * j as f32 / (rows - 1) as f32) } else { lo };
                for i in 0..cols {
                    let hi = (def.arc.1 - i as f32 * FAN).max(lo.to_degrees()).to_radians();
                    let n = idx(i, j);
                    let o = d.pts[idx(i, 0)];
                    // (Its down: the wearer's, turned as it's turned.)
                    let v = Vec2::new(turn.x, -turn.y).rotate(d.pts[n] - o);
                    let len = v.length();
                    if len < 1e-3 {
                        continue;
                    }
                    // (Its angle: from straight down toward behind.)
                    let a = (-v.x * facing).atan2(-v.y);
                    if a < lo || a > hi {
                        let a = a.clamp(lo, hi);
                        let p = o + turn.rotate(Vec2::new(-a.sin() * facing, -a.cos())) * len;
                        d.pts[n] = p;
                        d.prev[n] = p;
                    }
                }
            }
            // Resting on rock: lifted out onto it (not held where it was: it
            // drags along the ground, not snags).
            for n in cols..cols * rows {
                lift_out(&solid, &mut d.pts[n], &mut d.prev[n]);
            }
        }
    }
}

/// A point in rock lifted up out of it (onto its surface, a few cells at
/// most), its fall stopped, dragging a little along it.
fn lift_out(solid: &impl Fn(Vec2) -> bool, p: &mut Vec2, prev: &mut Vec2) {
    if !solid(*p) {
        return;
    }
    let start = *p;
    for _ in 0..LIFT {
        p.y += 1.0;
        if !solid(*p) {
            p.y = p.y.floor();
            // (Resting on it: no fall into it, a little friction along it.)
            prev.y = p.y;
            prev.x = prev.x + (p.x - prev.x) * 0.3;
            return;
        }
    }
    // (Deep in rock: left where it was going; it'll pull free.)
    *p = start;
}

/// Lifted out of rock at most this many cells a pass.
const LIFT: usize = 6;

/// Cloth's canvas: just behind the player (z 11), in front of the rest.
#[derive(Resource)]
pub struct ClothCanvas(Canvas);

impl Default for ClothCanvas {
    fn default() -> Self {
        ClothCanvas(Canvas::new("Cloth", 10.95))
    }
}

/// Cloth drawn over its wearer (`front`): over the tallest creatures.
#[derive(Resource)]
pub struct ClothFront(Canvas);

impl Default for ClothFront {
    fn default() -> Self {
        ClothFront(Canvas::new("Cloth over", 11.25))
    }
}

fn shade((r, g, b): (u8, u8, u8), k: f32) -> [u8; 4] {
    [(r as f32 * k).min(255.0) as u8, (g as f32 * k).min(255.0) as u8, (b as f32 * k).min(255.0) as u8, 255]
}

/// Fill the triangle `a b c` with `col`.
fn tri(px: &mut crate::canvas::Pixels, a: Vec2, b: Vec2, c: Vec2, col: [u8; 4]) {
    let lo = a.min(b).min(c).floor().as_ivec2();
    let hi = a.max(b).max(c).ceil().as_ivec2();
    let area = (b - a).perp_dot(c - a);
    if area.abs() < 1e-3 {
        return;
    }
    for y in lo.y..=hi.y {
        for x in lo.x..=hi.x {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let w0 = (b - p).perp_dot(c - p) / area;
            let w1 = (c - p).perp_dot(a - p) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 >= -0.02 && w1 >= -0.02 && w2 >= -0.02 {
                px.put(x, y, col);
            }
        }
    }
}

/// Every drape, quad by quad: its outside or its lining, darker where it's
/// bunched and further down, its hem and sides edged; behind its wearer
/// (a cape) or in front (rags over a body).
#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    mut canvas: ResMut<ClothCanvas>,
    mut front: ResMut<ClothFront>,
    mut images: ResMut<Assets<Image>>,
    camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>,
    q: Query<(&Drapes, Option<&Animator>, Option<&Kinematics>, Option<&crate::zerog::Turning>, Option<&Visibility>, Option<&Health>, Option<&Terrified>)>,
    mut sprites: CanvasSprites,
    (fixed, virt): (Res<Time<Fixed>>, Res<Time<Virtual>>),
) {
    let Ok((cam, loader)) = camera.single() else { return };
    let between = if virt.is_paused() { 1.0 } else { fixed.overstep_fraction() };
    let (centre, half) = (cam.translation().truncate(), loader.half_extent);
    for (canvas, in_front) in [(&mut canvas.0, false), (&mut front.0, true)] {
        let any = q.iter().any(|(d, ..)| d.0.iter().any(|x| x.def.front == in_front));
        let Some(mut px) = canvas.frame(&mut commands, &mut images, &mut sprites, centre, half, any) else { continue };
        for (drapes, anim, k, turning, seen, health, terror) in &q {
            // (Out of sight, its body lying there instead: what it wore
            // doesn't hang in the air.)
            let gone = seen.is_some_and(|v| *v == Visibility::Hidden);
            for d in drapes.0.iter().filter(|x| x.def.front == in_front && !(gone && (x.worn || x.scarf))) {
                let turn = Vec2::from_angle(turning.map_or(0., |t| t.angle));
                let span = anim.zip(k).and_then(|(a, k)| match d.anchor {
                    _ if d.worn => collar(a, k, turn),
                    Some(name) if d.scarf => {
                        let (at, facing) = (drawn_at(a, k, turn, name)?, a.drawn_facing(k));
                        Some((pin_at(&d.def, at, turn, facing, 0), pin_at(&d.def, at, turn, facing, d.def.cols - 1)))
                    }
                    _ => None,
                });
                // (A scarf lies over its wearer: a tick ahead of the picture,
                // at a dash's speed, it would be across its face.)
                let off = k.filter(|_| d.scarf).map_or(Vec2::ZERO, |k| (k.prev_pos - k.body.pos) * (1.0 - between));
                // (Just hit, it blinks with its wearer, whom it lies over.)
                let alpha = health.filter(|_| d.scarf && !terror.is_some_and(|t| t.held())).map_or(1.0, crate::creatures::blink_alpha);
                draw_drape(&mut px, d, span, off, alpha);
            }
        }
    }
}

/// (`span`: where this frame's seam is; `off`: all of it moved, to where
/// its wearer is drawn between ticks; `alpha`: over its own.)
fn draw_drape(px: &mut crate::canvas::Pixels, d: &Drape, span: Option<(Vec2, Vec2)>, off: Vec2, alpha: f32) {
    let def = &d.def;
    let (cols, rows) = (def.cols, def.rows);
    if d.pts.len() != cols * rows || d.alpha <= 0.01 {
        return;
    }
    let thin = |c: [u8; 4]| [c[0], c[1], c[2], (c[3] as f32 * d.alpha.min(1.0) * alpha) as u8];
    // Animation can advance between physics ticks. Meet this frame's
    // collar exactly, tapering the adjustment through the first folds.
    let p = |i: usize, j: usize| {
        let at = d.pts[j * cols + i];
        if j < 4 && let Some(span) = span {
            return at + off + (seam(span, cols, i) - d.pts[i]) * (1. - j as f32 * 0.25);
        }
        at + off
    };
    let kept = |i: usize, j: usize| j + 1 < rows - d.tears[i].min(rows - 2);
    for j in 0..rows - 1 {
        for i in 0..cols - 1 {
            if !kept(i, j) {
                continue;
            }
            let (a, b, c, e) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
            // (Bunched: narrower than it lies flat; turned: its inside
            // showing.)
            let wide = ((b.x - a.x).abs() + (c.x - e.x).abs()) * 0.5 / def.gap;
            let fold = 0.55 + 0.45 * wide.clamp(0.0, 1.0);
            let fold = if d.worn {
                let ridge = [0.92, 1.24, 0.73, 1.09, 0.85, 1.12, 0.77][i % 7];
                (0.75 + 0.25 * wide.clamp(0., 1.)) * ridge
            } else if d.scarf { fold.max(0.86) } else { fold };
            let down = 1.0 - 0.18 * j as f32 / rows as f32;
            let inside = (b - a).perp_dot(e - a) * d.facing > 0.0;
            let col = thin(shade(if inside { def.lining } else { def.color }, fold * down));
            tri(px, a, b, c, col);
            tri(px, a, c, e, col);
        }
    }
    // Its edges: the sides, and the hem (each column's own).
    // (A scarf is too narrow for a cape's: it would be all edge.)
    let edge = thin(shade(def.color, if d.scarf { 0.6 } else { 0.45 }));
    let line = |px: &mut crate::canvas::Pixels, a: Vec2, b: Vec2| {
        let steps = (a.distance(b) * 1.5).ceil().max(1.0) as i32;
        for s in 0..=steps {
            let q = a.lerp(b, s as f32 / steps as f32).floor().as_ivec2();
            px.put(q.x, q.y, edge);
        }
    };
    for j in 0..rows - 1 {
        if kept(0, j) {
            line(px, p(0, j), p(0, j + 1));
        }
        if kept(cols - 2, j) {
            line(px, p(cols - 1, j), p(cols - 1, j + 1));
        }
    }
    for i in 0..cols - 1 {
        let j = (rows - 1 - d.tears[i].min(rows - 2)).max(1);
        line(px, p(i, j), p(i + 1, j));
    }
}

/// A hanging chain of links (`n`, `gap` apart), held at its top: it falls,
/// swings and trails what holds it. (Not cloth, but it hangs as cloth
/// does; a creature's code draws it with `draw_links`.)
#[derive(Clone, Debug, Default)]
pub struct Links {
    pts: Vec<Vec2>,
    prev: Vec<Vec2>,
    n: usize,
    gap: f32,
}

impl Links {
    pub fn new(n: usize, gap: f32) -> Links {
        Links { pts: Vec::new(), prev: Vec::new(), n, gap }
    }

    pub fn points(&self) -> &[Vec2] {
        &self.pts
    }

    /// A tick: held at `top`, falling `fall` cells/s².
    pub fn swing(&mut self, top: Vec2, fall: f32) {
        if self.pts.len() != self.n || self.pts[0].distance(top) > JUMP {
            self.pts = (0..self.n).map(|i| top - Vec2::Y * self.gap * i as f32).collect();
            self.prev = self.pts.clone();
        }
        for i in 1..self.n {
            let v = (self.pts[i] - self.prev[i]) * 0.97;
            self.prev[i] = self.pts[i];
            self.pts[i] += v - Vec2::Y * fall * DT * DT;
        }
        for _ in 0..6 {
            self.pts[0] = top;
            for i in 1..self.n {
                let d = self.pts[i] - self.pts[i - 1];
                let len = d.length().max(1e-4);
                let fix = d * (1.0 - self.gap / len);
                if i == 1 {
                    self.pts[i] -= fix;
                } else {
                    self.pts[i - 1] += fix * 0.5;
                    self.pts[i] -= fix * 0.5;
                }
            }
        }
        self.pts[0] = top;
    }
}

/// Links drawn through `pts`: light and dark by turns, two cells thick.
pub fn draw_links(px: &mut crate::canvas::Pixels, pts: &[Vec2], light: [u8; 4], dark: [u8; 4]) {
    let mut n = 0u32;
    let mut last = IVec2::MAX;
    for pair in pts.windows(2) {
        let steps = (pair[0].distance(pair[1]) * 1.5).ceil().max(1.0) as i32;
        for s in 0..=steps {
            let p = pair[0].lerp(pair[1], s as f32 / steps as f32).floor().as_ivec2();
            if p == last {
                continue;
            }
            last = p;
            n += 1;
            px.put(p.x, p.y, if (n / 2).is_multiple_of(2) { light } else { dark });
            px.put(p.x, p.y - 1, dark);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::items::{Stack, test_items};

    /// The player's scarf's loose end comes out of the scarf drawn, in every
    /// frame of every clip, and in its colours, whatever's worn over it.
    #[test]
    fn the_scarf_hangs_from_the_neck_in_its_own_colours() {
        let creatures = Creatures::load_for_tests();
        let def = creatures.get("player").unwrap();
        let art = def.rig.as_ref().unwrap();
        for (clip, c) in &art.clips {
            for f in &c.frames {
                let &(x, y) = art.anchors["nape"].get(f).unwrap_or_else(|| panic!("{clip}: no nape in frame {f}"));
                assert!((-1..=1).any(|dx| (-1..=1).any(|dy| art.frames[*f].opaque(x + dx, y + dy))), "{clip} frame {f}: off the body");
            }
        }
        let items = test_items();
        let own = def.art_file.as_ref().unwrap().palette[&'F'].rgba();
        let mut eq = Equipment::default();
        assert_eq!(scarf_of(def, &items, &eq).unwrap().color, (own[0], own[1], own[2]));
        let mail = Stack::new(items.id("chainmail").unwrap(), 1);
        let slot = (0..eq.worn.len()).find(|&k| Equipment::fits(&items, k, &mail)).unwrap();
        eq.worn[slot] = Some(mail);
        assert_eq!(scarf_of(def, &items, &eq).unwrap().color, (62, 112, 118), "the mail's teal one");
    }
}
