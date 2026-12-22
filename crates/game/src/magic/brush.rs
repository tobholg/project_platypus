//! Brushes (`Carrier::Brush`): a spell held like a beam that paints. Each
//! tick it's held, a stream runs from the hand to the cursor (stopped by
//! what's in the way: it doesn't paint through rock; a stronger brush,
//! `through`, paints wherever the cursor is), and the stroke since
//! the last tick is painted, `radius` round: each open cell it covers sets
//! solid (`solid`: ice) if it's held up (touching real ground, or a cell
//! this brush painted that's held up: walls, ledges, bridges, arches, as
//! tall and as far as the mana lasts), and is otherwise its loose
//! form (`loose`: snow), falling. Each cell set costs `per_cell` mana (a
//! loose one half); out of mana, it stops. Never in a body.
//!
//! What it passes over freezes: a liquid that freezes (water) turns to ice
//! (`solid`) and holds what's painted on it (a pool frozen over, a wall
//! built off it); painted ice is set deeply cold (`COLD`), so it lasts in a
//! warm place; and everything round the stroke is chilled (`CHILL`): the
//! ground under it frosts over (`render`'s rime), water near it freezes.
//!
//! It isn't a ruler: the brush wobbles side to side along a stroke
//! (`WOBBLE`), swells and thins as it goes (`LUMPS`: smooth noise over
//! the world), and its rim sets only some of its cells each pass, so edges
//! come out ragged; under an overhang, ice now and then grows an icicle.
//!
//! As a cell sets, its element shows it (`Brush::look`: frost glitters and
//! tinkles, flames lick up and whoosh), the stream's motes running down it
//! to the cursor. A brush's cells may be kept a while (`lasts`: flames
//! that die come back till then, `keep`); its loose form, if it's a flame,
//! is embers, falling and dying (catching what burns where they land).
//!
//! A painted wall of fire is a wall: what walks into it (but the player)
//! is flared at (`flare`: a burst of flame, a hit, again each second it's
//! in it, and thrown back out as light as it is), and what hunts stops at
//! its edge (`wary`) unless it's mindless (`heedless`: zombies, rats,
//! slimes charge through).

use bevy::prelude::*;
use platypus_sim::{Cell, CellPos, Kind, World};
use std::collections::HashMap;

use crate::magic::runes::Emitter;

/// Where each caster's stroke was last tick: the cursor's end, the tick.
#[derive(Resource, Default)]
pub struct Strokes(HashMap<Entity, (Vec2, u64)>);

/// The cells brushes have set solid (what holds up more painted on it).
#[derive(Resource, Default)]
pub struct Painted(std::collections::HashSet<CellPos>);

/// Painted cells kept (`Brush::lasts`): what's kept there, how long more.
#[derive(Resource, Default)]
pub struct Kept(HashMap<CellPos, (platypus_sim::MaterialId, f32)>);

/// A kept cell gone (a flame died) comes back with this chance a tick
/// (/256): a sheet of flame, flickering.
const REKINDLE: u8 = 130;
/// Embers: how long they live (ticks), how they fall.
const EMBER_LIFE: u16 = 40;
const EMBER_FALL: f32 = 0.12;

/// Kept cells: what's died comes back now and then, till their time's up.
pub fn keep(time: Res<Time>, mut sim: ResMut<crate::world::SimWorld>, mut kept: ResMut<Kept>) {
    if kept.0.is_empty() {
        return;
    }
    let dt = time.delta_secs();
    let world = &mut sim.world;
    let mats = world.materials().clone();
    let mut rng = platypus_sim::rng::Rng::seeded(&[world.tick(), 0xCEE9]);
    kept.0.retain(|&p, (m, left)| {
        *left -= dt;
        if *left <= 0.0 {
            return false;
        }
        let gone = world.get(p).is_some_and(|c| c.is_air() || (c.material != *m && matches!(mats.phys(c.material).kind, Kind::Gas)));
        if gone && rng.chance(REKINDLE) {
            world.set(p, mats.spawn(*m, &mut rng));
        }
        true
    });
}

