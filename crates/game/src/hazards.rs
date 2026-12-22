//! The caves' hazards, and what gives them away (survivable, if you heed
//! it): read off the world's cells, not the plan, so they hold for what
//! the player's dug, built and flooded as well as for what was generated.
//!
//! - **Drips**: under liquid held up by a few cells of rock (the caves'
//!   perched pockets, `worldgen::caves::Pocket`; a pool over a thin floor),
//!   drops fall from the ceiling now and then and splash below. Dig up
//!   there and it all comes down on you.
//! - **Cave-ins**: a loose roof (the caves' loose sand and gravel, ore
//!   glinting in it) trickles grains on whoever's under it. Disturb it (dig
//!   into it, blast near it, a quake) and it rumbles, and a moment later
//!   all of it that's joined comes down (`CaveIns`).
//! - Silvery firedamp burns on contact and can light other gas. Golden methane
//!   warns the player via the safety lamp, hiss and torch sputter. Both
//!   catch at a naked wick. Switch off with L or use a safety lamp.
//! - Only explosive gases build damaging fireballs. The simulation separately
//!   handles detonations in dense explosive gases.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use platypus_sim::particles::{Landing, Particle};
use platypus_sim::rng::Rng;
use platypus_sim::{Cell, CellPos, Kind, MaterialId, cell::flags};

use crate::creatures::Kinematics;
use crate::creatures::player::LocalPlayer;
use crate::sound::PlaySound;
use crate::world::{SimWorld, TickSet};

pub struct HazardsPlugin;

impl Plugin for HazardsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CaveIns>()
            .init_resource::<Methane>()
            .add_systems(FixedUpdate, (drips, trickles, cave_ins, firedamp).after(TickSet::Bodies).before(TickSet::Cells))
            .add_systems(FixedUpdate, whoomph.after(TickSet::Cells));
    }
}

/// Where drips are looked for: this far round the player (cells, across
/// and up and down), this many cells tried a tick (a pocket drips about
/// once a second or two, a bigger one more).
const DRIP_REACH: (i32, i32) = (220, 130);
const DRIP_TRIES: usize = 5;
/// How deep a pocket's liquid may be looked down through, and how thick the
/// rock under it may be, for it to drip (cells).
const DRIP_DEEP: i32 = 30;
const DRIP_ROOF: i32 = 8;

/// Drips under perched liquid near the player, each splashing where it
/// lands (a drop's worth of sound, late by its fall).
fn drips(mut sim: ResMut<SimWorld>, player: Query<&Kinematics, With<LocalPlayer>>, mut rng: Local<Option<Rng>>, mut splashes: Local<Vec<(u32, Vec2)>>, mut sounds: MessageWriter<PlaySound>) {
    let rng = rng.get_or_insert_with(|| Rng::seeded(&[0xD219]));
    let unit = |rng: &mut Rng| rng.next_u32() as f32 / u32::MAX as f32;
    splashes.retain_mut(|(ticks, at)| {
        *ticks = ticks.saturating_sub(1);
        if *ticks == 0 {
            sounds.write(PlaySound::at("drip", *at).volume(0.8));
        }
        *ticks > 0
    });
    let Ok(k) = player.single() else { return };
    let c = CellPos::from_world(k.body.pos.x, k.body.pos.y);
    let mats = sim.materials().clone();
    let kind = |sim: &SimWorld, p: CellPos| sim.world.get(p).map(|cell| (cell, mats.phys(cell.material).kind));
    for _ in 0..DRIP_TRIES {
        let p = c.offset(((unit(rng) * 2.0 - 1.0) * DRIP_REACH.0 as f32) as i32, ((unit(rng) * 2.0 - 1.0) * DRIP_REACH.1 as f32) as i32);
        let Some((wet, Kind::Liquid)) = kind(&sim, p) else { continue };
        // Down through it to its bottom, down through what holds it up, to
        // open air under that.
        let Some(bottom) = (1..=DRIP_DEEP).find(|&d| kind(&sim, p.offset(0, -d)).is_none_or(|(_, k)| k != Kind::Liquid)) else { continue };
        let roof = (0..=DRIP_ROOF).find(|&d| kind(&sim, p.offset(0, -bottom - d)).is_none_or(|(_, k)| !matches!(k, Kind::Static | Kind::Powder)));
        let Some(roof) = roof.filter(|&r| r > 0) else { continue };
        let under = p.offset(0, -bottom - roof);
        if !kind(&sim, under).is_some_and(|(_, k)| matches!(k, Kind::Empty | Kind::Gas)) {
            continue;
        }
        let drop = mats.spawn(wet.material, rng);
        let at = [under.x as f32 + 0.2 + 0.6 * unit(rng), under.y as f32 + 0.9];
        sim.world.emit(Particle::new(at, [0.0, -0.05], drop, 240, Landing::Vanish));
        // Its splash, when it's fallen as far as the floor.
        let fall = (1..240).find(|&d| !kind(&sim, under.offset(0, -d)).is_some_and(|(_, k)| matches!(k, Kind::Empty | Kind::Gas))).unwrap_or(240);
        let ticks = (2.0 * fall as f32 / platypus_sim::particles::GRAVITY).sqrt() as u32 + 1;
        splashes.push((ticks, Vec2::new(at[0], (under.y - fall + 1) as f32)));
    }
}

/// What a loose roof is (the caves': `worldgen::caves::Loose`), and what's
/// in it that comes down with it (its nuggets).
const LOOSE: [&str; 2] = ["loose_sand", "loose_gravel"];
const NUGGETS: [&str; 3] = ["copper_ore", "iron_ore", "amethyst"];

/// Trickles: looked for this far round the player (cells), this many
/// ceilings tried a tick, one in this many of a loose one's tries trickling.
const TRICKLE_REACH: (i32, i32) = (130, 90);
const TRICKLE_TRIES: usize = 3;
const TRICKLE_ONE_IN: u32 = 5;

/// Loose roofs near the player, counted a tile at a time (`TILE` cells
/// square) every `SCAN_EVERY` ticks, this far round (cells): a tile with
/// fewer than last time was disturbed.
const TILE: i32 = 16;
const SCAN_EVERY: u64 = 15;
const SCAN_REACH: (i32, i32) = (160, 112);
/// A shake this hard (`fx::Trauma`: a blast, a quake) brings down the loose
/// roofs this near the player.
const SHAKEN: f32 = 0.45;
const SHAKEN_REACH: f32 = 150.0;
/// A cave-in: the loose cells joined to where it starts, this far from it at
/// most (and this many); the rumble's warning (ticks) before it comes down;
/// how long it takes coming down (ticks, lowest first).
const CAVE_IN_REACH: i32 = 60;
const CAVE_IN_MOST: usize = 5_000;
const CAVE_IN_WARNING: u64 = 45;
const CAVE_IN_FALLING: usize = 24;
/// What it does to whoever it comes down on: a cell of it over them this
/// much (gravel half as much again), this much at most.
const CAVE_IN_HURTS: f32 = 0.16;
const CAVE_IN_WORST: f32 = 25.0;

/// Loose roofs: what was counted, and the cave-ins under way.
#[derive(Resource, Default)]
pub struct CaveIns {
    counts: HashMap<(i32, i32), u32>,
    /// Tiles a cave-in's own falling empties (not disturbed: let be) till
    /// this tick.
    busy: HashMap<(i32, i32), u64>,
    claimed: HashSet<CellPos>,
    pub under_way: Vec<CaveIn>,
    shaken: bool,
}

pub struct CaveIn {
    /// Lowest first.
    pub cells: Vec<CellPos>,
    pub at: Vec2,
    /// The tick it gives way.
    pub falls: u64,
    done: usize,
}