/// Steps along a stroke (cells): a cell at a time, so a quick drag paints a
/// line, not dots.
const STEP: f32 = 1.0;
/// The stream's motes a tick, and the setting cells' glitter (one in this
/// many cells set gets some).
const STREAM_MOTES: usize = 3;
const GLITTER_ONE_IN: u64 = 3;
/// Setting cells sound at most every this many ticks.
pub const SOUND_TICKS: u64 = 7;
/// The painted cells are looked over (melted ones forgotten) this often.
const TIDY_EVERY: u64 = 120;
/// The wobble: this far either side (cells), its sway this long (cells
/// along the stroke).
const WOBBLE: f32 = 1.1;
const SWAY: f32 = 9.0;
/// The brush swells and thins this much (a share of its radius, either
/// way), over lumps this big (cells).
const LUMPS: (f32, f32) = (0.35, 4.0);
/// Its rim (past this share of its reach): each pass, a cell there sets
/// only this often.
const RIM: f32 = 0.65;
const RIM_SETS: f32 = 0.45;
/// A cell set with open air under it grows an icicle this often (one in
/// so many), this long at most (cells).
const ICICLE_ONE_IN: u64 = 14;
const ICICLE_MOST: i32 = 4;
/// Painted ice is set this much colder than round it (°C), so it lasts.
const COLD: i16 = -70;
/// Round each step of a stroke, this much heat taken (°C, less to the rim),
/// this far past the brush (cells), down to this cold at most (°C): what's
/// under it frosts, and no colder.
const CHILL: i32 = 6;
const CHILL_PAST: i32 = 4;
const CHILL_TO: i32 = -20;

/// What's round `at`, `r` cells, chilled (`CHILL`, less to the rim), never
/// below `CHILL_TO`; what freezes, freezing as the world has it, and any open
/// flames or burning foreground/background wood walls are quenched cleanly!
fn chill(world: &mut World, at: CellPos, r: i32) {
    let mats = world.materials().clone();
    let steam = mats.id("steam");
    for dy in -r..=r {
        for dx in -r..=r {
            let d2 = dx * dx + dy * dy;
            if d2 > r * r {
                continue;
            }
            let p = at.offset(dx, dy);
            let fg_blocks_bg = if let Some(c) = world.get(p) {
                let ph = mats.phys(c.material);
                if ph.kind == Kind::Fire {
                    if let Some(st) = steam
                        && platypus_sim::rng::hash(&[p.x as u64, p.y as u64, world.tick()]).is_multiple_of(4)
                    {
                        let mut rng = platypus_sim::rng::Rng::seeded(&[p.x as u64, p.y as u64, world.tick()]);
                        world.set(p, mats.spawn(st, &mut rng));
                    } else {
                        world.set(p, platypus_sim::Cell::AIR);
                    }
                    false
                } else if !c.is_air() && matches!(ph.kind, Kind::Static | Kind::Powder | Kind::Liquid) {
                    let mut cold = c;
                    if cold.flags & platypus_sim::cell::flags::BURNING != 0 {
                        cold.heat = cold.heat.saturating_sub(140).min(60);
                        cold.flags &= !platypus_sim::cell::flags::BURNING;
                        world.set(p, cold);
                    } else if let Some(t) = world.temperature(p)
                        && t > CHILL_TO
                    {
                        let k = 1.0 - (d2 as f32).sqrt() / r as f32;
                        let take = ((CHILL as f32 * (0.3 + 0.7 * k)) as i32).max(1).min(t - CHILL_TO);
                        cold.heat = cold.heat.saturating_sub(take as i16);
                        world.set(p, cold);
                    }
                    matches!(ph.kind, Kind::Static | Kind::Powder)
                } else {
                    false
                }
            } else {
                true
            };
            // Quench burning background wood walls behind open air / flames too!
            if !fg_blocks_bg
                && let Some(mut b) = world.get_bg(p)
                && !b.is_air()
                && b.flags & platypus_sim::cell::flags::BURNING != 0
            {
                b.heat = b.heat.saturating_sub(140).min(60);
                b.flags &= !platypus_sim::cell::flags::BURNING;
                world.set_bg(p, b);
            }
        }
    }
}