/// Grains trickling from loose ceilings near the player (now and then a
/// whisper of it), each the colour of what it'll come down as.
fn trickles(mut sim: ResMut<SimWorld>, player: Query<&Kinematics, With<LocalPlayer>>, mut rng: Local<Option<Rng>>, mut hushed: Local<u64>, mut sounds: MessageWriter<PlaySound>) {
    let rng = rng.get_or_insert_with(|| Rng::seeded(&[0x7121]));
    let unit = |rng: &mut Rng| rng.next_u32() as f32 / u32::MAX as f32;
    let Ok(k) = player.single() else { return };
    let c = CellPos::from_world(k.body.pos.x, k.body.pos.y);
    let mats = sim.materials().clone();
    let loose: Vec<MaterialId> = LOOSE.iter().filter_map(|n| mats.id(n)).collect();
    let open = |sim: &SimWorld, p: CellPos| sim.world.get(p).is_some_and(|cell| matches!(mats.phys(cell.material).kind, Kind::Empty | Kind::Gas));
    let tick = sim.world.tick();
    for _ in 0..TRICKLE_TRIES {
        let p = c.offset(((unit(rng) * 2.0 - 1.0) * TRICKLE_REACH.0 as f32) as i32, ((unit(rng) * 2.0 - 1.0) * TRICKLE_REACH.1 as f32) as i32);
        if !open(&sim, p) {
            continue;
        }
        let Some(up) = (1..90).find(|&d| !open(&sim, p.offset(0, d))) else { continue };
        let roof = p.offset(0, up);
        let Some(cell) = sim.world.get(roof).filter(|cell| loose.contains(&cell.material)) else { continue };
        if !rng.next_u32().is_multiple_of(TRICKLE_ONE_IN) {
            continue;
        }
        let grain = mats.phys(cell.material).crumbles_into;
        for _ in 0..2 + rng.next_u32() % 3 {
            let g = mats.spawn(grain, rng);
            let at = [roof.x as f32 + (unit(rng) * 5.0 - 2.5), roof.y as f32 - 0.2];
            sim.world.emit(Particle::new(at, [0.0, -0.02 - 0.08 * unit(rng)], g, 150, Landing::Vanish));
        }
        if tick >= *hushed {
            *hushed = tick + 50;
            sounds.write(PlaySound::at("mine_dirt", Vec2::new(roof.x as f32, roof.y as f32)).volume(0.22).pitch(1.6));
        }
    }
}

/// Loose roofs disturbed near the player rumble, then come down: each tile
/// counted against last time (fewer: dug, blown away), and a hard shake
/// brings down whatever's near.
#[allow(clippy::too_many_arguments)]
fn cave_ins(
    mut sim: ResMut<SimWorld>,
    mut roofs: ResMut<CaveIns>,
    mut trauma: ResMut<crate::fx::Trauma>,
    player: Query<&Kinematics, With<LocalPlayer>>,
    mut bodies: Query<(&Kinematics, &mut crate::creatures::Health), Without<crate::creatures::Dormant>>,
    mut rng: Local<Option<Rng>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let rng = rng.get_or_insert_with(|| Rng::seeded(&[0xCA7E]));
    let unit = |rng: &mut Rng| rng.next_u32() as f32 / u32::MAX as f32;
    let mats = sim.materials().clone();
    let loose: Vec<MaterialId> = LOOSE.iter().filter_map(|n| mats.id(n)).collect();
    let nuggets: Vec<MaterialId> = NUGGETS.iter().filter_map(|n| mats.id(n)).collect();
    let tick = sim.world.tick();
    let is = |sim: &SimWorld, p: CellPos, of: &[MaterialId]| sim.world.get(p).is_some_and(|cell| of.contains(&cell.material));
    let roofs = &mut *roofs;
    roofs.busy.retain(|_, until| *until > tick);

    // Where it starts.
    let mut starts: Vec<CellPos> = Vec::new();
    if let Ok(k) = player.single() {
        let c = CellPos::from_world(k.body.pos.x, k.body.pos.y);
        let shaken = trauma.0 >= SHAKEN;
        let shook = shaken && !roofs.shaken;
        roofs.shaken = shaken;
        if tick.is_multiple_of(SCAN_EVERY) || shook {
            let (tx0, ty0) = ((c.x - SCAN_REACH.0).div_euclid(TILE), (c.y - SCAN_REACH.1).div_euclid(TILE));
            let (tx1, ty1) = ((c.x + SCAN_REACH.0).div_euclid(TILE), (c.y + SCAN_REACH.1).div_euclid(TILE));
            let mut counts = HashMap::new();
            for ty in ty0..=ty1 {
                for tx in tx0..=tx1 {
                    let mut n = 0;
                    let mut any = None;
                    for y in ty * TILE..(ty + 1) * TILE {
                        for x in tx * TILE..(tx + 1) * TILE {
                            let p = CellPos::new(x, y);
                            if is(&sim, p, &loose) {
                                n += 1;
                                any = any.or(Some(p));
                            }
                        }
                    }
                    let Some(any) = any else { continue };
                    counts.insert((tx, ty), n);
                    let disturbed = roofs.counts.get(&(tx, ty)).is_some_and(|&was| n < was) && !roofs.busy.contains_key(&(tx, ty));
                    let near = Vec2::new(any.x as f32, any.y as f32).distance(k.body.pos) < SHAKEN_REACH;
                    if disturbed || shook && near {
                        starts.push(any);
                    }
                }
            }
            roofs.counts = counts;
        }
    }

    // Each start: the loose roof joined to it (and the nuggets in it).
    for start in starts {
        if roofs.claimed.contains(&start) {
            continue;
        }
        let mut cells = Vec::new();
        let mut seen = HashSet::from([start]);
        let mut todo = vec![start];
        while let Some(p) = todo.pop() {
            cells.push(p);
            if cells.len() >= CAVE_IN_MOST {
                break;
            }
            if !is(&sim, p, &loose) {
                continue;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
                let n = p.offset(dx, dy);
                if (n.x - start.x).abs().max((n.y - start.y).abs()) > CAVE_IN_REACH || roofs.claimed.contains(&n) || !seen.insert(n) {
                    continue;
                }
                if is(&sim, n, &loose) || is(&sim, n, &nuggets) {
                    todo.push(n);
                }
            }
        }
        cells.sort_by_key(|p| (p.y, p.x));
        let sum = cells.iter().fold(Vec2::ZERO, |s, p| s + Vec2::new(p.x as f32, p.y as f32));
        let at = sum / cells.len() as f32;
        let falls = tick + CAVE_IN_WARNING;
        for p in &cells {
            roofs.claimed.insert(*p);
            roofs.busy.insert((p.x.div_euclid(TILE), p.y.div_euclid(TILE)), falls + CAVE_IN_FALLING as u64 + SCAN_EVERY * 2);
        }
        sounds.write(PlaySound::at("thunder", at).pitch(0.6 + 0.2 * unit(rng)).volume((cells.len() as f32 / 800.0).clamp(0.35, 1.0)));
        if let Ok(k) = player.single()
            && k.body.pos.distance(at) < 200.0
        {
            trauma.0 = (trauma.0 + 0.2).min(1.0);
        }
        info!("hazards: a cave-in of {} cells at ({:.0}, {:.0}), coming down in {CAVE_IN_WARNING} ticks", cells.len(), at.x, at.y);
        roofs.under_way.push(CaveIn { cells, at, falls, done: 0 });
    }

    // Under way: rumbling (grains shaken loose), then coming down, lowest
    // first, the nuggets with it.
    for cave in &mut roofs.under_way {
        if tick < cave.falls {
            if tick.is_multiple_of(4) {
                let p = cave.cells[(rng.next_u32() as usize) % cave.cells.len().min(400)];
                if let Some(cell) = sim.world.get(p).filter(|cell| loose.contains(&cell.material)) {
                    let g = mats.spawn(mats.phys(cell.material).crumbles_into, rng);
                    sim.world.emit(Particle::new([p.x as f32 + unit(rng), p.y as f32 - 0.2], [0.0, -0.05], g, 150, Landing::Vanish));
                }
            }
            continue;
        }
        if cave.done == 0 {
            // Whoever's under it is hit by what's over them (as it lands:
            // its fall's about as long as its coming down).
            let gravel = mats.id("loose_gravel");
            for (k, mut h) in &mut bodies {
                let (lo, hi) = k.body.cells_at(k.body.pos);
                let over: f32 = cave
                    .cells
                    .iter()
                    .filter(|p| (lo.x..=hi.x).contains(&p.x) && p.y > hi.y && p.y < hi.y + 160)
                    .map(|p| if sim.world.get(*p).map(|c| c.material) == gravel { 1.5 } else { 1.0 })
                    .sum();
                if over > 0.0 {
                    h.harm_by((over * CAVE_IN_HURTS).min(CAVE_IN_WORST), crate::creatures::nature::Harm::Blunt, || crate::death::Cause::new("A cave-in", "buried"));
                }
            }
            sounds.write(PlaySound::at("break", cave.at).pitch(0.5).volume(0.9));
            if let Ok(k) = player.single()
                && k.body.pos.distance(cave.at) < 200.0
            {
                trauma.0 = (trauma.0 + 0.3).min(1.0);
            }
        }
        let batch = cave.cells.len().div_ceil(CAVE_IN_FALLING);
        let end = (cave.done + batch).min(cave.cells.len());
        for &p in &cave.cells[cave.done..end] {
            let Some(cell) = sim.world.get(p) else { continue };
            if loose.contains(&cell.material) {
                let mut rubble = mats.spawn(mats.phys(cell.material).crumbles_into, rng);
                rubble.flags |= flags::LOOSE;
                sim.world.set(p, rubble);
            } else if nuggets.contains(&cell.material) {
                sim.world.set(p, Cell::AIR);
                let mut nugget = cell;
                nugget.flags |= flags::LOOSE;
                sim.world.emit(Particle::new([p.x as f32 + 0.5, p.y as f32 + 0.5], [(unit(rng) - 0.5) * 0.3, -0.1], nugget, 180, Landing::Settle));
            }
        }
        cave.done = end;
    }
    let finished: Vec<CaveIn> = roofs.under_way.extract_if(.., |c| c.done >= c.cells.len()).collect();
    for cave in finished {
        for p in cave.cells {
            roofs.claimed.remove(&p);
        }
    }
}