/// Smooth value noise (0..1) over the world, lumps `size` cells across.
pub(super) fn lumps(x: f32, y: f32, size: f32, salt: u64) -> f32 {
    let (fx, fy) = (x / size, y / size);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let v = |i: f32, j: f32| (platypus_sim::rng::hash(&[i as i64 as u64, j as i64 as u64, salt]) % 10_000) as f32 / 10_000.0;
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(tx), s(ty));
    let a = v(x0, y0) + (v(x0 + 1.0, y0) - v(x0, y0)) * sx;
    let b = v(x0, y0 + 1.0) + (v(x0 + 1.0, y0 + 1.0) - v(x0, y0 + 1.0)) * sx;
    a + (b - a) * sy
}

/// What a brush is (`Carrier::Brush`).
pub struct Brush<'a> {
    pub solid: &'a str,
    pub loose: &'a str,
    pub radius: f32,
    pub range: f32,
    pub per_cell: f32,
    /// Off a cell as it sets; along the stream.
    pub look: Option<&'a Emitter>,
    pub stream: Option<&'a Emitter>,
    /// Paints where the cursor is, whatever's between.
    pub through: bool,
    /// What it sets is kept this long (s; 0: left to the world).
    pub lasts: f32,
}

/// One tick of a brush held: `caster` painting from `from` toward its aim
/// (`dir`, `aim` away), with `mana` to spend. Solid brushes skip all bodies in
/// `boxes`; fiery brushes only skip the caster and return every non-caster body
/// touched by the stroke so TNT bundles, barrels, enemies, and corpses ignite
/// reliably. Returns `(laid_any_cells, touched_entities)`.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    world: &mut World,
    strokes: &mut Strokes,
    painted: &mut Painted,
    kept: &mut Kept,
    sparks: &mut crate::vfx::Sparks,
    caster: Entity,
    from: Vec2,
    dir: Vec2,
    aim: f32,
    brush: &Brush,
    mana: &mut f32,
    boxes: &[(Entity, Vec2, Vec2)],
) -> (bool, Vec<Entity>) {
    let mats = world.materials().clone();
    let (Some(solid), Some(loose)) = (mats.id(brush.solid), mats.id(brush.loose)) else { return (false, Vec::new()) };
    // (Ice: set deeply cold, chilling round it, growing icicles. Fire: non-solid,
    // paints right onto enemies/explosives/props and ignites them!)
    let icy = mats.phys(solid).above_at <= 5 && mats.phys(solid).kind == Kind::Static;
    let fiery = mats.phys(solid).kind == Kind::Fire;
    let tick = world.tick();
    // (Forget what's melted or been dug, now and then.)
    if tick.is_multiple_of(TIDY_EVERY) {
        painted.0.retain(|p| kept.0.contains_key(p) || world.get(*p).is_some_and(|c| c.material == solid));
    }
    // To the cursor, or as near as the way's open: through what it's
    // painted itself (or it grows back along its own stroke toward the
    // hand), not through rock.
    let reach = aim.min(brush.range);
    let mut tip = from + dir * reach;
    // (A stronger brush: wherever the cursor is, rock between or not.)
    let steps = if brush.through { 0 } else { (reach * 2.0) as i32 };
    for i in 1..=steps {
        let p = from + dir * (i as f32 * 0.5);
        let c = CellPos::from_world(p.x, p.y);
        let clear = world.get(c).is_some_and(|cell| cell.is_air() || matches!(mats.phys(cell.material).kind, Kind::Gas | Kind::Fire | Kind::Plant) || (cell.material == solid && painted.0.contains(&c)));
        if !clear {
            // (Short of what stopped it: painting against a wall lays on it.)
            tip = p - dir * 0.6;
            break;
        }
    }
    // The stroke: from last tick's end (held on), else just here.
    let last = strokes.0.get(&caster).filter(|(_, t)| tick.saturating_sub(*t) <= 2).map_or(tip, |(p, _)| *p);
    strokes.0.insert(caster, (tip, tick));
    // The stream's motes, running out to the cursor.
    if let Some(e) = brush.stream {
        for i in 0..STREAM_MOTES {
            let k = ((tick * 7 + i as u64 * 13) % 17) as f32 / 17.0;
            sparks.emit(e, 1, from.lerp(tip, k), (tip - from).normalize_or(Vec2::X), Vec2::ZERO);
        }
    }
    let open = |w: &World, p: CellPos| w.get(p).is_some_and(|c| c.is_air() || matches!(mats.phys(c.material).kind, Kind::Gas | Kind::Plant));
    let in_body = |p: CellPos| {
        let c = Vec2::new(p.x as f32 + 0.5, p.y as f32 + 0.5);
        boxes.iter().any(|&(e, pos, half)| (!fiery || e == caster) && ((c - pos).abs() - half).max_element() < 0.5)
    };
    let on_target = |p: CellPos| {
        if !fiery {
            return false;
        }
        let c = Vec2::new(p.x as f32 + 0.5, p.y as f32 + 0.5);
        boxes.iter().any(|&(e, pos, half)| e != caster && ((c - pos).abs() - half).max_element() < 0.5)
    };
    // Held up by what's round it: real ground, a painted cell (a kept one all
    // its time, flickering out or not: a wall of flame stands on the flames
    // under it), or for fiery brushes, a target body it's painting directly on.
    let held = |w: &World, painted: &Painted, kept: &Kept, p: CellPos| -> bool {
        on_target(p)
            || [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)].into_iter().any(|(dx, dy)| {
                let q = p.offset(dx, dy);
                if painted.0.contains(&q) {
                    w.get(q).is_some_and(|c| c.material == solid) || kept.0.contains_key(&q)
                } else {
                    w.get(q).is_some_and(|c| !c.is_air() && matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder))
                }
            })
    };
    let mut rng = platypus_sim::rng::Rng::seeded(&[tick, caster.to_bits(), 0xB2A5]);
    let steps = (last.distance(tip) / STEP).ceil().max(1.0) as usize;
    let along = (tip - last).normalize_or(Vec2::X);
    let across = Vec2::new(-along.y, along.x);
    let r = brush.radius;
    let mut set = false;
    let mut touched: Vec<Entity> = Vec::new();
    for s in 0..=steps {
        let mut at = last.lerp(tip, s as f32 / steps as f32);
        // (A wobble across the stroke, slow, by where along the world it is.)
        let sway = lumps(at.x + at.y, 0.0, SWAY, 0x5EA7) * 2.0 - 1.0;
        at += across * sway * WOBBLE;
        if fiery {
            let reach = r * (1.0 + LUMPS.0) + 0.5;
            let reach2 = reach * reach;
            for &(e, pos, half) in boxes {
                if e == caster || touched.contains(&e) {
                    continue;
                }
                let closest = Vec2::new(at.x.clamp(pos.x - half.x, pos.x + half.x), at.y.clamp(pos.y - half.y, pos.y + half.y));
                if at.distance_squared(closest) <= reach2 {
                    touched.push(e);
                }
            }
        }
        let (cx, cy) = (at.x.floor() as i32, at.y.floor() as i32);
        let ri = (r * (1.0 + LUMPS.0)).ceil() as i32;
        let mut loose_here = false;
        for dy in -ri..=ri {
            for dx in -ri..=ri {
                let p = CellPos::new(cx + dx, cy + dy);
                // (Its reach here: swelling and thinning over the world.)
                let reach = r * (1.0 + LUMPS.0 * (lumps(p.x as f32, p.y as f32, LUMPS.1, 0x1B5) * 2.0 - 1.0));
                let d = ((dx * dx + dy * dy) as f32).sqrt();
                if d > reach + 0.3 {
                    continue;
                }
                // (The rim: ragged, a cell now and then a pass.)
                if d > reach * RIM && !rng.chance((RIM_SETS * 255.0) as u8) {
                    continue;
                }
                if in_body(p) {
                    continue;
                }
                // (A liquid that freezes: frozen, ground to build on.)
                if let Some(c) = world.get(p).filter(|c| !c.is_air() && mats.phys(c.material).kind == Kind::Liquid && mats.phys(c.material).below_into == solid) {
                    let _ = c;
                    if *mana < brush.per_cell {
                        return (set, touched);
                    }
                    *mana -= brush.per_cell;
                    let mut ice: Cell = mats.spawn(solid, &mut rng);
                    ice.heat = COLD;
                    world.set(p, ice);
                    painted.0.insert(p);
                    set = true;
                    continue;
                }
                if !open(world, p) {
                    continue;
                }
                // Fiery brush sweeping over flammable background walls (wood
                // panels/beams) lights them cleanly, matching fire ray/jet.
                if fiery
                    && let Some(b) = world.get_bg(p)
                    && !b.is_air()
                    && mats.phys(b.material).flammability > 0
                    && b.flags & platypus_sim::cell::flags::BURNING == 0
                    && rng.chance(64)
                {
                    world.apply_edit(&platypus_sim::WorldEdit::Ignite { center: p, radius: 1 });
                }
                if held(world, painted, kept, p) {
                    if *mana < brush.per_cell {
                        return (set, touched);
                    }
                    *mana -= brush.per_cell;
                    let mut c: Cell = mats.spawn(solid, &mut rng);
                    if icy {
                        c.heat = COLD;
                    }
                    world.set(p, c);
                    painted.0.insert(p);
                    if brush.lasts > 0.0 {
                        kept.0.insert(p, (solid, brush.lasts));
                    }
                    set = true;
                    // (Open under it: now and then an icicle.)
                    if icy && platypus_sim::rng::hash(&[p.x as u64, p.y as u64, 0x1C1C]).is_multiple_of(ICICLE_ONE_IN) {
                        let long = 1 + (platypus_sim::rng::hash(&[p.x as u64, p.y as u64, 0x1C1D]) % ICICLE_MOST as u64) as i32;
                        for k in 1..=long {
                            let q = p.offset(0, -k);
                            if !open(world, q) || in_body(q) || *mana < brush.per_cell {
                                break;
                            }
                            *mana -= brush.per_cell;
                            let mut ic: Cell = mats.spawn(solid, &mut rng);
                            ic.heat = COLD;
                            world.set(q, ic);
                            painted.0.insert(q);
                        }
                    }
                    if let Some(e) = brush.look
                        && platypus_sim::rng::hash(&[p.x as u64, p.y as u64, tick]).is_multiple_of(GLITTER_ONE_IN)
                    {
                        sparks.emit(e, e.count as usize, Vec2::new(p.x as f32 + 0.5, p.y as f32 + 0.5), Vec2::Y, Vec2::ZERO);
                    }
                } else {
                    loose_here = true;
                }
            }
        }
        // (Round it, chilled, down to `CHILL_TO`: the ground under it
        // frosts, water near it freezes.)
        if icy && s % 2 == 0 {
            chill(world, CellPos::new(cx, cy), ri + CHILL_PAST);
        }
        // In the open: its loose form, a flake or two falling from here.
        if loose_here && *mana >= brush.per_cell * 0.5 {
            *mana -= brush.per_cell * 0.5;
            if mats.phys(loose).kind == Kind::Fire {
                // (A flame's loose form: embers, drifting down, dying.)
                let ember = mats.spawn(loose, &mut rng);
                let drift = [(rng.next_u32() as f32 / u32::MAX as f32 - 0.5) * 0.3, -0.05];
                world.emit(platypus_sim::Particle { gravity: EMBER_FALL, ..platypus_sim::Particle::new([at.x, at.y], drift, ember, EMBER_LIFE, platypus_sim::Landing::Settle) });
            } else {
                world.spill_heated([at.x, at.y], [0.0, -1.0], loose, if icy { COLD } else { 0 }, 1, 0.15, 1.2);
            }
        }
    }
    (set, touched)
}

/// A painted flame's flare: its hit (fire), how often while a creature's in
/// it (s), how hard it throws it back out (cells/s, over the root of its
/// heft) and up.
const FLARE_HIT: f32 = 15.0;
const FLARE_EVERY: f32 = 1.0;
const FLARE_THROW: (f32, f32) = (190.0, 110.0);
/// What hunts stops this far short of a painted flame (cells past its box).
const WARY_AHEAD: i32 = 6;

/// A painted flame here (kept, burning).
fn painted_fire(world: &World, kept: &Kept, p: CellPos) -> bool {
    kept.0.get(&p).is_some_and(|&(m, _)| world.materials().phys(m).kind == Kind::Fire)
}

type Flared<'a> = (
    Entity,
    &'a mut crate::creatures::Kinematics,
    &'a mut crate::creatures::Health,
    &'a crate::creatures::body::animation::Animator,
    Option<&'a crate::creatures::body::elements::Coated>,
    Has<crate::creatures::custom::explosive::Explosive>,
);

/// What walks into a painted wall of fire (but the player): a flare.
#[allow(clippy::too_many_arguments)]
pub fn flare(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<crate::world::SimWorld>,
    kept: Res<Kept>,
    coatings: Res<crate::creatures::body::elements::Coatings>,
    mut q: Query<Flared, Without<crate::creatures::player::LocalPlayer>>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut since: Local<HashMap<Entity, f32>>,
) {
    let dt = time.delta_secs();
    for t in since.values_mut() {
        *t += dt;
    }
    since.retain(|_, t| *t < FLARE_EVERY * 2.0);
    if kept.0.is_empty() {
        return;
    }
    let world = &sim.world;
    for (e, mut k, mut h, anim, coated, is_explosive) in &mut q {
        if h.hp <= 0.0 || since.get(&e).is_some_and(|t| *t < FLARE_EVERY) {
            continue;
        }
        let (lo, hi) = k.body.cells_at(k.body.pos);
        // (Where it touches the flames: their middle, to be thrown from.)
        let (mut sum, mut n) = (Vec2::ZERO, 0);
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                if painted_fire(world, &kept, CellPos::new(x, y)) {
                    sum += Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    n += 1;
                }
            }
        }
        if n == 0 {
            continue;
        }
        since.insert(e, 0.0);
        let at = sum / n as f32;
        if is_explosive {
            // Light its fuse cleanly so TNT bundles/barrels sizzle and blow up
            // on their fuse instead of bypassing it with instant 15-HP shatter!
            crate::creatures::body::elements::catch_fire(&mut commands, e, &h, coated, &coatings, 0.85);
            sparks.emit(&FLARE, (FLARE.count as usize) / 2, at, Vec2::Y, Vec2::ZERO);
            sounds.write(crate::sound::PlaySound::at("ignite", at).volume(0.85).pitch(0.95));
            continue;
        }
        let dealt = h.harm_by(FLARE_HIT, crate::creatures::Harm::Fire, || crate::death::Cause::new("A wall of fire", "burned"));
        crate::creatures::body::hurt::spell(&mut commands, e, &h, FLARE_HIT, dealt, crate::creatures::Harm::Fire, at, Vec2::Y, false);
        crate::creatures::body::elements::catch_fire(&mut commands, e, &h, coated, &coatings, 0.6);
        // Thrown back out the way it came in, as light as it is.
        let away = (k.body.pos.x - at.x).signum();
        let away = if away == 0.0 { -k.body.vel.x.signum() } else { away };
        let heft = anim.def.heft.max(0.5).sqrt();
        let k = &mut *k;
        k.loco.knock(&mut k.body, Vec2::new(away * FLARE_THROW.0 / heft, FLARE_THROW.1 / heft), 0.25);
        sparks.emit(&FLARE, FLARE.count as usize, at, Vec2::Y, Vec2::ZERO);
        sounds.write(crate::sound::PlaySound::at("ignite", at).volume(0.9).pitch(0.8));
    }
}