/// One wall-aware reading drives the lamp, open flames and positional hiss.
#[derive(Resource, Default)]
pub struct Methane {
    pub near: f32,
    pub at: Vec2,
}

const FLAME_REACH: i32 = 5;
// About three quarters of a second at a run, well before the wick can touch.
const SNIFF_REACH: i32 = 132;
const SNIFF_STEP: i32 = 4;
const SNIFF_EVERY: u64 = 4;

fn gas_in_reach(sim: &SimWorld, flame: Vec2, p: CellPos) -> bool {
    let gas = Vec2::new(p.x as f32 + 0.5, p.y as f32 + 0.5);
    flame.distance(gas) <= FLAME_REACH as f32 && crate::creatures::moves::unwalled(sim, flame, gas)
}

/// Ignite either gas on contact, but only sound the alarm for methane.
fn firedamp(
    mut sim: ResMut<SimWorld>,
    mut damp: ResMut<Methane>,
    (toggles, switched): (Res<crate::light::LightToggles>, Res<crate::light::switch::Switch>),
    player: Query<&Kinematics, With<LocalPlayer>>,
    flames: Query<(&GlobalTransform, &crate::light::LightSource, Has<crate::light::torch::HeldFlame>, Option<&crate::combat::AuraGlow>, Option<&crate::light::torch::Flame>), Without<crate::creatures::body::signs::HurtGlow>>,
) {
    let Some(gas) = sim.materials().id("firedamp") else { return };
    let methane = sim.materials().id("methane");
    let tick = sim.world.tick();
    let is_gas = |sim: &SimWorld, p: CellPos| sim.world.get(p).is_some_and(|c| c.material == gas || methane == Some(c.material));
    // (A light that flickers is a flame; the one in hand is one unless it's
    // a safety lamp's, or a flashlight's; a held focus's glow only if it's a
    // fire one's; what's hurting a creature glowing on it never is, dark or
    // lit: `HurtGlow`. Searing heat lights nothing: a creature on fire does,
    // by its own flame.)
    let mut lit = Vec::new();
    for (tf, light, held, aura, flame) in &flames {
        if aura.is_some_and(|a| !a.flame) {
            continue;
        }
        // (Switched off, L: out, and an out flame lights nothing.)
        let naked = if held { matches!(toggles.carry, crate::light::Carry::Torch | crate::light::Carry::Lantern) && switched.hand_level(toggles.carry) > 0.05 } else { light.flicker > 0.05 };
        if !naked {
            continue;
        }
        let at = tf.translation().truncate() + flame.map_or(Vec2::ZERO, |f| f.at);
        // A held flame can clip inside a wall when the player faces it.
        if held && player.single().is_ok_and(|k| !crate::creatures::moves::unwalled(&sim, k.body.pos, at)) {
            continue;
        }
        let c = CellPos::from_world(at.x, at.y);
        if sim.world.is_solid(c) {
            continue;
        }
        if let Some(p) = (-FLAME_REACH..=FLAME_REACH)
            .flat_map(|dy| (-FLAME_REACH..=FLAME_REACH).map(move |dx| c.offset(dx, dy)))
            .find(|&p| is_gas(&sim, p) && gas_in_reach(&sim, at, p))
        {
            lit.push(p);
        }
    }
    for p in lit {
        sim.world.ignite_gas(p);
    }

    if !tick.is_multiple_of(SNIFF_EVERY) {
        return;
    }
    let Ok(k) = player.single() else { return };
    let c = CellPos::from_world(k.body.pos.x, k.body.pos.y);
    // Use the nearest exposed edge. A huge distant pocket shouldn't peg
    // the gauge, and a seam behind the player shouldn't mask a closer one.
    let mut best = SNIFF_REACH * SNIFF_REACH;
    for dy in (-SNIFF_REACH..=SNIFF_REACH).step_by(SNIFF_STEP as usize) {
        for dx in (-SNIFF_REACH..=SNIFF_REACH).step_by(SNIFF_STEP as usize) {
            let d2 = dx * dx + dy * dy;
            if d2 >= best {
                continue;
            }
            let p = c.offset(dx, dy);
            if sim.world.get(p).is_some_and(|cell| Some(cell.material) == methane) {
                let at = Vec2::new(p.x as f32 + 0.5, p.y as f32 + 0.5);
                if crate::creatures::moves::unwalled(&sim, k.body.pos, at) {
                    best = d2;
                    damp.at = at;
                }
            }
        }
    }
    let now = (1.0 - (best as f32).sqrt() / SNIFF_REACH as f32).sqrt();
    damp.near += (now - damp.near) * if now > damp.near { 0.85 } else { 0.45 };
}

/// A whoomph: gas flashing, gathered in `BIN`-cell squares, one fireball
/// while it goes on (flashes within `JOINS` bins of it join it), over when
/// none has for `OVER` ticks.
const BIN: i32 = 4;
const JOINS: i32 = 1;
const OVER: u64 = 30;
/// What it does at the fireball's edge: this much harm and more the more
/// gas went (by the square root of the cells: about its breadth), this much
/// at most; felt this far out past it, and further the more; how hard it
/// throws (per harm); in it or this near it, you catch fire.
const WHOOMPH_MIN: u32 = 24;
const WHOOMPH_HARM: (f32, f32) = (2.0, 0.6);
const WHOOMPH_WORST: f32 = 60.0;
const WHOOMPH_REACH: (f32, f32) = (6.0, 0.35);
const WHOOMPH_THROW: f32 = 7.0;
const WHOOMPH_SCORCH: f32 = 3.0;

#[derive(Default)]
struct Fireball {
    bins: HashMap<(i32, i32), Vec2>,
    cells: u32,
    sum: Vec2,
    last: u64,
    /// What each body's been dealt by it so far (it's owed what the whole
    /// of it does, not each tick's again).
    dealt: HashMap<Entity, f32>,
    boomed: bool,
    hissed: bool,
}

/// Gas flashing: each fireball felt by what's near it, as big as it's got.
#[allow(clippy::type_complexity)]
fn whoomph(
    mut commands: Commands,
    sim: Res<SimWorld>,
    metrics: Res<crate::world::SimMetrics>,
    mut trauma: ResMut<crate::fx::Trauma>,
    mut fireballs: Local<Vec<Fireball>>,
    mut last_wisp: Local<Option<u64>>,
    mut bodies: Query<(Entity, &mut Kinematics, &mut crate::creatures::Health, Has<LocalPlayer>, Option<&crate::combat::Sturdy>, Has<crate::creatures::body::elements::Burning>, Option<&mut crate::creatures::custom::explosive::Explosive>), Without<crate::creatures::Dormant>>,
    mut sparks: ResMut<crate::vfx::Sparks>,
    mut flares: MessageWriter<crate::fx::Flare>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let tick = sim.world.tick();
    fireballs.retain(|f| tick < f.last + OVER);
    if metrics.last.flashed.is_empty() {
        return;
    }
    let firedamp = sim.materials().id("firedamp");
    let flashes = &metrics.last.flashed;
    // The blue wave lights itself in the sim. One rushing sound per wave,
    // even when thousands of cells ignite in successive ticks.
    if let Some(&(p, _)) = flashes.iter().find(|(_, m)| Some(*m) == firedamp) {
        if last_wisp.is_none_or(|last| tick.saturating_sub(last) > 12) {
            sounds.write(PlaySound::at("wisp_fire", Vec2::new(p.x as f32, p.y as f32)));
        }
        *last_wisp = Some(tick);
    }
    let hot = flashes.iter().filter_map(|&(p, m)| (Some(m) != firedamp).then_some(p));
    let Some(first) = hot.clone().next() else { return };
    let hot_flash = crate::magic::runes::Emitter {
        count: 2.0,
        life: (0.08, 0.22),
        colors: vec![(255, 192, 85), (253, 117, 42), (255, 242, 199)],
        speed: 48.0,
        spread: std::f32::consts::PI,
        gravity: -20.0,
        drag: 4.0,
        size: 1.8,
        jitter: 4.0,
        glow: true,
    };
    for p in hot.clone().step_by(3).take(12) {
        let wp = Vec2::new(p.x as f32 + 0.5, p.y as f32 + 0.5);
        sparks.emit(&hot_flash, 2, wp, Vec2::Y, Vec2::ZERO);
    }
    flares.write(crate::fx::Flare {
        at: Vec2::new(first.x as f32 + 0.5, first.y as f32 + 0.5),
        color: [1.65, 0.72, 0.21],
        life: 0.12,
    });
    // Each flash to the fireball it's by (or a new one).
    let mut grown = HashSet::new();
    for p in hot {
        let bin = (p.x.div_euclid(BIN), p.y.div_euclid(BIN));
        let near = |f: &Fireball| (-JOINS..=JOINS).any(|dy| (-JOINS..=JOINS).any(|dx| f.bins.contains_key(&(bin.0 + dx, bin.1 + dy))));
        let i = match fireballs.iter().position(near) {
            Some(i) => i,
            None => {
                fireballs.push(Fireball::default());
                fireballs.len() - 1
            }
        };
        let f = &mut fireballs[i];
        f.bins.insert(bin, Vec2::new(p.x as f32 + 0.5, p.y as f32 + 0.5));
        f.cells += 1;
        f.sum += Vec2::new(p.x as f32 + 0.5, p.y as f32 + 0.5);
        f.last = tick;
        grown.insert(i);
    }
    for i in grown {
        let f = &mut fireballs[i];
        let size = (f.cells as f32).sqrt();
        let harm = (WHOOMPH_HARM.0 + WHOOMPH_HARM.1 * size).min(WHOOMPH_WORST);
        let reach = WHOOMPH_REACH.0 + WHOOMPH_REACH.1 * size;
        let middle = f.sum / f.cells as f32;
        if f.cells < WHOOMPH_MIN {
            if !f.hissed {
                sounds.write(PlaySound::at("sizzle", middle).pitch(1.25).volume(0.6));
                f.hissed = true;
            }
            continue;
        }
        if !f.boomed {
            f.boomed = true;
            sounds.write(PlaySound::at("boom", middle).pitch(0.55).volume(0.7));
        }
        for (e, mut k, mut health, is_player, sturdy, burning, explosive) in &mut bodies {
            // Use a real flash in each occupied square. A different fireball
            // on this side of the wall must not let a blocked one hit us.
            let at = k.body.pos;
            let mut near = reach;
            for &source in f.bins.values() {
                let gap = ((at - source).abs() - k.body.half).max(Vec2::ZERO).length();
                if gap < near && crate::creatures::moves::unwalled(&sim, source, at) {
                    near = gap;
                    if near == 0.0 {
                        break;
                    }
                }
            }
            if near >= reach {
                continue;
            }
            let owed = harm * (1.0 - near / reach);
            if let Some(mut x) = explosive {
                if owed >= 14.0 {
                    x.light();
                }
                continue;
            }
            let was = f.dealt.get(&e).copied().unwrap_or(0.0);
            if owed <= was {
                continue;
            }
            f.dealt.insert(e, owed);
            let dealt = health.harm_by(owed - was, crate::creatures::nature::Harm::Fire, || crate::death::Cause::new("A gas explosion", "caught in the blast"));
            if is_player && dealt <= 0.0 {
                continue;
            }
            let dir = ((at - middle).normalize_or(Vec2::Y) + Vec2::new(0.0, 0.5)).normalize();
            let knock = dir * (owed - was) * WHOOMPH_THROW;
            let knock = if is_player { knock.clamp_length_max(240.0) } else { (knock * crate::combat::KNOCK_TAKEN / sturdy.map_or(1.0, |s| s.heft).max(1.0)).clamp_length_max(crate::combat::KNOCK_MOST * 1.5) };
            let k = &mut *k;
            k.loco.knock(&mut k.body, knock, 0.35);
            if near < WHOOMPH_SCORCH && !burning {
                commands.entity(e).insert(crate::creatures::body::elements::Burning::new(0.35));
            }
            if is_player {
                trauma.0 = (trauma.0 + 0.1 + owed / 80.0).min(1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::light::{Carry, LightSource, LightToggles, switch::Switch};
    use platypus_sim::{Chunk, ChunkPos, MaterialTable, World};
    use std::sync::Arc;

    #[test]
    fn an_open_flame_cannot_reach_methane_through_a_single_cell_wall() {
        let mats = Arc::new(MaterialTable::from_ron(include_str!("../../../assets/data/materials.ron")).unwrap());
        let stone = mats.expect_id("stone");
        let mut world = World::new(1, mats.clone());
        world.insert_chunk(Chunk::filled(ChunkPos::new(0, 0), Cell::AIR));
        let generator = Arc::new(platypus_worldgen::FlatGen { width_chunks: 1, height_chunks: 1, floor: 1, stone });
        let wall = CellPos::new(12, 10);
        let gas = CellPos::new(14, 10);
        world.set(wall, Cell::new(stone, 0));
        world.set(gas, Cell::new(mats.expect_id("methane"), 0));
        let mut app = App::new();
        app.insert_resource(SimWorld { world, generator, store: Default::default() })
            .insert_resource(LightToggles { enabled: true, carry: Carry::Torch, headlamp: false, dive_lamp: false })
            .init_resource::<Switch>()
            .init_resource::<Methane>()
            .add_systems(Update, firedamp);
        let at = Vec2::new(10.5, 10.5);
        let body = platypus_physics::Body::new(at, Vec2::ONE);
        app.world_mut().spawn((LocalPlayer { standing_half: 1.0 }, Kinematics { body, loco: Default::default(), prev_pos: at }));
        // The safety warning shares the wick's wall check, but ignores
        // exposed firedamp. Hold tick zero while testing the sensor alone.
        app.update();
        assert_eq!(app.world().resource::<Methane>().near, 0.0);
        for (name, warns) in [("firedamp", false), ("methane", true)] {
            {
                let mut sim = app.world_mut().resource_mut::<SimWorld>();
                sim.world.set(wall, Cell::AIR);
                sim.world.set(gas, Cell::new(mats.expect_id(name), 0));
            }
            app.update();
            assert_eq!(app.world().resource::<Methane>().near > 0.5, warns);
        }
        app.world_mut().resource_mut::<SimWorld>().world.set(wall, Cell::new(stone, 0));
        app.world_mut().spawn((LightSource { color: [1.0; 3], flicker: 1.0 }, GlobalTransform::from_xyz(10.5, 10.5, 0.0)));
        for closed in [true, false] {
            app.update();
            let mut sim = app.world_mut().resource_mut::<SimWorld>();
            assert_eq!(sim.world.step().flashed.iter().any(|&(p, _)| p == gas), !closed);
            sim.world.set(wall, Cell::AIR);
            sim.world.set(gas, Cell::new(mats.expect_id("methane"), 0));
        }
    }
}