/// What hunts stops at the edge of a painted wall of fire rather than walk
/// in (unless it's mindless: `heedless`); out of one, it may go any way.
pub fn wary(sim: Res<crate::world::SimWorld>, kept: Res<Kept>, mut q: Query<(&crate::creatures::Kinematics, &mut crate::creatures::Controls, &crate::creatures::body::animation::Animator), Without<crate::creatures::player::LocalPlayer>>) {
    if kept.0.is_empty() {
        return;
    }
    let world = &sim.world;
    for (k, mut c, anim) in &mut q {
        let dir = c.0.move_x.signum();
        if anim.def.heedless || dir == 0.0 {
            continue;
        }
        let (lo, hi) = k.body.cells_at(k.body.pos);
        let front = if dir > 0.0 { hi.x } else { lo.x };
        let ahead = (1..=WARY_AHEAD).any(|d| (lo.y..=hi.y).step_by(2).any(|y| painted_fire(world, &kept, CellPos::new(front + d * dir as i32, y))));
        if ahead {
            c.0.move_x = 0.0;
            c.0.jump = false;
        }
    }
}

/// A flare off a painted flame as something walks in.
static FLARE: std::sync::LazyLock<Emitter> = std::sync::LazyLock::new(|| Emitter {
    count: 26.0,
    life: (0.25, 0.6),
    colors: vec![(255, 245, 200), (255, 170, 60), (220, 70, 20)],
    speed: 90.0,
    spread: 1.6,
    gravity: -120.0,
    drag: 3.0,
    size: 1.0,
    jitter: 0.0,
    glow: true,
});

#[cfg(test)]
mod tests {
    use super::*;
    use platypus_sim::{Chunk, ChunkPos, MaterialTable};
    use std::sync::Arc;

    #[test]
    fn fire_brush_engulfs_and_touches_tnt_while_ice_brush_avoids_bodies() {
        let mats = Arc::new(MaterialTable::from_ron(include_str!("../../../../assets/data/materials.ron")).unwrap());
        let mut world = World::new(1, mats.clone());
        world.insert_chunk(Chunk::filled(ChunkPos::new(0, 0), Cell::AIR));
        let stone = mats.expect_id("stone");
        let mut rng = platypus_sim::rng::Rng::seeded(&[1]);
        for x in 0..64 {
            for y in 0..10 {
                world.set(CellPos::new(x, y), mats.spawn(stone, &mut rng));
            }
        }
        let caster = Entity::from_bits(1);
        let tnt = Entity::from_bits(2);
        let tnt_pos = Vec2::new(32.0, 16.0);
        let tnt_half = Vec2::new(4.5, 6.0);
        let boxes = [(caster, Vec2::new(10.0, 18.0), Vec2::new(5.0, 8.0)), (tnt, tnt_pos, tnt_half)];

        let fire_brush = Brush { solid: "fire", loose: "fire", radius: 2.8, range: 260.0, per_cell: 0.15, look: None, stream: None, through: false, lasts: 5.0 };
        let (mut strokes, mut painted, mut kept, mut sparks) = (Strokes::default(), Painted::default(), Kept::default(), crate::vfx::Sparks::default());
        let mut mana = 100.0;
        let dir = (tnt_pos - Vec2::new(10.0, 16.0)).normalize();
        let (laid, touched) = paint(&mut world, &mut strokes, &mut painted, &mut kept, &mut sparks, caster, Vec2::new(10.0, 16.0), dir, 22.0, &fire_brush, &mut mana, &boxes);
        assert!(laid, "fire brush aimed directly at a TNT bundle must paint flames on it");
        assert!(touched.contains(&tnt), "fire brush must report the TNT bundle as touched so it ignites immediately");
        assert!(!touched.contains(&caster), "fire brush must never self-ignite its caster");
        let e = world.exposure(CellPos::new(27, 10), CellPos::new(36, 22));
        assert!(e.ignites && e.flames > 0.0, "TNT bundle cells must be exposed to the painted flames: {e:?}");

        // Solid ice brush must still refuse to paint inside the TNT bundle's box.
        let mut ice_world = World::new(1, mats.clone());
        ice_world.insert_chunk(Chunk::filled(ChunkPos::new(0, 0), Cell::AIR));
        for x in 0..64 {
            for y in 0..10 {
                ice_world.set(CellPos::new(x, y), mats.spawn(stone, &mut rng));
            }
        }
        let ice_brush = Brush { solid: "ice", loose: "snow", radius: 3.4, range: 280.0, per_cell: 0.15, look: None, stream: None, through: false, lasts: 0.0 };
        let (mut s2, mut p2, mut k2) = (Strokes::default(), Painted::default(), Kept::default());
        let mut mana2 = 100.0;
        let (_, ice_touched) = paint(&mut ice_world, &mut s2, &mut p2, &mut k2, &mut sparks, caster, Vec2::new(10.0, 16.0), dir, 22.0, &ice_brush, &mut mana2, &boxes);
        assert!(ice_touched.is_empty(), "ice brush should not report fire-ignition targets");
        let ice_id = mats.expect_id("ice");
        for y in 11..21 {
            for x in 28..36 {
                assert!(ice_world.get(CellPos::new(x, y)).is_none_or(|c| c.material != ice_id), "ice brush must never entomb bodies");
            }
        }
    }
}
