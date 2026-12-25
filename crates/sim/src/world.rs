use std::collections::BTreeMap;
use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::bodies::{BODY_MIN_CELLS, Body, Crack, OBJECT_MAX, OBJECT_MIN_CELLS, Surface};
use crate::cell::{Cell, flags};
use crate::chunk::Chunk;
use crate::climate::Climate;
use crate::coords::{CHUNK, CellPos, ChunkPos, Rect};
use crate::edit::{BLOCK, EditReport, WorldEdit, block_cells, disc};
use crate::material::{ExplosionDef, Kind, Loot, MatPhys, MaterialId, MaterialTable};
use crate::particles::{self, Landing, Particle, ParticleWorld};
use crate::rng::{Rng, hash};
use crate::step::{StepStats, Strike, Zap, step_chunks};
use crate::store;
use crate::weather::{self, Weather};

/// A connected solid piece bigger than this counts as ground (anchored). Smaller
/// pieces that touch neither bedrock nor unloaded world are floating and fall.
/// Fastest a kick sends a body, as a share of the kick's `dir` (cells a
/// tick: the speed is in `dir`, which the specks and particles take as
/// it is; at the player's, ~190 cells a second before its lift).
/// Fracture (brittle bodies): not in its first ticks (just broken off), not
/// when smaller than this (cells: it's rubble's size), and each part flies
/// off its fellow this fast (cells a tick).
const FRACTURE_AFTER: u32 = 6;
const FRACTURE_MIN: f32 = 27.0;
const FRACTURE_PART: f32 = 0.52;
const KICK_SPEED: f32 = 1.3;
const ANCHOR_BUDGET: usize = 6_750;
/// A piece of plain solid (not an object's material) at least this big
/// that comes loose falls whole, as a body; smaller, it's rubble.
const CHUNK_MIN_CELLS: usize = 20;
/// Bodies in flight past which what comes loose is rubble (a blast
/// through a wall asks for hundreds).
const MAX_CHUNK_BODIES: usize = 40;
/// What a section of wood one cell wide bears before it snaps (mass ×
/// cells/tick × cells of lever; it bears as the cube of its width:
/// `Body::snap`).
const SNAP_STRENGTH: f32 = 1_500.0;
/// A body just broken off doesn't snap for this long (ticks).
const SNAP_AFTER: u32 = 6;
/// With this many bodies made in a tick already, what snaps off is crumbs.
const MAX_SNAPPED: usize = 60;
/// A thing afloat is looked at again this often (ticks), at most this many
/// at once.
const AFLOAT_EVERY: u64 = 30;
const MAX_AFLOAT: usize = 256;
/// The same for the background, where a whole tree with its crown must fit
/// (a giant is ~45k cells): anything bigger isn't a tree and counts as held.
const ANCHOR_BUDGET_BG: usize = 90_000;
/// A tree's wood runs on behind another's (a limb behind a neighbour's
/// trunk) at most this far (cells, either way) from where it went in.
const THROUGH: i32 = 40;
/// Fragment checks run per tick for cells the simulation destroyed (a forest
/// fire can break thousands); the rest wait for the next tick.
const MAX_FRAGMENT_CHECKS_PER_TICK: usize = 24;
/// A pickaxe's area bite (`MineReach`) loses this share of its power at its
/// rim (the dev tool's disc, 0.6): nearly as strong there as at its centre,
/// so dug straight down the whole width goes together and you drop into it.
const REACH_RIM: f32 = 0.3;
const MAX_BG_CHECKS_PER_TICK: usize = 8;
/// A tile where background burnt is looked over again this many ticks
/// after its last loss, this many tiles at a time (every fourth tick).
const SCORCHED_WAIT: u64 = 150;
const MAX_SCORCHED_CHECKS: usize = 3;
/// Leaves hidden behind a burnt tree show this long after the last of it
/// burnt in their tile, if nothing burns there or this near it then; so
/// many tiles looked at a time; given up after so many looks that joined
/// them on to nothing.
const HIDDEN_WAIT: u64 = 150;
const HIDDEN_CLEAR: i32 = 8;
const MAX_HIDDEN_CHECKS: usize = 16;
const HIDDEN_TRIES: u8 = 8;
/// A late look floods a piece no further than this many cells.
const LATE_BUDGET: usize = 2_500;
/// A limb set down at an angle to its stem has its neck filled in this far
/// round (cells): the two join.
const NECK_WELD: i32 = 2;
/// A body come to rest in the playfield is looked at again after these
/// many ticks, each from the look before.
const RELOOK: [u64; 4] = [150, 600, 1_800, 3_600];
/// A heap of rubble under a fallen piece is followed down this far to
/// what it lies on.
const RUBBLE_DEEP: i32 = 48;
/// Solid playfield in front of a growth holds it up if it's joined to
/// this many cells of solid (or to bedrock, or the unloaded world): more
/// than a fallen trunk with what's piled on it.
const FRONT_HELD: usize = 4_000;
/// What a falling piece of a growth leaves is looked at again this many
/// times over (what it alone held, by a corner).
const AGAIN: usize = 3;
/// Destroyed cells are grouped into tiles of this size, one check per tile.
const FRAGMENT_TILE_BITS: i32 = 4;
/// Most explosions applied per tick; nearby requests merge into one.
const MAX_EXPLOSIONS_PER_TICK: usize = 6;
/// Heat (°C) a blast leaves in the rock at its centre, fading to its rim.
const BLAST_HEAT: f32 = 700.0;

/// What the trees behind have where a tree left the background: asked with
/// the cells it left and whose have left them (a bit for each `marks::tree`),
/// answers with what the other trees there would have in them (each cell
/// marked as its tree's).
/// The world has one background layer, so a tree in front of another is all
/// that's stored where they cross; whoever made the world knows the rest.
pub type Behind = Arc<dyn Fn(&[(CellPos, u16)]) -> Vec<(CellPos, Cell)> + Send + Sync>;

/// The loaded part of the cell world. Unloaded chunks behave as solid walls.
pub struct World {
    chunks: FxHashMap<ChunkPos, Box<Chunk>>,
    materials: Arc<MaterialTable>,
    seed: u64,
    tick: u64,
    edits: Vec<WorldEdit>,
    climate: Climate,
    /// Explosions requested by burning explosives, applied next tick.
    pending_explosions: Vec<(CellPos, ExplosionDef)>,
    /// Every explosion applied since the last step, whatever set it off
    /// (bombs, edits, chains, lightning): reported in `StepStats::detonated`.
    blasts: Vec<(CellPos, i32, u8)>,
    /// Gas set alight by edits since the last tick (`StepStats::flashed`).
    flashes: Vec<(CellPos, MaterialId)>,
    /// Wand lightning since the last step: `StepStats::zaps`.
    zaps: Vec<Zap>,
    /// Tiles where the simulation destroyed solids, awaiting a fragment check.
    pending_fragment_tiles: Vec<CellPos>,
    /// Things left floating on a liquid (a log on water), looked at again
    /// now and then (tick due, a cell of it): if the liquid drains from under
    /// one, it falls.
    afloat: Vec<(u64, CellPos)>,
    /// Where `sweep_specks` is in its round.
    speck_sweep: u64,
    /// Same, for the background layer.
    pending_bg_tiles: Vec<CellPos>,
    /// Tiles where background burnt, and the tick each is looked over
    /// again (`SCORCHED_WAIT` after its last loss): leaves burning away
    /// ask for no check, and what a fire's last flames leave (a tuft
    /// that didn't catch, its twig gone) hung there.
    scorched: FxHashMap<CellPos, u64>,
    /// Which playfield solids are on the ground (`loosen_pass`,
    /// `front_held`), kept through one tick's background checks (the
    /// playfield doesn't change under them): a burning wood asks about
    /// the same ground many times over.
    fronts: FxHashMap<CellPos, bool>,
    fronts_kept: bool,
    /// A late look (`check_scorched`): after what a fire left, not whole
    /// trees (theirs is the look when they lose something): a piece past
    /// `LATE_BUDGET` cells counts as held, unflooded.
    late_look: bool,
    /// Bodies come to rest in the playfield, looked at again (when, a cell
    /// of it, which look this is: `RELOOK`): what one lay on may go with
    /// no word of it (snow melting under a log, a heap of ash sliding
    /// away, rubble burning out), and it hung where it was.
    relook: Vec<(u64, CellPos, u8)>,
    particles: Vec<Particle>,
    /// Pieces that broke off whole and fly as rigid bodies.
    bodies: Vec<Body>,
    next_body: u32,
    /// Logs come to rest since the game last took them (`take_logged`).
    logged: Vec<Logged>,
    /// An edit is cutting into the world (mining, digging, a blast): what
    /// it frees, weightless, drifts off (`SPACE_CHUNK_MAX`); not what
    /// freezing or melting leaves.
    cutting: bool,
    /// While an axe's cut is checked: the cut tree's share of the wood (x
    /// from..to, halfway to the trunks either side), so a tree whose
    /// branches touch its neighbours' still falls, and, cut through as far
    /// as an axe reaches, the height it snaps at (`tree_share`, `severed`).
    felling: Option<(i32, i32, Option<i32>)>,
    /// Limbs snapped off falling bodies so far (`Body::snap`).
    pub snapped: u64,
    /// What stands behind a tree that comes away (`Behind`, `fill_behind`);
    /// none: nothing's known to (tests, the sandboxes).
    behind: Option<Behind>,
    /// Where trees cross, whose cells have left (a bit for each
    /// `marks::tree`): a tree burning in front of one that burns isn't
    /// filled in behind it in turn. Until it grows back there (`set_bg`).
    left: FxHashMap<CellPos, u16>,
    /// Leaves the trees behind have where one burnt away, by tile: when
    /// to look whether the fire's out there, how often they've joined on
    /// to nothing, the cells (`show_hidden`).
    hidden: FxHashMap<CellPos, (u64, u8, Vec<(CellPos, Cell)>)>,
    /// Where those are: leaves beside them are held meanwhile (their tree's
    /// crown is whole, only not all shown yet).
    hidden_at: FxHashSet<CellPos>,
    /// Background cells filled in behind what came away, this pass
    /// (`fill_behind`; `loosen_pass` looks at them afresh).
    filled: Vec<CellPos>,
    /// Clouds, rain and snow (SPEC §3.13); `None` in tests and sandboxes.
    weather: Option<Weather>,
    /// Lightning since the last step reported it.
    strikes: Vec<Strike>,
    /// Ground height under each weather column and the tick it was found:
    /// rain or snow is decided by it, and the ground rarely moves.
    grounds: FxHashMap<i32, (i32, u64)>,
    /// The world's width if it wraps (cells; `set_wrap`): x and x + width
    /// are the same column, the chunks stored once, at x in 0 … width.
    wrap: Option<i32>,
    /// The x the players are about (`set_focus`): what the world reports
    /// (particles, bodies, blasts, rain), it reports as the copy of it
    /// nearest there.
    focus: i32,
    /// Pieces cut loose that hold themselves up (with aerolite in them,
    /// `MatPhys::lifts`): floating free, for the game to take over
    /// (`take_freed`).
    freed: Vec<Vec<CellPos>>,
    /// The top and bottom of what the players see (`set_view`): rain and
    /// snow come in just over it, and go once they've fallen out under it.
    view: Option<(i32, i32)>,
    /// Sorted by chunk x then y, so a rain query skips miles of empty sky.
    /// Loaded chunks are read live (zero here). For unloaded roofs one bit
    /// per local x remembers which columns are covered.
    roofs: BTreeMap<ChunkPos, u64>,
}

/// A chunk as stored in a world wrapping at `wrap` cells (if it does).
pub(crate) fn wrap_key(pos: ChunkPos, wrap: Option<i32>) -> ChunkPos {
    match wrap {
        Some(w) => ChunkPos::new(pos.x.rem_euclid(w / CHUNK), pos.y),
        None => pos,
    }
}

/// Which grid a ground check looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layer {
    Front,
    Back,
}

/// What one ground-check flood passes through. In the background only wood
/// (anything not a plant) carries weight: leaves hang on whatever wood they
/// touch, so a felled tree isn't held up by its neighbour's crown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Front,
    Wood,
    Leaves,
}

/// Leaves are held by wood at most this far away (cells, through leaves).
/// Worldgen stays inside it (`generated_leaves_are_near_wood`).
pub const LEAF_REACH: u32 = 108;

/// A canopy this opaque shades what's under it from the sun (the deep
/// forest's dark leaves are 140; the forest's 70).
pub const SHADE: u8 = 120;

impl World {
    pub fn new(seed: u64, materials: Arc<MaterialTable>) -> Self {
        World {
            chunks: FxHashMap::default(),
            materials,
            seed,
            tick: 0,
            edits: Vec::new(),
            climate: Climate::default(),
            pending_explosions: Vec::new(),
            blasts: Vec::new(),
            flashes: Vec::new(),
            zaps: Vec::new(),
            pending_fragment_tiles: Vec::new(),
            afloat: Vec::new(),
            speck_sweep: 0,
            pending_bg_tiles: Vec::new(),
            scorched: FxHashMap::default(),
            fronts: FxHashMap::default(),
            fronts_kept: false,
            late_look: false,
            relook: Vec::new(),
            particles: Vec::new(),
            bodies: Vec::new(),
            next_body: 0,
            logged: Vec::new(),
            cutting: false,
            felling: None,
            snapped: 0,
            behind: None,
            left: FxHashMap::default(),
            hidden: FxHashMap::default(),
            hidden_at: FxHashSet::default(),
            filled: Vec::new(),
            weather: None,
            strikes: Vec::new(),
            grounds: FxHashMap::default(),
            wrap: None,
            focus: 0,
            view: None,
            freed: Vec::new(),
            roofs: BTreeMap::new(),
        }
    }

    pub fn climate(&self) -> Climate {
        self.climate
    }

    /// How much gravity there is at a height (1: the ground's … 0: the
    /// void's none).
    pub fn gravity(&self, y: f32) -> f32 {
        self.climate.gravity_f(y)
    }

    pub fn set_climate(&mut self, climate: Climate) {
        self.climate = climate;
    }

    /// Everything in flight.
    pub fn particles(&self) -> &[Particle] {
        &self.particles
    }

    /// Particles in flight, to push around (a force spell).
    pub fn particles_mut(&mut self) -> &mut [Particle] {
        &mut self.particles
    }

    /// Take up to `most` particles in flight within `radius` of `center`
    /// out of the world (a spell catching them).
    pub fn take_particles(&mut self, center: [f32; 2], radius: f32, most: usize) -> Vec<Particle> {
        let mut out = Vec::new();
        let r2 = radius * radius;
        self.particles.retain(|p| {
            let (dx, dy) = (p.pos[0] - center[0], p.pos[1] - center[1]);
            if out.len() < most && dx * dx + dy * dy < r2 {
                out.push(*p);
                false
            } else {
                true
            }
        });
        out
    }

    /// Everything flying as a rigid body.
    pub fn bodies(&self) -> &[Body] {
        &self.bodies
    }

    pub fn set_weather(&mut self, weather: Weather) {
        self.weather = Some(weather);
    }

    pub fn weather(&self) -> Option<&Weather> {
        self.weather.as_ref()
    }

    pub fn weather_mut(&mut self) -> Option<&mut Weather> {
        self.weather.as_mut()
    }

    /// Prime shelter from the generator before distant roofs have streamed in.
    pub fn seed_roofs(&mut self, roofs: impl IntoIterator<Item = (ChunkPos, u64)>) {
        self.roofs.extend(roofs);
    }

    /// Remember foreground cover after unloading or reading a saved chunk.
    /// Replacing the whole mask also remembers holes mined through a roof.
    pub fn remember_roof(&mut self, chunk: &Chunk) {
        const _: () = assert!(CHUNK == 64);
        let pos = self.key(chunk.pos);
        let Some(w) = &self.weather else { return };
        let base = pos.origin();
        let height = (w.ceiling() - base.y).clamp(0, CHUNK);
        let mut mask = 0;
        for lx in 0..CHUNK as usize {
            if w.buried(base.x + lx as i32, base.y + CHUNK) {
                continue;
            }
            if (0..height as usize).rev().any(|ly| self.blocks_rain(chunk.get(lx, ly))) {
                mask |= 1u64 << lx;
            }
        }
        if mask != 0 {
            self.roofs.insert(pos, mask);
        } else {
            self.roofs.remove(&pos);
        }
    }

    fn blocks_rain(&self, c: Cell) -> bool {
        if c.is_air() {
            return false;
        }
        let m = self.materials.phys(c.material);
        matches!(m.kind, Kind::Static | Kind::Powder) || m.kind == Kind::Plant && m.opacity >= SHADE
    }

    /// Nothing solid (rock, earth, sand) in the `up` cells over `p`, nor a
    /// canopy thick enough to shade it (leaves as dark as the deep forest's,
    /// `SHADE` opacity): open to the sky there (light leaves and water
    /// don't count). What isn't loaded is open too, unless it's under the
    /// ground the world was made with (`Weather::buried`): deep down, the
    /// rock overhead is past what's loaded.
    pub fn under_sky(&self, p: CellPos, up: i32) -> bool {
        let mut y = p.y;
        let end = p.y + up;
        while y < end {
            let at = CellPos::new(p.x, y);
            let cp = at.chunk();
            let top = ((cp.y + 1) * CHUNK).min(end);
            if let Some(ch) = self.chunks.get(&self.key(cp)) {
                let (lx, _) = at.local();
                for yy in y..top {
                    let c = ch.get(lx, (yy - cp.y * CHUNK) as usize);
                    if self.blocks_rain(c) {
                        return false;
                    }
                }
            } else if self.weather.as_ref().is_some_and(|w| w.buried(p.x, top)) {
                // (Not loaded, and all of it under the ground: rock.)
                return false;
            }
            y = top;
        }
        true
    }

    /// Test to the precipitation ceiling even when the cloud band is
    /// below the player. Any missing chunk below ground still means rock.
    fn open_to_rain(&self, p: CellPos, w: &Weather) -> bool {
        let top = w.ceiling();
        if p.y >= top {
            return false;
        }
        let first = self.key(p.chunk());
        let last = ChunkPos::new(first.x, (top - 1).div_euclid(CHUNK));
        let lx = p.local().0;
        let mut next = first.y;
        let buried = |cy: i32| w.buried(p.x, ((cy + 1) * CHUNK).min(top));
        for (&pos, &mask) in self.roofs.range(first..=last) {
            if pos.y > next && buried(next) {
                return false;
            }
            if let Some(ch) = self.chunks.get(&pos) {
                let y = pos.origin().y;
                let lo = (p.y - y).max(0) as usize;
                let hi = (top - y).min(CHUNK) as usize;
                if (lo..hi).any(|ly| self.blocks_rain(ch.get(lx, ly))) {
                    return false;
                }
            } else if mask & (1u64 << lx) != 0 || buried(pos.y) {
                return false;
            }
            next = pos.y + 1;
        }
        next > last.y || !buried(next)
    }

    pub fn rained_on(&self, p: CellPos) -> bool {
        self.weather.as_ref().is_some_and(|w| w.rain_at(p.x) > 0.0 && self.open_to_rain(p, w))
    }

    pub fn emit(&mut self, p: Particle) {
        self.particles.push(p);
    }

    /// A puff of dust the colour of `cell` kicked up at `at` (a heavy foot
    /// coming down): it fades as it flies, nothing lands.
    pub fn puff(&mut self, at: [f32; 2], cell: Cell, count: usize, speed: f32) {
        let mut rng = self.rng_for(0xD057, CellPos::from_world(at[0], at[1]));
        let mut cell = cell;
        cell.flags = 0;
        for _ in 0..count {
            let a = rng.next_u32() as f32 / u32::MAX as f32 * std::f32::consts::PI;
            let s = speed * (0.3 + 0.7 * rng.next_u32() as f32 / u32::MAX as f32);
            let mut d = Particle::new(at, [a.cos() * s, a.sin() * s * 0.45], cell, 14 + rng.next_u8() as u16 / 12, Landing::Vanish);
            d.gravity = 0.15;
            self.particles.push(d);
        }
    }

    /// Burst of `material` flying out of `at` (blood from a wound, a splash).
    /// Lands as real cells.
    ///
    /// From inside a liquid (a bolt landing in a pool, a creature bleeding
    /// in one) it bursts from the surface above instead: cells landing where
    /// they start would all displace into one column.
    pub fn splash(&mut self, at: [f32; 2], material: MaterialId, count: usize, speed: f32) {
        let mut rng = self.rng_for(0x5B1A, CellPos::from_world(at[0], at[1]));
        let liquid = |c: Cell| self.materials.phys(c.material).kind == Kind::Liquid;
        let start = CellPos::from_world(at[0], at[1]);
        let at = match (0..SPLASH_SURFACE).map(|up| start.offset(0, up)).take_while(|&p| self.get(p).is_some()).find(|&p| !self.get(p).is_some_and(liquid)) {
            Some(p) if p != start => [at[0], p.y as f32 + 0.5],
            _ => at,
        };
        for _ in 0..count {
            let cell = self.materials.spawn(material, &mut rng);
            let a = rng.next_u32() as f32 / u32::MAX as f32 * std::f32::consts::TAU;
            let s = speed * (0.3 + 0.7 * rng.next_u32() as f32 / u32::MAX as f32);
            let vel = [a.cos() * s, a.sin().abs() * s * 0.8 + 0.6];
            self.particles.push(Particle::new(at, vel, cell, 180, Landing::Settle));
        }
    }

    /// A spray of `material` out of `at` along `dir` (blood off a blow, the
    /// way it went), in a cone `spread` radians either side; lands as cells.
    pub fn spray(&mut self, at: [f32; 2], dir: [f32; 2], material: MaterialId, count: usize, speed: f32, spread: f32) {
        let mut rng = self.rng_for(0x5BA1, CellPos::from_world(at[0], at[1]));
        let base = dir[1].atan2(dir[0]);
        for _ in 0..count {
            let cell = self.materials.spawn(material, &mut rng);
            let a = base + (rng.next_u32() as f32 / u32::MAX as f32 * 2.0 - 1.0) * spread;
            let s = speed * (0.4 + 0.6 * rng.next_u32() as f32 / u32::MAX as f32);
            self.particles.push(Particle::new(at, [a.cos() * s, a.sin() * s + 0.3], cell, 180, Landing::Settle));
        }
    }

    /// A blade through a plant at `at`: the stalk cut there, and all of it
    /// above (the same plant, up the column) flies off along `dir`
    /// (cells/tick) as clippings that flutter down and vanish. Plants no
    /// harder than `max_hardness`; how many cells were cut.
    pub fn cut_plant(&mut self, at: CellPos, dir: [f32; 2], max_hardness: u8) -> usize {
        let Some(first) = self.get(at) else { return 0 };
        let ph = *self.materials.phys(first.material);
        if ph.kind != Kind::Plant || ph.hardness > max_hardness {
            return 0;
        }
        let mut rng = self.rng_for(0xC17, at);
        let unit = |rng: &mut Rng| rng.next_u32() as f32 / u32::MAX as f32;
        let mut cut = 0;
        let mut p = at;
        while let Some(c) = self.get(p).filter(|c| c.material == first.material) {
            self.set(p, Cell::AIR);
            let mut leaf = c;
            leaf.flags = 0;
            let s = 0.4 + unit(&mut rng) * 0.9;
            let vel = [dir[0] * s + (unit(&mut rng) - 0.5) * 0.5, dir[1] * s * 0.5 + 0.2 + unit(&mut rng) * 0.5];
            let mut clip = Particle::new([p.x as f32 + 0.5, p.y as f32 + 0.5], vel, leaf, 40 + (unit(&mut rng) * 50.0) as u16, Landing::Vanish);
            clip.gravity = 0.18;
            self.particles.push(clip);
            cut += 1;
            // (A web's thread: cut there; its own pull does the rest.)
            if ph.strung {
                break;
            }
            p = p.offset(0, 1);
        }
        cut
    }

    /// A blow into a liquid by `at`: up to `most` of its cells, the surface's
    /// (the top three of each column within `SLOSH_REACH`, nearest first),
    /// thrown out along `dir` (± `spread` radians) at up to `speed`
    /// cells/tick, landing back as themselves. Nothing's made or lost; deep
    /// under the surface, nothing happens. How many flew.
    pub fn slosh(&mut self, at: [f32; 2], dir: [f32; 2], most: usize, speed: f32, spread: f32) -> usize {
        let center = CellPos::from_world(at[0], at[1]);
        let liquid = |w: &Self, p: CellPos| w.get(p).is_some_and(|c| w.materials.phys(c.material).kind == Kind::Liquid);
        let mut surface = Vec::new();
        for dx in -SLOSH_REACH..=SLOSH_REACH {
            // (The column's top: liquid with none above it, near the blow.)
            let top = (-SLOSH_REACH..=SLOSH_REACH).rev().map(|dy| center.offset(dx, dy)).find(|&p| liquid(self, p) && !liquid(self, p.offset(0, 1)));
            if let Some(top) = top {
                surface.extend((0..SLOSH_DEEP).map(|d| top.offset(0, -d)).filter(|&p| liquid(self, p)));
            }
        }
        surface.sort_by_key(|p| (p.x - center.x).abs() + (p.y - center.y).abs());
        let mut rng = self.rng_for(0x5105, center);
        let base = dir[1].atan2(dir[0]);
        let mut flew = 0;
        for p in surface.into_iter().take(most) {
            let Some(mut cell) = self.get(p) else { continue };
            self.set(p, Cell::AIR);
            // (Knocked off a slime, it's the slime's no more — seed its loose evaporation lifetime.)
            let was_held = cell.flags & flags::HELD != 0;
            cell.flags &= !flags::HELD;
            if was_held {
                let p = self.materials.phys(cell.material);
                if p.life_max > 0 {
                    let span = (p.life_max - p.life_min) as u32;
                    cell.life = p.life_min + if span > 0 { (rng.next_u32() % (span + 1)) as u8 } else { 0 };
                }
            }
            let a = base + (rng.next_u32() as f32 / u32::MAX as f32 * 2.0 - 1.0) * spread;
            let s = speed * (0.35 + 0.65 * rng.next_u32() as f32 / u32::MAX as f32);
            self.particles.push(Particle::new([p.x as f32 + 0.5, p.y as f32 + 0.5], [a.cos() * s, a.sin() * s], cell, 180, Landing::Settle));
            flew += 1;
        }
        flew
    }

    /// As `spray`, but harmless on the way (`Landing::Spill`): earth dug up.
    pub fn spill(&mut self, at: [f32; 2], dir: [f32; 2], material: MaterialId, count: usize, speed: f32, spread: f32) {
        self.spill_heated(at, dir, material, 0, count, speed, spread);
    }

    /// `spill`, each cell `heat` (°C) hotter or colder than it comes
    /// (snow painted out of a frost brush: deeply cold).
    #[allow(clippy::too_many_arguments)]
    pub fn spill_heated(&mut self, at: [f32; 2], dir: [f32; 2], material: MaterialId, heat: i16, count: usize, speed: f32, spread: f32) {
        let mut rng = self.rng_for(0x5B1A, CellPos::from_world(at[0], at[1]));
        let base = dir[1].atan2(dir[0]);
        for _ in 0..count {
            let mut cell = self.materials.spawn(material, &mut rng);
            cell.heat = cell.heat.saturating_add(heat);
            let a = base + (rng.next_u32() as f32 / u32::MAX as f32 * 2.0 - 1.0) * spread;
            let s = speed * (0.4 + 0.6 * rng.next_u32() as f32 / u32::MAX as f32);
            self.particles.push(Particle::new(at, [a.cos() * s, a.sin() * s + 0.3], cell, 180, Landing::Spill));
        }
    }

    /// Absolute temperature (°C) of a cell.
    pub fn temperature(&self, p: CellPos) -> Option<i32> {
        self.get(p).map(|c| self.climate.ambient(p.x, p.y) + c.heat as i32)
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Number of ticks stepped so far.
    /// Where a loaded save left off (its day, its weather's clock).
    pub fn set_tick(&mut self, tick: u64) {
        self.tick = tick;
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn materials(&self) -> &Arc<MaterialTable> {
        &self.materials
    }

    /// Swap in reloaded materials. Ids must be stable (`MaterialTable::reload_from_ron`).
    pub fn set_materials(&mut self, materials: Arc<MaterialTable>) {
        self.materials = materials;
        for c in self.chunks.values() {
            c.wake(Rect::FULL);
            c.render_dirty.store(true, std::sync::atomic::Ordering::Relaxed);
            c.bg_render_dirty.store(true, std::sync::atomic::Ordering::Relaxed);
            c.nav_dirty.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    // ---- the seam ---------------------------------------------------------

    /// Pieces cut loose since last asked that hold themselves up (aerolite
    /// in them): their cells.
    pub fn take_freed(&mut self) -> Vec<Vec<CellPos>> {
        std::mem::take(&mut self.freed)
    }

    /// Make the world wrap at `width` cells (a whole, even number of chunks,
    /// so the step's checkerboard passes hold across the seam), or not.
    pub fn set_wrap(&mut self, width: Option<i32>) {
        if let Some(w) = width {
            assert!(w > 0 && w % (2 * CHUNK) == 0, "a wrapping world is an even number of chunks wide, not {w} cells");
        }
        self.wrap = width;
    }

    /// The world's width, if it wraps.
    pub fn wraps(&self) -> Option<i32> {
        self.wrap
    }

    /// Where the players are about (x): the world reports what it makes
    /// (particles, bodies, blasts, rain) as the copy nearest there.
    pub fn set_focus(&mut self, x: i32) {
        self.focus = x;
    }

    /// The top and bottom of what the players see (cells): rain and snow
    /// come in just over it and go once they've fallen out under it (from
    /// the top of what's loaded, the drops spent their lives falling where
    /// nobody saw them, and the sky's worth came in waves).
    pub fn set_view(&mut self, top: i32, bottom: i32) {
        self.view = Some((top, bottom));
    }

    pub fn focus(&self) -> i32 {
        self.focus
    }

    /// The copy of column `x` nearest the focus (`x` itself if the world
    /// doesn't wrap).
    pub fn near(&self, x: i32) -> i32 {
        match self.wrap {
            Some(w) => x + w * (self.focus - x + w / 2).div_euclid(w),
            None => x,
        }
    }

    /// `near`, for a position in cells.
    pub fn near_f(&self, x: f32) -> f32 {
        match self.wrap {
            Some(w) => x + w as f32 * ((self.focus as f32 - x) / w as f32).round(),
            None => x,
        }
    }

    /// The copy of a chunk nearest the focus (where it's drawn).
    pub fn near_chunk(&self, pos: ChunkPos) -> ChunkPos {
        ChunkPos::new(self.near(pos.x * CHUNK + CHUNK / 2).div_euclid(CHUNK), pos.y)
    }

    /// A chunk as stored (`canon`).
    pub fn canon_chunk(&self, pos: ChunkPos) -> ChunkPos {
        self.key(pos)
    }

    /// Column `x` as stored: in 0 … width if the world wraps.
    pub fn canon(&self, x: i32) -> i32 {
        self.wrap.map_or(x, |w| x.rem_euclid(w))
    }

    /// `canon`, for a position in cells.
    pub fn canon_f(&self, x: f32) -> f32 {
        self.wrap.map_or(x, |w| x.rem_euclid(w as f32))
    }

    /// A chunk as stored (`canon`).
    fn key(&self, pos: ChunkPos) -> ChunkPos {
        wrap_key(pos, self.wrap)
    }

    /// Everything the world holds in its own hands (particles, bodies in
    /// flight) as the copy nearest the focus.
    fn gather(&mut self) {
        if self.wrap.is_none() {
            return;
        }
        for i in 0..self.particles.len() {
            self.particles[i].pos[0] = self.near_f(self.particles[i].pos[0]);
        }
        for i in 0..self.bodies.len() {
            self.bodies[i].pos[0] = self.near_f(self.bodies[i].pos[0]);
        }
    }

    // ---- chunks -----------------------------------------------------------

    pub fn insert_chunk(&mut self, mut chunk: Chunk) {
        let pos = self.key(chunk.pos);
        chunk.pos = pos;
        // Neighbours just lost a wall on that side; let their edge cells re-check.
        for dy in -1..=1 {
            for dx in -1..=1 {
                if let Some(n) = self.chunks.get(&self.key(pos.offset(dx, dy))) {
                    n.wake(edge_facing(-dx, -dy));
                }
            }
        }
        self.roofs.insert(pos, 0);
        self.chunks.insert(pos, Box::new(chunk));
    }

    pub fn remove_chunk(&mut self, pos: ChunkPos) -> Option<Box<Chunk>> {
        let pos = self.key(pos);
        let chunk = self.chunks.remove(&pos)?;
        self.roofs.remove(&pos);
        self.remember_roof(&chunk);
        Some(chunk)
    }

    /// Everything loose goes (particles, bodies in flight): a world reset.
    pub fn clear_loose(&mut self) {
        self.particles.clear();
        self.bodies.clear();
    }

    pub fn chunk(&self, pos: ChunkPos) -> Option<&Chunk> {
        self.chunks.get(&self.key(pos)).map(|b| &**b)
    }

    pub fn is_loaded(&self, pos: ChunkPos) -> bool {
        self.chunks.contains_key(&self.key(pos))
    }

    pub fn chunks(&self) -> impl Iterator<Item = &Chunk> {
        self.chunks.values().map(|b| &**b)
    }

    pub fn loaded_count(&self) -> usize {
        self.chunks.len()
    }

    pub fn checksum(&self, pos: ChunkPos) -> Option<u64> {
        self.chunk(pos).map(store::checksum)
    }

    // ---- cells ------------------------------------------------------------

    pub fn get(&self, p: CellPos) -> Option<Cell> {
        let (lx, ly) = p.local();
        self.chunks.get(&self.key(p.chunk())).map(|c| c.get(lx, ly))
    }

    /// Is the cell something a body collides with? Unloaded counts as solid.
    pub fn is_solid(&self, p: CellPos) -> bool {
        match self.get(p) {
            None => true,
            Some(c) => matches!(self.materials.phys(c.material).kind, Kind::Static | Kind::Powder),
        }
    }

    /// Write one cell, waking its neighbourhood across chunk borders.
    /// Returns false if the chunk is not loaded.
    pub fn set(&mut self, p: CellPos, cell: Cell) -> bool {
        let Some(chunk) = self.chunks.get_mut(&self.key(p.chunk())) else { return false };
        let (lx, ly) = p.local();
        chunk.set(lx, ly, cell);
        let (lx, ly) = (lx as i32, ly as i32);
        if lx == 0 || ly == 0 || lx == CHUNK - 1 || ly == CHUNK - 1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let q = p.offset(dx, dy);
                    if let Some(n) = self.chunks.get(&self.key(q.chunk())) {
                        let (qx, qy) = q.local();
                        n.wake(Rect { min_x: qx as i32, min_y: qy as i32, max_x: qx as i32, max_y: qy as i32 });
                    }
                }
            }
        }
        true
    }

    pub fn get_bg(&self, p: CellPos) -> Option<Cell> {
        let (lx, ly) = p.local();
        self.chunks.get(&self.key(p.chunk())).map(|c| c.get_bg(lx, ly))
    }

    /// Write one background cell, waking its neighbourhood across chunk borders.
    pub fn set_bg(&mut self, p: CellPos, cell: Cell) -> bool {
        let Some(chunk) = self.chunks.get_mut(&self.key(p.chunk())) else { return false };
        let (lx, ly) = p.local();
        chunk.set_bg(lx, ly, cell);
        // (A tree back where it had left: `left`.)
        let tag = crate::cell::marks::tree(cell);
        if tag != 0 && !self.left.is_empty() && let Some(m) = self.left.get_mut(&p) {
            *m &= !(1 << tag);
            if *m == 0 {
                self.left.remove(&p);
            }
        }
        let (lx, ly) = (lx as i32, ly as i32);
        if lx == 0 || ly == 0 || lx == CHUNK - 1 || ly == CHUNK - 1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let q = p.offset(dx, dy);
                    if let Some(n) = self.chunks.get(&self.key(q.chunk())) {
                        let (qx, qy) = q.local();
                        n.wake(Rect { min_x: qx as i32, min_y: qy as i32, max_x: qx as i32, max_y: qy as i32 });
                    }
                }
            }
        }
        true
    }

    /// Wind this tick: -1 (hard left) … 1 (hard right). Smooth, seeded,
    /// computed with plain arithmetic so every peer gets the same value.
    pub fn wind(&self) -> f32 {
        wind_at(self.seed, self.tick)
    }

    // ---- edits ------------------------------------------------------------

    /// Queue an edit for the start of the next tick.
    pub fn queue_edit(&mut self, edit: WorldEdit) {
        self.edits.push(edit);
    }

    /// Apply an edit now. Randomness (shade, life) is seeded by tick and position.
    pub fn apply_edit(&mut self, edit: &WorldEdit) -> EditReport {
        let mut report = EditReport::default();
        match *edit {
            WorldEdit::Paint { center, radius, material, overwrite } => self.paint(center, radius, material, overwrite, &mut report),
            WorldEdit::Scorch { center, radius } => self.ignite(center, radius, false, &mut report),
            WorldEdit::Displace { min, max, vel } => self.displace(min, max, vel),
            WorldEdit::Ignite { center, radius } => {
                self.ignite(center, radius, true, &mut report);
                if report.placed > 0 {
                    self.loosen_fragments(center, radius);
                }
            }
            WorldEdit::Heat { center, radius, amount } => self.heat(center, radius, amount),
            WorldEdit::Dig { center, radius, max_hardness } => {
                self.dig(center, radius, max_hardness, &mut report);
                self.loosen_if_removed(center, radius, &report);
            }
            WorldEdit::Mine { center, radius, power, max_hardness, back } => {
                self.mine(center, radius, power, max_hardness, back, &mut report);
                self.loosen_if_removed(center, radius, &report);
            }
            WorldEdit::MineReach { center, radius, from, bite, power, max_hardness } => {
                let cells = self.within_reach(center, radius, from, bite, max_hardness);
                self.mine_cells(center, radius, cells, (power, REACH_RIM), max_hardness, false, &mut report);
                self.loosen_if_removed(center, radius + 1, &report);
            }
            WorldEdit::MineBlock { block, power, max_hardness, back } => {
                self.mine_block(block, power, max_hardness, back, &mut report);
                let c = block_cells(block).next().expect("a block has cells");
                let centre = c.offset(BLOCK / 2, BLOCK / 2);
                // (An axe in a trunk: only this tree's wood holds it up.)
                self.felling = if back { self.tree_share(centre).map(|(lo, hi, trunk)| (lo, hi, self.severed(block, lo, hi, trunk))) } else { None };
                self.loosen_if_removed(centre, BLOCK, &report);
                self.felling = None;
            }
            WorldEdit::PlaceBlock { block, material, back, most } => self.place_block(block, material, back, most, &mut report),
            WorldEdit::ShapeBlock { block, back } => self.shape_block(block, back),
            WorldEdit::ToggleDoor { cell } => self.toggle_door(cell),
            WorldEdit::Stamp { corner, w, h, material } => {
                let mats = self.materials.clone();
                for dy in 0..h {
                    for dx in 0..w {
                        let p = corner.offset(dx, dy);
                        if self.get(p).is_some_and(|c| Self::room(&mats, c)) {
                            let mut c = Cell::new(material, mats.pattern_shade(material, dx, dy).unwrap_or(136));
                            c.heat = mats.phys(material).heat;
                            self.set(p, c);
                            report.placed += 1;
                        }
                    }
                }
            }
            WorldEdit::Remove { min, max, material } => {
                for y in min.y..=max.y {
                    for x in min.x..=max.x {
                        let p = CellPos::new(x, y);
                        if self.get(p).is_some_and(|c| c.material == material) {
                            self.set(p, Cell::AIR);
                            report.add_removed(material);
                        }
                    }
                }
            }
            WorldEdit::Level { min, max } => {
                for y in min.y..=max.y {
                    for x in min.x..=max.x {
                        let p = CellPos::new(x, y);
                        if let Some(c) = self.get(p).filter(|c| self.materials.soft(c.material)) {
                            self.set(p, Cell::AIR);
                            report.add_removed(c.material);
                        }
                    }
                }
            }
            WorldEdit::Lightning { x, from_y } => self.lightning(x, from_y),
            WorldEdit::Zap { from, to } => {
                self.zap(from, to);
            }
            WorldEdit::Weather { x, radius, storm } => {
                let tick = self.tick;
                if let Some(w) = &mut self.weather {
                    w.force(x, radius, storm, tick);
                }
            }
            WorldEdit::Shatter { center, from, radius, max_hardness } => {
                self.shatter(center, from, radius, max_hardness, &mut report);
                self.loosen_if_removed(center, radius, &report);
            }
            WorldEdit::Explode { center, radius, power } => {
                self.blasts.push((center, radius, power));
                self.explode(center, radius, power, &mut report);
                self.loosen_if_removed(center, radius + FLING_RIM, &report);
            }
        }
        report
    }

    fn rng_for(&self, salt: u64, center: CellPos) -> Rng {
        Rng::seeded(&[self.seed, self.tick, salt, center.x as u64, center.y as u64])
    }

    fn paint(&mut self, center: CellPos, radius: i32, material: MaterialId, overwrite: bool, report: &mut EditReport) {
        let mats = self.materials.clone();
        let mut rng = self.rng_for(0x9A17, center);
        for p in disc(center, radius) {
            let Some(old) = self.get(p) else { continue };
            if old.material == material || (!overwrite && !old.is_air()) {
                continue;
            }
            if !old.is_air() {
                report.add_removed(old.material);
            }
            let mut cell = mats.spawn(material, &mut rng);
            cell.shade = mats.natural_shade(material, p.x, p.y, cell.shade);
            self.set(p, cell);
            report.placed += 1;
        }
    }

    /// Removes the playfield cell, or where that is empty, the background.
    fn dig(&mut self, center: CellPos, radius: i32, max_hardness: u8, report: &mut EditReport) {
        let mats = self.materials.clone();
        for p in disc(center, radius) {
            let Some(old) = self.get(p) else { continue };
            if !old.is_air() {
                if mats.phys(old.material).hardness <= max_hardness {
                    report.add_removed(old.material);
                    self.set(p, Cell::AIR);
                }
            } else if let Some(b) = self.get_bg(p)
                && !b.is_air()
                && mats.phys(b.material).hardness <= max_hardness
            {
                report.add_removed(b.material);
                self.set_bg(p, Cell::AIR);
            }
        }
    }

    fn mine(&mut self, center: CellPos, radius: i32, power: u8, max_hardness: u8, back: bool, report: &mut EditReport) {
        self.mine_cells(center, radius, disc(center, radius).collect(), (power, 0.6), max_hardness, back, report);
    }

    /// The playfield cells of the disc (`center`, `radius`) a pickaxe swung
    /// from `from` gets at: those it can break (no harder than
    /// `max_hardness`), with no more than `bite` solid cells (rock or sand,
    /// whatever it is) on the line between `from` and them. A pick doesn't
    /// reach through rock: it bites into the face nearest it, not what's on
    /// the other side.
    pub fn within_reach(&self, center: CellPos, radius: i32, from: CellPos, bite: i32, max_hardness: u8) -> Vec<CellPos> {
        let mats = self.materials();
        let solid = |p: CellPos| self.get(p).is_some_and(|c| matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder));
        let minable = |p: CellPos| {
            self.get(p).is_some_and(|c| {
                let ph = mats.phys(c.material);
                !c.is_air() && matches!(ph.kind, Kind::Static | Kind::Powder | Kind::Plant) && ph.hardness <= max_hardness && ph.hardness < u8::MAX
            })
        };
        disc(center, radius)
            .filter(|&p| minable(p))
            .filter(|&p| {
                // (Along the line, half a cell at a time: each cell passed
                // through once, the target itself not counted.)
                let (dx, dy) = ((p.x - from.x) as f32, (p.y - from.y) as f32);
                let steps = ((dx.abs().max(dy.abs())) * 2.0).ceil() as i32;
                let mut last = from;
                let mut crossed = 0;
                for i in 1..steps {
                    let t = i as f32 / steps as f32;
                    let q = CellPos::new(from.x + (dx * t).round() as i32, from.y + (dy * t).round() as i32);
                    if q == last || q == p {
                        continue;
                    }
                    last = q;
                    if solid(q) {
                        crossed += 1;
                        if crossed > bite {
                            return false;
                        }
                    }
                }
                true
            })
            .collect()
    }

    /// Each of `cells` takes `power` damage (less towards the rim of the
    /// disc `center`, `radius`, by `rim` of it at the edge: holes come out
    /// round), breaking at its hardness.
    #[allow(clippy::too_many_arguments)]
    fn mine_cells(&mut self, center: CellPos, radius: i32, cells: Vec<CellPos>, (power, rim): (u8, f32), max_hardness: u8, back: bool, report: &mut EditReport) {
        let mats = self.materials.clone();
        let mut rng = self.rng_for(0x3113, center);
        for p in cells {
            let Some(front) = self.get(p) else { continue };
            // An axe reaches the background only where nothing stands in front.
            if back && !front.is_air() {
                continue;
            }
            let mut c = if back { self.get_bg(p).unwrap_or(Cell::AIR) } else { front };
            let ph = mats.phys(c.material);
            if c.is_air() || !matches!(ph.kind, Kind::Static | Kind::Powder | Kind::Plant) || ph.hardness > max_hardness || ph.hardness == u8::MAX {
                continue;
            }
            // Centre digs faster than the rim, so holes come out round.
            let d = distance(center, p) / (radius as f32 + 0.5);
            let dmg = stochastic_round(power as f32 * (1.0 - rim * d), &mut rng);
            let total = c.life as u32 + dmg;
            if total >= ph.hardness.max(1) as u32 {
                report.add_removed(c.material);
                if back {
                    self.set_bg(p, Cell::AIR);
                } else {
                    self.set(p, Cell::AIR);
                }
                if rng.chance(DUST_CHANCE) {
                    let mut dust = c;
                    dust.flags = 0;
                    let vel = outward(center, p, &mut rng, 0.9);
                    let mut d = Particle::new(center_of(p), vel, dust, 10 + rng.next_u8() as u16 / 16, Landing::Vanish);
                    d.gravity = 0.5;
                    self.particles.push(d);
                }
            } else if dmg > 0 {
                c.life = total as u8;
                if back {
                    self.set_bg(p, c);
                } else {
                    self.set(p, c);
                }
            }
        }
    }

    fn mine_block(&mut self, block: CellPos, power: u8, max_hardness: u8, back: bool, report: &mut EditReport) {
        let mats = self.materials.clone();
        // The block's minable cells (and whether each is the background's).
        // An axe takes wood wherever it is: a felled log, a plank wall in
        // front; and the background (a standing tree, a wall) where nothing
        // but tall grass stands in front.
        let cells: Vec<(CellPos, Cell, bool)> = block_cells(block)
            .filter_map(|p| {
                let front = self.get(p)?;
                let (c, behind) = if !back {
                    (front, false)
                } else if !front.is_air() && mats.def(front.material).loot == Loot::Wood && mats.phys(front.material).kind == Kind::Static {
                    (front, false)
                } else if front.is_air() || mats.phys(front.material).kind == Kind::Plant {
                    (self.get_bg(p)?, true)
                } else {
                    return None;
                };
                let ph = mats.phys(c.material);
                let minable = !c.is_air() && matches!(ph.kind, Kind::Static | Kind::Powder | Kind::Plant) && ph.hardness <= max_hardness && ph.hardness < u8::MAX;
                minable.then_some((p, c, behind))
            })
            .collect();
        if cells.is_empty() {
            return;
        }
        let hardest = cells.iter().map(|(_, c, _)| mats.phys(c.material).hardness.max(1) as u32).max().unwrap_or(1);
        // The hardest cell carries the block's damage so far (softer ones are
        // capped just below breaking, so the block goes all at once).
        let done = cells.iter().map(|(_, c, _)| c.life as u32).max().unwrap_or(0);
        let total = done + power as u32;
        let mut rng = self.rng_for(0xB10C, block);
        let centre = block_cells(block).next().expect("a block has cells").offset(BLOCK / 2, BLOCK / 2);
        for (p, mut c, behind) in cells {
            if total >= hardest {
                report.add_removed(c.material);
                if behind { self.set_bg(p, Cell::AIR) } else { self.set(p, Cell::AIR) };
                if rng.chance(DUST_CHANCE * 2) {
                    let mut dust = c;
                    dust.flags = 0;
                    let vel = outward(centre, p, &mut rng, 0.9);
                    let mut d = Particle::new(center_of(p), vel, dust, 10 + rng.next_u8() as u16 / 16, Landing::Vanish);
                    d.gravity = 0.5;
                    self.particles.push(d);
                }
            } else {
                c.life = total.min(mats.phys(c.material).hardness.max(1) as u32 - 1) as u8;
                if behind { self.set_bg(p, c) } else { self.set(p, c) };
            }
        }
        // Gone: what's round it redrawn (its neighbours' edges, corners).
        if total >= hardest {
            self.stamp_round(block, false);
            self.stamp_round(block, true);
        }
    }

    /// Room to build into: air, or what building just pushes aside (tall
    /// grass, smoke, flames).
    /// How far over a block placed in liquid its liquid looks for room
    /// (`place_block`).
    const DISPLACE_REACH: i32 = 3 * BLOCK;

    fn room(mats: &MaterialTable, c: Cell) -> bool {
        c.is_air() || matches!(mats.phys(c.material).kind, Kind::Plant | Kind::Gas | Kind::Fire)
    }

    fn place_block(&mut self, block: CellPos, material: MaterialId, back: bool, most: u32, report: &mut EditReport) {
        let mats = self.materials.clone();
        let mut rng = self.rng_for(0x9A1C, block);
        // In the playfield, building pushes aside what's loose in its way:
        // soft ground (dirt, sand, snow: `soft`) is dug out (reported, for
        // whoever built), liquid (water, blood, spilt goo: nothing a living
        // thing holds) is pushed up out of the block to the first open cell
        // over it, or lost if there's none near.
        if !back {
            let top = (block.y + 1) * BLOCK;
            for p in block_cells(block) {
                let Some(c) = self.get(p) else { continue };
                if c.is_air() || c.flags & flags::HELD != 0 {
                    continue;
                }
                if mats.soft(c.material) {
                    self.set(p, Cell::AIR);
                    report.add_removed(c.material);
                } else if mats.phys(c.material).kind == Kind::Liquid {
                    self.set(p, Cell::AIR);
                    if let Some(up) = (top..top + Self::DISPLACE_REACH).map(|y| CellPos::new(p.x, y)).find(|&q| self.get(q).is_some_and(|a| a.is_air())) {
                        self.set(up, c);
                    }
                }
            }
        }
        for p in block_cells(block) {
            if report.placed >= most {
                break;
            }
            let here = if back { self.get_bg(p) } else { self.get(p) };
            // A platform is the top half of its block.
            if !here.is_some_and(|c| Self::room(&mats, c)) || (mats.phys(material).platform && p.y.rem_euclid(BLOCK) < BLOCK / 2) {
                continue;
            }
            let mut c = mats.spawn(material, &mut rng);
            if !back && mats.id("door") == Some(material) {
                c.marks |= crate::cell::marks::PLAYER_BUILT;
            }
            c.shade = mats.natural_shade(material, p.x, p.y, c.shade);
            if back { self.set_bg(p, c) } else { self.set(p, c) };
            report.placed += 1;
        }
        // A building material draws itself by what's round it, and what's
        // round it by it (`look`): what its own rounding cuts isn't spent.
        if mats.tile(material).is_some() {
            let cut = self.stamp_block(block, back);
            report.placed = report.placed.saturating_sub(cut.max(0) as u32);
            self.stamp_round(block, back);
        }
    }

    /// Whether a block holds something solid (three eighths of its cells or
    /// more), and what most of it is.
    fn block_solid(&self, block: CellPos, back: bool) -> Option<MaterialId> {
        let mats = &self.materials;
        let mut counts: Vec<(MaterialId, u32)> = Vec::new();
        let mut solid = 0;
        for p in block_cells(block) {
            let c = if back { self.get_bg(p) } else { self.get(p) };
            let Some(c) = c else { return Some(MaterialId::AIR) };
            // (An illusory wall, a plant drawn as masonry, counts: its
            // neighbours mustn't give it away.)
            let is = if back { !c.is_air() } else { !c.is_air() && (matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder) || mats.tile(c.material).is_some()) };
            if is {
                solid += 1;
                match counts.iter_mut().find(|(m, _)| *m == c.material) {
                    Some(e) => e.1 += 1,
                    None => counts.push((c.material, 1)),
                }
            }
        }
        // (Three eighths: a hammered half block with its corners rounded
        // still counts.)
        (solid * 8 >= BLOCK * BLOCK * 3).then(|| counts.iter().max_by_key(|e| e.1).map(|e| e.0).unwrap_or(MaterialId::AIR))
    }

    /// What's round a block of `material` (`look::Around`).
    fn around_block(&self, block: CellPos, back: bool, material: MaterialId) -> crate::look::Around {
        let at = |dx: i32, dy: i32| self.block_solid(block.offset(dx, dy), back);
        let open = |dx: i32, dy: i32| at(dx, dy).is_none();
        let other = |dx: i32, dy: i32| at(dx, dy).is_some_and(|m| m != material && m != MaterialId::AIR);
        // (A door's blocks of its own straight below and above: only a
        // door asks.)
        let door = matches!(self.materials.tile(material).map(|t| &t.art), Some(crate::look::Art::Door));
        let run = |dir: i32| if door { (1..=8).take_while(|&k| at(0, dir * k) == Some(material)).count() as u8 } else { 0 };
        crate::look::Around {
            n: open(0, 1),
            s: open(0, -1),
            w: open(-1, 0),
            e: open(1, 0),
            nw: open(-1, 1),
            ne: open(1, 1),
            sw: open(-1, -1),
            se: open(1, -1),
            other: [other(0, 1), other(0, -1), other(-1, 0), other(1, 0)],
            below: run(-1),
            above: run(1),
        }
    }

    /// A block's shape, from which of its cells are of `material` (`look`).
    fn shape_in(&self, block: CellPos, back: bool, material: MaterialId) -> crate::look::Shape {
        let (x0, y0) = (block.x * BLOCK, block.y * BLOCK);
        crate::look::shape_of(|cx, cy| {
            let p = CellPos::new(x0 + cx, y0 + cy);
            (if back { self.get_bg(p) } else { self.get(p) }).is_some_and(|c| c.material == material)
        })
    }

    /// A door's blocks (its column, the cell's block and those of door
    /// above and below), and whether it's shut now.
    pub fn door_at(&self, cell: CellPos) -> Option<(Vec<CellPos>, bool)> {
        let mats = &self.materials;
        let (shut, open) = (mats.id("door")?, mats.id("door_open")?);
        let of = |b: CellPos| block_cells(b).filter_map(|p| self.get(p)).fold((0, 0), |(s, o), c| (s + (c.material == shut) as i32, o + (c.material == open) as i32));
        let here = crate::edit::block_of(cell);
        let (s, o) = of(here);
        if s + o == 0 {
            return None;
        }
        let mut blocks = vec![here];
        for dir in [1, -1] {
            let mut b = here.offset(0, dir);
            while blocks.len() < 8 && { let (s, o) = of(b); s + o > 0 } {
                blocks.push(b);
                b = b.offset(0, dir);
            }
        }
        blocks.sort_by_key(|b| b.y);
        let closed = blocks.iter().any(|&b| of(b).0 > 0);
        Some((blocks, closed))
    }

    /// True if this door was placed by the player (monsters cannot push it open).
    pub fn door_player_built(&self, cell: CellPos) -> bool {
        let Some((blocks, _)) = self.door_at(cell) else { return false };
        blocks.iter().any(|&b| {
            block_cells(b).filter_map(|p| self.get(p)).any(|c| c.marks & crate::cell::marks::PLAYER_BUILT != 0)
        })
    }

    /// An open door's cell (`cx`, `cy` in its block, of its `top` or
    /// `bottom` block), as a colour of `door_open`'s (the door's own
    /// sixteen), or none (air): a clean timber header lintel, thin threshold,
    /// and recessed jamb edge, while the passable interior uses index `15`
    /// (rendered transparent by the client so the wide swinging door leaf
    /// sprite takes over cleanly without a 6px slab cluttering the opening).
    fn door_ajar(cx: i32, cy: i32, top: bool, bottom: bool) -> Option<u8> {
        let b = BLOCK;
        if cx >= 6 {
            return None;
        }
        if top && cy == b - 1 {
            return Some(0);
        }
        if top && cy == b - 2 {
            return Some(1);
        }
        if bottom && cy == 0 {
            return Some(0);
        }
        if cx == 0 {
            return Some(if cy % 4 == 0 { 1 } else { 0 });
        }
        Some(15)
    }

    /// Open a shut door (its edge at its hinge and its leaf swung back:
    /// `door_ajar`, nothing of it in a body's way), or shut an open one.
    fn toggle_door(&mut self, cell: CellPos) {
        let mats = self.materials.clone();
        let (Some(shut), Some(open)) = (mats.id("door"), mats.id("door_open")) else { return };
        let Some((blocks, closed)) = self.door_at(cell) else { return };
        let player_built = blocks.iter().any(|&b| {
            block_cells(b).filter_map(|p| self.get(p)).any(|c| c.marks & crate::cell::marks::PLAYER_BUILT != 0)
        });
        let pmark = if player_built { crate::cell::marks::PLAYER_BUILT } else { 0 };
        let mut rng = self.rng_for(0xD008, cell);
        let (lowest, highest) = (blocks[0].y, blocks[blocks.len() - 1].y);
        for &b in &blocks {
            for p in block_cells(b) {
                let Some(c) = self.get(p) else { continue };
                if closed {
                    if c.material == shut {
                        let (cx, cy) = (p.x.rem_euclid(BLOCK), p.y.rem_euclid(BLOCK));
                        let drawn = Self::door_ajar(cx, cy, b.y == highest, b.y == lowest);
                        let mut nc = drawn.map_or(Cell::AIR, |i| Cell::new(open, i * 16 + 8));
                        if !nc.is_air() {
                            nc.marks |= pmark;
                        }
                        self.set(p, nc);
                    }
                } else if c.material == open || Self::room(&mats, c) {
                    let mut nc = mats.spawn(shut, &mut rng);
                    nc.marks |= pmark;
                    self.set(p, nc);
                }
            }
        }
        if !closed {
            for &b in &blocks {
                self.stamp_block(b, false);
            }
        }
    }

    /// A hammer's blow: the block its next shape (`look::Shape`).
    fn shape_block(&mut self, block: CellPos, back: bool) {
        let mats = self.materials.clone();
        let Some(material) = self.block_solid(block, back).filter(|&m| m != MaterialId::AIR) else { return };
        if mats.tile(material).is_none() {
            return;
        }
        let next = self.shape_in(block, back, material).next();
        let mut rng = self.rng_for(0x5AA3, block);
        let (x0, y0) = (block.x * BLOCK, block.y * BLOCK);
        for cy in 0..BLOCK {
            for cx in 0..BLOCK {
                let p = CellPos::new(x0 + cx, y0 + cy);
                let Some(c) = (if back { self.get_bg(p) } else { self.get(p) }) else { continue };
                let room = if back { c.is_air() } else { Self::room(&mats, c) };
                if next.holds(cx, cy) {
                    if room {
                        let c = mats.spawn(material, &mut rng);
                        if back { self.set_bg(p, c) } else { self.set(p, c) };
                    }
                } else if c.material == material {
                    if back { self.set_bg(p, Cell::AIR) } else { self.set(p, Cell::AIR) };
                }
            }
        }
        self.stamp_block(block, back);
        self.stamp_round(block, back);
    }

    /// Draw a block of a building material as what's round it says
    /// (`look`): shade its cells, cut its open corners, fill back corners
    /// that were cut and aren't now (inside its shape). Its cells of the
    /// material removed (+) or added (−).
    pub fn stamp_block(&mut self, block: CellPos, back: bool) -> i32 {
        let mats = self.materials.clone();
        let Some(material) = self.block_solid(block, back).filter(|&m| m != MaterialId::AIR) else { return 0 };
        let Some(tile) = mats.tile(material).cloned() else { return 0 };
        let around = self.around_block(block, back, material);
        let shape = self.shape_in(block, back, material);
        let mut rng = self.rng_for(0x57A3, block);
        let corner = |v: i32| (v as f32) < tile.round || (v as f32) >= BLOCK as f32 - tile.round;
        let mut cut = 0;
        for p in block_cells(block) {
            let Some(c) = (if back { self.get_bg(p) } else { self.get(p) }) else { continue };
            match crate::look::shade_shaped(&tile, p.x, p.y, around, shape) {
                Some(shade) if c.material == material => {
                    let c = Cell { shade, ..c };
                    if back { self.set_bg(p, c) } else { self.set(p, c) };
                }
                Some(shade) if (if back { c.is_air() } else { Self::room(&mats, c) }) && corner(p.x.rem_euclid(BLOCK)) && corner(p.y.rem_euclid(BLOCK)) => {
                    let c = Cell { shade, ..mats.spawn(material, &mut rng) };
                    if back { self.set_bg(p, c) } else { self.set(p, c) };
                    cut -= 1;
                }
                None if c.material == material && shape.holds(p.x.rem_euclid(BLOCK), p.y.rem_euclid(BLOCK)) => {
                    if back { self.set_bg(p, Cell::AIR) } else { self.set(p, Cell::AIR) };
                    cut += 1;
                }
                _ => {}
            }
        }
        cut
    }

    /// Redraw the blocks round one (a block placed or taken: their edges,
    /// their corners).
    pub fn stamp_round(&mut self, block: CellPos, back: bool) {
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
            self.stamp_block(block.offset(dx, dy), back);
        }
    }

    fn shatter(&mut self, center: CellPos, from: CellPos, radius: i32, max_hardness: u8, report: &mut EditReport) {
        let mats = self.materials.clone();
        let mut rng = self.rng_for(0x5A77, center);
        for p in disc(center, radius) {
            let Some(c) = self.get(p) else { continue };
            let ph = *mats.phys(c.material);
            if !matches!(ph.kind, Kind::Static | Kind::Powder) || ph.hardness == u8::MAX || ph.hardness > max_hardness {
                continue;
            }
            report.add_removed(c.material);
            self.set(p, Cell::AIR);
            let mut bit = if ph.crumbles_into != MaterialId::AIR { mats.spawn(ph.crumbles_into, &mut rng) } else { c };
            bit.flags = 0;
            // Away from where it came from, spread out.
            let speed = 2.4 + 3.0 * rng.next_u8() as f32 / 255.0;
            let vel = outward(from, p, &mut rng, speed);
            self.particles.push(Particle::new(center_of(p), vel, bit, 120, Landing::Settle));
        }
    }

    fn explode(&mut self, center: CellPos, radius: i32, power: u8, report: &mut EditReport) {
        let mats = self.materials.clone();
        let mut rng = self.rng_for(0xB00B, center);
        // Sparks: bright, fast, gone in a moment.
        let fire = mats.fire();
        if fire != MaterialId::AIR {
            for _ in 0..(radius * 2).clamp(8, 60) {
                let spark = mats.spawn(fire, &mut rng);
                let speed = 4.5 + 6.0 * rng.next_u8() as f32 / 255.0;
                let vel = outward(center, center, &mut rng, speed);
                let mut sp = Particle::new(center_of(center), vel, spark, 8 + rng.next_u8() as u16 / 16, Landing::Vanish);
                sp.gravity = 0.4;
                self.particles.push(sp);
            }
        }
        let (fire, smoke) = (mats.id("fire"), mats.id("smoke"));
        let r = radius.max(1) as f32;
        let breakable = |h: u8| h < u8::MAX && h <= power;
        for p in disc(center, radius + FLING_RIM) {
            let Some(c) = self.get(p) else { continue };
            let ph = *mats.phys(c.material);
            let d = distance(center, p);
            if d > r + 4.5 {
                // Beyond the shattered rim: the shockwave flings loose stuff.
                let loose = matches!(ph.kind, Kind::Powder | Kind::Liquid) || c.flags & flags::LOOSE != 0;
                if !c.is_air() && loose && rng.chance(110) {
                    self.set(p, Cell::AIR);
                    let speed = power as f32 / 100.0 * (1.8 + 3.0 * (1.0 - (d - r) / FLING_RIM as f32));
                    let vel = outward(center, p, &mut rng, speed);
                    self.particles.push(Particle::new(center_of(p), vel, c, 150, Landing::Settle));
                }
                continue;
            }
            // Background: what grows or is built of wood (trees, leaves, plank
            // walls) is blown away inside the radius; stone and earth walls
            // stand (they come off with a tool), so a blasted tunnel keeps its
            // back wall. The rim sets things alight.
            if let Some(b) = self.get_bg(p)
                && !b.is_air()
            {
                let bp = *mats.phys(b.material);
                let force = power as f32 * (1.0 - 0.5 * (d / r).powi(2));
                let flimsy = bp.kind == Kind::Plant || bp.flammability > 0;
                if d <= r && flimsy && breakable(bp.hardness) && bp.hardness as f32 <= force {
                    report.add_removed(b.material);
                    self.set_bg(p, Cell::AIR);
                } else if bp.flammability > 0 && rng.chance(bp.flammability.saturating_mul(4)) {
                    self.ignite_bg_cell(p, &bp);
                }
            }
            if d <= r {
                let force = power as f32 * (1.0 - 0.5 * (d / r).powi(2));
                let mut now_air = c.is_air();
                if ph.kind == Kind::Liquid || (ph.flung && !c.is_air()) {
                    // Liquid isn't destroyed, it's thrown: up and out, a
                    // geyser; near the heart some flashes to vapour (water
                    // to steam); what burns goes up burning (oil). So is
                    // what's `flung` (gold), whole.
                    if ph.kind == Kind::Liquid && d < r * 0.5 && ph.above_into != MaterialId::AIR && rng.chance(BLAST_BOIL) {
                        let mut vapour = mats.spawn(ph.above_into, &mut rng);
                        vapour.heat = vapour.heat.max(BLAST_VAPOUR_HEAT);
                        self.set(p, vapour);
                    } else {
                        self.set(p, Cell::AIR);
                        let mut drop = c;
                        drop.flags = 0;
                        if ph.flammability > 0 {
                            drop.flags |= flags::BURNING;
                            drop.life = ph.burn_time;
                        }
                        let mut vel = outward(center, p, &mut rng, power as f32 / 100.0 * (2.25 + 5.25 * (1.0 - d / (r + 1.0))));
                        vel[1] = vel[1].abs() * 0.6 + power as f32 / 100.0 * (1.5 + 1.5 * rng.next_u8() as f32 / 255.0);
                        self.particles.push(Particle::new(center_of(p), vel, drop, 200, Landing::Settle));
                    }
                    continue;
                }
                if !c.is_air() {
                    if breakable(ph.hardness) && ph.hardness as f32 <= force {
                        report.add_removed(c.material);
                        self.set(p, Cell::AIR);
                        now_air = true;
                        // Some of it flies: hot debris that lands as rubble, liquid splashes.
                        if matches!(ph.kind, Kind::Static | Kind::Powder | Kind::Liquid) && rng.chance(DEBRIS_CHANCE) {
                            let mut debris = c;
                            debris.flags = 0;
                            debris.heat = debris.heat.saturating_add(BLAST_DEBRIS_HEAT);
                            let vel = outward(center, p, &mut rng, power as f32 / 100.0 * (3.0 + 6.75 * (1.0 - d / (r + 1.0))));
                            self.particles.push(Particle::new(center_of(p), vel, debris, 150, Landing::Settle));
                        }
                    } else if breakable(ph.hardness) && ph.crumbles_into != MaterialId::AIR {
                        let rubble = mats.spawn(ph.crumbles_into, &mut rng);
                        self.set(p, rubble);
                    } else if ph.flammability > 0 {
                        self.ignite_cell(p, &ph, &mut rng);
                    } else {
                        self.add_heat(p, (BLAST_HEAT * (1.0 - d / (r + 4.5))) as i16);
                    }
                }
                if now_air && d < r * 0.85 {
                    let roll = rng.next_u8();
                    let fill = if roll < 70 { fire } else if roll < 130 { smoke } else { None };
                    if let Some(m) = fill {
                        let cell = mats.spawn(m, &mut rng);
                        self.set(p, cell);
                    }
                }
            } else if !c.is_air() {
                // The rim: shattered, not destroyed.
                if breakable(ph.hardness) && ph.crumbles_into != MaterialId::AIR && rng.chance(150) {
                    let rubble = mats.spawn(ph.crumbles_into, &mut rng);
                    self.set(p, rubble);
                } else if ph.flammability > 0 && rng.chance(ph.flammability.saturating_mul(4)) {
                    self.ignite_cell(p, &ph, &mut rng);
                } else {
                    self.add_heat(p, (BLAST_HEAT * 0.4 * (1.0 - (d - r) / 4.5).max(0.0)) as i16);
                }
            }
        }
    }

    /// A wick touches gas in the foreground. Never light a wall behind
    /// it or leave ordinary fire in a cell vacated by the gas.
    pub fn ignite_gas(&mut self, p: CellPos) {
        let Some(c) = self.get(p) else { return };
        let ph = *self.materials.phys(c.material);
        if ph.kind == Kind::Gas && ph.flammability > 0 {
            self.ignite_cell(p, &ph, &mut self.rng_for(0xF14E, p));
        }
    }

    /// Edit-side ignition, same rules as the stepper's: gases flash into
    /// flame, everything else starts burning in place; explosives may go off.
    fn ignite_cell(&mut self, p: CellPos, ph: &MatPhys, rng: &mut Rng) {
        let Some(mut c) = self.get(p) else { return };
        if let Some(ex) = ph.explodes
            && rng.chance(ex.chance)
            && (ph.kind != Kind::Gas || crate::rules::dense_gas(|dx, dy| self.get(p.offset(dx, dy)).is_some_and(|n| n.material == c.material)))
        {
            self.pending_explosions.push((p, ex));
        }
        if matches!(ph.kind, Kind::Gas | Kind::Fire) {
            if ph.kind == Kind::Gas {
                self.flashes.push((p, c.material));
            }
            let flame = self.materials.spawn(self.materials.flame_for(ph), rng);
            self.set(p, flame);
        } else if c.flags & flags::BURNING == 0 {
            c.flags |= flags::BURNING;
            c.life = ph.burn_time;
            c.heat = c.heat.max(650);
            self.set(p, c);
        }
    }

    fn add_heat(&mut self, p: CellPos, amount: i16) {
        if amount == 0 {
            return;
        }
        if let Some(mut c) = self.get(p)
            && !c.is_air()
        {
            // (Heat, not degrees: what holds more for a degree warms less.)
            let cap = self.materials.phys(c.material).capacity.max(1) as i32;
            let amount = (amount as i32 * 16 / cap) as i16;
            c.heat = c.heat.saturating_add(amount).clamp(-300, 4000);
            self.set(p, c);
        }
    }

    fn heat(&mut self, center: CellPos, radius: i32, amount: i16) {
        let r = radius as f32 + 0.5;
        let mats = self.materials.clone();
        let steam = mats.id("steam");
        let mut rng = self.rng_for(0xC001, center);
        for p in disc(center, radius) {
            let falloff = 1.0 - 0.5 * distance(center, p) / r;
            let a = (amount as f32 * falloff) as i16;
            if a < 0 {
                // Cooling / frost actively quenches flames and burning wood in
                // both foreground and background (even when foreground flames
                // or smoke sit in front of a burning background wooden wall!).
                let fg_blocks_bg = if let Some(mut c) = self.get(p) {
                    let ph = mats.phys(c.material);
                    if ph.kind == Kind::Fire {
                        // Snuff open flame into a puff of steam or air.
                        if let Some(st) = steam
                            && rng.chance(28)
                        {
                            self.set(p, mats.spawn(st, &mut rng));
                        } else {
                            self.set(p, Cell::AIR);
                        }
                        false
                    } else if !c.is_air() {
                        let cooling = if c.flags & flags::BURNING != 0 { a.saturating_mul(3) } else { a };
                        c.heat = c.heat.saturating_add(cooling).clamp(-300, 1200);
                        if c.flags & flags::BURNING != 0 && (c.heat <= 180 || c.heat < ph.ignites_at) {
                            c.flags &= !flags::BURNING;
                            c.heat = c.heat.min(60);
                        }
                        self.set(p, c);
                        matches!(ph.kind, Kind::Static | Kind::Powder)
                    } else {
                        false
                    }
                } else {
                    true
                };
                if !fg_blocks_bg
                    && let Some(mut b) = self.get_bg(p)
                    && !b.is_air()
                {
                    let bp = mats.phys(b.material);
                    let was_burning = b.flags & flags::BURNING != 0;
                    let cooling = if was_burning { a.saturating_mul(3) } else { a };
                    b.heat = b.heat.saturating_add(cooling).clamp(-300, 1200);
                    if was_burning && (b.heat <= 180 || b.heat < bp.ignites_at) {
                        b.flags &= !flags::BURNING;
                        b.heat = b.heat.min(60);
                        if let Some(st) = steam
                            && self.get(p).is_some_and(|f| f.is_air())
                            && rng.chance(22)
                        {
                            self.set(p, mats.spawn(st, &mut rng));
                        }
                    }
                    self.set_bg(p, b);
                }
            } else {
                self.add_heat(p, a);
                // Where the playfield is open, the background takes the heat: a
                // heat gun on a tree sets it alight (the step decides when).
                if self.get(p).is_some_and(|f| f.is_air())
                    && let Some(mut b) = self.get_bg(p)
                    && !b.is_air()
                {
                    b.heat = b.heat.saturating_add(a).clamp(-300, 1200);
                    self.set_bg(p, b);
                }
            }
        }
    }

    fn ignite(&mut self, center: CellPos, radius: i32, flames: bool, report: &mut EditReport) {
        let mats = self.materials.clone();
        let mut rng = self.rng_for(0xF14E, center);
        let Some(fire) = mats.id("fire") else { return };
        for p in disc(center, radius) {
            let Some(c) = self.get(p) else { continue };
            let ph = mats.phys(c.material);
            if c.is_air() {
                if !flames {
                    continue;
                }
                if rng.chance(60) {
                    let flame = mats.spawn(fire, &mut rng);
                    self.set(p, flame);
                    report.placed += 1;
                }
            } else if ph.flammability > 0 {
                let ph = *ph;
                self.ignite_cell(p, &ph, &mut rng);
                report.placed += 1;
            }
            if let Some(b) = self.get_bg(p)
                && !b.is_air()
                && mats.phys(b.material).flammability > 0
            {
                let bp = *mats.phys(b.material);
                self.ignite_bg_cell(p, &bp);
                report.placed += 1;
            }
        }
    }

    /// See `WorldEdit::Displace`. A body moving through liquid trades
    /// places with it, the way sand sinking through water does: the liquid in
    /// the cells it moves into goes to the cells it just left (where those are
    /// open: at a surface, not under water, where it's liquid all round).
    /// Fast, some of it splashes up and out instead.
    fn displace(&mut self, min: CellPos, max: CellPos, vel: [i16; 2]) {
        let vel = [vel[0] as f32 / 16.0, vel[1] as f32 / 16.0];
        let mats = self.materials.clone();
        let mut rng = self.rng_for(0xD15B, min);
        let speed = (vel[0] * vel[0] + vel[1] * vel[1]).sqrt();
        // (Not what's held by something living: a slime's goo stays.)
        let liquid = |c: Cell| !c.is_air() && mats.phys(c.material).kind == Kind::Liquid && c.flags & crate::cell::flags::HELD == 0;
        let open = |c: Cell| c.is_air() || matches!(mats.phys(c.material).kind, Kind::Gas);
        // This tick's move in whole cells (a slow one now and then, by chance).
        let mut step = |v: f32| {
            let whole = v.trunc();
            let part = (v - whole).abs();
            (whole + if rng.next_u8() as f32 / 256.0 < part { v.signum() } else { 0.0 }) as i32
        };
        let (dx, dy) = (step(vel[0]), step(vel[1]));
        if dx == 0 && dy == 0 {
            return;
        }
        let (old_min, old_max) = (min.offset(-dx, -dy), max.offset(-dx, -dy));
        let in_box = |p: CellPos, lo: CellPos, hi: CellPos| p.x >= lo.x && p.x <= hi.x && p.y >= lo.y && p.y <= hi.y;
        // Where it was and isn't any more, open: room for what it pushes.
        let mut room: Vec<CellPos> = (old_min.y..=old_max.y)
            .flat_map(|y| (old_min.x..=old_max.x).map(move |x| CellPos::new(x, y)))
            .filter(|&p| !in_box(p, min, max) && self.get(p).is_some_and(open))
            .collect();
        for y in min.y..=max.y {
            for x in min.x..=max.x {
                let p = CellPos::new(x, y);
                if in_box(p, old_min, old_max) {
                    continue;
                }
                let Some(c) = self.get(p).filter(|&c| liquid(c)) else { continue };
                if room.is_empty() {
                    return;
                }
                // Fast, at a surface: splash up and out, away from the body's
                // middle.
                if speed > SPLASH_SPEED && rng.chance(SPLASH_CHANCE) {
                    let side = if (x * 2) < (min.x + max.x) { -1.0 } else { 1.0 };
                    let up = speed * (0.35 + rng.next_u8() as f32 / 600.0);
                    let v = [side * speed * 0.3 + vel[0] * 0.3, up];
                    self.set(p, Cell::AIR);
                    self.particles.push(Particle::new([x as f32 + 0.5, max.y as f32 + 2.25], v, c, 120, Landing::Settle));
                    room.pop();
                    continue;
                }
                // The nearest room behind it.
                let k = (0..room.len()).min_by_key(|&k| (room[k].x - x).abs() + (room[k].y - y).abs()).expect("room");
                let to = room.swap_remove(k);
                self.set(p, Cell::AIR);
                self.set(to, c);
            }
        }
    }

    fn ignite_bg_cell(&mut self, p: CellPos, ph: &MatPhys) {
        if let Some(mut b) = self.get_bg(p)
            && !b.is_air()
            && b.flags & flags::BURNING == 0
        {
            b.flags |= flags::BURNING;
            b.life = ph.burn_time;
            // Lit, it starts hot: whether it keeps going is up to the heat
            // around it (SPEC §3.8).
            let lit = (ph.ignites_at as i32 - self.climate.ambient(p.x, p.y) + 40).clamp(0, 1200) as i16;
            b.heat = b.heat.max(lit);
            self.set_bg(p, b);
        }
    }

    fn loosen_if_removed(&mut self, center: CellPos, reach: i32, report: &EditReport) {
        if !report.removed.is_empty() {
            self.cutting = true;
            self.loosen_fragments(center, reach);
            self.cutting = false;
            self.loosen_around(center, reach, &mut FxHashSet::default(), Layer::Back);
        }
    }

    /// After destruction around `center`: every solid (`Static`) piece near it
    /// that no longer rests on ground becomes loose and falls as rubble of its
    /// own material. Returns cells loosened.
    ///
    /// "Ground" is anything connected (sharing an edge) to bedrock, to the
    /// unloaded world, or to more than `ANCHOR_BUDGET` cells of solid. A piece
    /// hanging by a diagonal corner is not attached.
    pub fn loosen_fragments(&mut self, center: CellPos, reach: i32) -> usize {
        self.loosen_around(center, reach, &mut FxHashSet::default(), Layer::Front)
    }

    /// The same for the background near `center`: growths (and what's left
    /// of them) no longer held up come down (`loosen_around`).
    pub fn loosen_background(&mut self, center: CellPos, reach: i32) -> usize {
        self.loosen_around(center, reach, &mut FxHashSet::default(), Layer::Back)
    }

    /// `anchored` is shared across calls in one tick, so ground explored by
    /// one check is known to the next.
    ///
    /// Background pieces count as held up where they rest against solid
    /// playfield (a trunk's base in the ground, a cave wall behind rock); a
    /// detached background piece drops into the playfield (`drop_background`).
    fn loosen_around(&mut self, center: CellPos, reach: i32, anchored: &mut FxHashSet<CellPos>, layer: Layer) -> usize {
        match layer {
            Layer::Front => self.loosen_pass(center, reach, anchored, Pass::Front, &[]).0,
            Layer::Back => {
                let (mut n, mut removed) = self.loosen_pass(center, reach, anchored, Pass::Wood, &[]);
                // A tree felled within its share: what it left past the
                // halfway marks (its branches' ends) drops if nothing holds it.
                if self.felling.take().is_some() && !removed.is_empty() {
                    let (k, more) = self.loosen_pass(center, reach, &mut FxHashSet::default(), Pass::Wood, &removed);
                    n += k;
                    removed.extend(more);
                }
                // What came away may have been all that held a twig touching
                // it only by a corner: those go too.
                let mut last = removed.clone();
                for _ in 0..AGAIN {
                    if last.is_empty() {
                        break;
                    }
                    let (k, more) = self.loosen_pass(center, -4, anchored, Pass::Wood, &last);
                    n += k;
                    removed.extend(more.iter().copied());
                    last = more;
                }
                // Leaves left without wood, near the cut or around what fell
                // (and around the leaves that then fall).
                let (mut m, mut last) = self.loosen_pass(center, reach, &mut FxHashSet::default(), Pass::Leaves, &removed);
                for _ in 0..AGAIN {
                    if last.is_empty() {
                        break;
                    }
                    let (k, more) = self.loosen_pass(center, -4, &mut FxHashSet::default(), Pass::Leaves, &last);
                    m += k;
                    last = more;
                }
                n + m
            }
        }
    }

    /// One flood pass. `extra` are more places to start from. Returns cells
    /// loosened and every cell it took out of the background.
    fn loosen_pass(
        &mut self,
        center: CellPos,
        reach: i32,
        anchored: &mut FxHashSet<CellPos>,
        pass: Pass,
        extra: &[CellPos],
    ) -> (usize, Vec<CellPos>) {
        let mats = self.materials.clone();
        enum Probe {
            Solid,
            Anchor,
            Open,
            /// Background with solid playfield in front: an anchor, if
            /// that's on the ground itself (`front_held`).
            Front,
        }
        let front_solid = |c: Cell| {
            let ph = mats.phys(c.material);
            matches!(ph.kind, Kind::Static | Kind::Powder) && c.flags & flags::LOOSE == 0 && mats.bears_load(c)
        };
        let plant = |c: Cell| mats.phys(c.material).kind == Kind::Plant;
        // (`fronted`: solid playfield in front of it counts; not, once
        // that's found to be adrift itself.)
        let probe = |w: &World, p: CellPos, fronted: bool| match pass {
            Pass::Front => match w.get(p) {
                None => Probe::Anchor, // world edge / unloaded
                Some(c) => {
                    let ph = mats.phys(c.material);
                    if ph.kind != Kind::Static || c.flags & flags::LOOSE != 0 || !mats.bears_load(c) {
                        Probe::Open
                    } else if ph.hardness == u8::MAX {
                        Probe::Anchor // bedrock
                    } else {
                        Probe::Solid
                    }
                }
            },
            Pass::Wood | Pass::Leaves => match (w.get_bg(p), w.get(p)) {
                (None, _) | (_, None) => Probe::Anchor,
                // Felling: past the halfway mark to the next trunk it's that
                // tree's wood (a branch touching ours doesn't hold ours up).
                // (And cut through, nothing under the cut holds it up.)
                _ if pass == Pass::Wood && w.felling.is_some_and(|(lo, hi, floor)| p.x < lo || p.x > hi || floor.is_some_and(|f| p.y < f)) => Probe::Open,
                // (Leaves waiting to show behind what burnt hold the ones
                // beside them: `hidden_at`.)
                (Some(b), _) if b.is_air() && pass == Pass::Leaves && !w.hidden_at.is_empty() && w.hidden_at.contains(&p) => Probe::Anchor,
                (Some(b), _) if b.is_air() => Probe::Open,
                (Some(b), _) if mats.phys(b.material).hardness == u8::MAX => Probe::Anchor,
                // (Cut through: the buried side of the trunk above the cut
                // isn't rooted, it comes away with the rest.)
                (Some(b), Some(f)) if pass == Pass::Wood && front_solid(f) && w.felling.is_some_and(|(_, _, floor)| floor.is_some()) && mats.phys(b.material).grows && !plant(b) => Probe::Solid,
                (Some(_), Some(f)) if fronted && front_solid(f) => Probe::Front,
                // Charred wood carries nothing (it hangs on until it burns away).
                (Some(b), _) if pass == Pass::Wood && !mats.bears_load(b) => Probe::Open,
                // Walls (rock behind a cave) neither fall nor hold growths up.
                // (What's left of a growth, a charred trunk, isn't a wall:
                // it's held up or it comes down, as wood.)
                (Some(b), _) if !plant(b) && !mats.phys(b.material).grows && !mats.phys(b.material).remains => Probe::Open,
                // Wood: leaves carry nothing. Leaves: any wood holds them.
                (Some(b), _) if plant(b) != (pass == Pass::Leaves) => {
                    if pass == Pass::Wood { Probe::Open } else { Probe::Anchor }
                }
                _ => Probe::Solid,
            },
        };

        // Solid playfield in front of a growth holds it up only if it's on
        // the ground itself: melt water frozen in a burning crown (ice, in
        // the air) held the whole tree up when its trunk had burnt through.
        // Held: it reaches bedrock, the unloaded world or `FRONT_HELD` cells
        // of solid, or it floats by right (aerolite). Each lump is looked at
        // once a pass (`fronts`); one that isn't held is left to the
        // playfield's own check (`adrift`).
        // (A tick's background checks share what they find: `fronts_kept`.)
        let mut fronts: FxHashMap<CellPos, bool> = if pass != Pass::Front && self.fronts_kept { std::mem::take(&mut self.fronts) } else { FxHashMap::default() };
        let mut adrift: Vec<CellPos> = Vec::new();
        let front_held = |w: &World, at: CellPos, fronts: &mut FxHashMap<CellPos, bool>, adrift: &mut Vec<CellPos>| -> bool {
            if let Some(&held) = fronts.get(&at) {
                return held;
            }
            let mut lump = vec![at];
            let mut seen: FxHashSet<CellPos> = FxHashSet::default();
            seen.insert(at);
            let mut held = false;
            let mut i = 0;
            'flood: while i < lump.len() {
                let p = lump[i];
                i += 1;
                if lump.len() > FRONT_HELD || w.get(p).is_some_and(|c| mats.phys(c.material).lifts || mats.phys(c.material).hardness == u8::MAX) {
                    held = true;
                    break;
                }
                for (ox, oy) in [(0, -1), (1, 0), (-1, 0), (0, 1)] {
                    let q = p.offset(ox, oy);
                    match w.get(q) {
                        None => {
                            held = true;
                            break 'flood;
                        }
                        Some(c) if front_solid(c) && seen.insert(q) => lump.push(q),
                        _ => {}
                    }
                }
            }
            if !held {
                adrift.push(at);
            }
            fronts.extend(lump.into_iter().map(|p| (p, held)));
            held
        };

        let budget = if pass == Pass::Front {
            ANCHOR_BUDGET
        } else if self.late_look {
            LATE_BUDGET
        } else {
            ANCHOR_BUDGET_BG
        };
        let mut removed: Vec<CellPos> = Vec::new();
        let mut loosened = 0;
        let mut piece: Vec<CellPos> = Vec::new();
        let mut seen: FxHashSet<CellPos> = FxHashSet::default();
        // (With each: whether it's the piece's own, and if not, where the
        // flood left the piece's own wood for another tree's.)
        let mut stack: Vec<(CellPos, Option<CellPos>)> = Vec::new();
        // Another tree's wood the flood has been through, this piece.
        let mut through: FxHashSet<CellPos> = FxHashSet::default();
        // Which tree a cell of wood is of (`marks::tree`; 0: not known, or
        // not asked: only a growth's wood is held by its own tree alone).
        let tree = |w: &World, p: CellPos| if pass == Pass::Wood { w.get_bg(p).map_or(0, crate::cell::marks::tree) } else { 0 };
        // Start from the damaged area and its rim: what was attached through it.
        let reach = reach + 3;
        let mut seeds: Vec<CellPos> =
            (-reach..=reach).rev().flat_map(|dy| (-reach..=reach).rev().map(move |dx| center.offset(dx, dy))).collect();
        for &p in extra {
            seeds.extend([(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)].map(|(dx, dy)| p.offset(dx, dy)));
        }
        while let Some(start) = seeds.pop() {
            {
                if anchored.contains(&start) || seen.contains(&start) {
                    continue;
                }
                match probe(self, start, true) {
                    Probe::Solid => {}
                    Probe::Front if !front_held(self, start, &mut fronts, &mut adrift) && matches!(probe(self, start, false), Probe::Solid) => {}
                    _ => continue,
                }
                piece.clear();
                stack.clear();
                through.clear();
                stack.push((start, None));
                seen.insert(start);
                // Where trees cross, the wood is one mass, but each stands on
                // its own roots: the flood goes on through another tree's
                // wood (a limb runs on behind a neighbour's trunk, a little
                // way: `THROUGH`), and what holds this piece up is ground
                // reached from its own wood, never the other's.
                let mine = tree(self, start);
                let own = |t: u8| mine == 0 || t == 0 || t == mine;
                let mut grounded = false;
                // (Playfield: how much of the piece is a growth's wood, a
                // tree come to rest. That's no ground, however much of it:
                // a fallen tree whose prop burns away falls again. What
                // counts is the rest, and a tree's size in all.)
                let mut grown = 0;
                while let Some((p, left)) = stack.pop() {
                    if left.is_none() {
                        piece.push(p);
                    }
                    if pass == Pass::Front {
                        grown += self.get(p).is_some_and(|c| mats.phys(c.material).grows) as usize;
                        if piece.len() - grown > budget || piece.len() > ANCHOR_BUDGET_BG {
                            grounded = true;
                            break;
                        }
                    } else if piece.len() + through.len() > budget {
                        grounded = true;
                        break;
                    }
                    // Downward last, so it's explored first: an intact tree
                    // reaches its roots without flooding the crown.
                    for (ox, oy) in [(0, 1), (1, 0), (-1, 0), (0, -1)] {
                        let q = p.offset(ox, oy);
                        let theirs = !own(tree(self, q));
                        // Ground first: cells an earlier flood proved grounded
                        // are also `seen`, and skipping them as explored made
                        // a piece still standing on them look detached.
                        // (Another tree's, grounded, is no ground of ours.)
                        if !theirs && anchored.contains(&q) {
                            grounded = true;
                            break;
                        }
                        if if theirs { through.contains(&q) } else { seen.contains(&q) } {
                            continue;
                        }
                        let found = match probe(self, q, true) {
                            Probe::Front if front_held(self, q, &mut fronts, &mut adrift) => Probe::Anchor,
                            Probe::Front => probe(self, q, false),
                            found => found,
                        };
                        match found {
                            // (Its own wood on the ground, or ground under
                            // its own wood: not the other tree's foot, nor
                            // the ground under that.)
                            Probe::Anchor | Probe::Front => grounded |= !theirs && (left.is_none() || tree(self, q) == mine && mine != 0),
                            Probe::Solid if theirs => {
                                let from = left.unwrap_or(p);
                                if (q.x - from.x).abs().max((q.y - from.y).abs()) <= THROUGH {
                                    through.insert(q);
                                    stack.push((q, Some(from)));
                                }
                            }
                            Probe::Solid => {
                                seen.insert(q);
                                stack.push((q, None));
                            }
                            Probe::Open => {}
                        }
                    }
                    if grounded {
                        break;
                    }
                }
                if grounded {
                    anchored.extend(piece.iter().copied());
                    anchored.extend(stack.iter().filter(|(_, left)| left.is_none()).map(|&(p, _)| p));
                    continue;
                }
                // Held up by its aerolite: it floats free (the game's to
                // take over), and holds up what's on it.
                if pass == Pass::Front && piece.iter().any(|&p| self.get(p).is_some_and(|c| mats.phys(c.material).lifts)) {
                    anchored.extend(piece.iter().copied());
                    self.freed.push(std::mem::take(&mut piece));
                    continue;
                }
                if pass != Pass::Front {
                    removed.extend(self.drop_background(&piece));
                    // (What was filled in behind it is another tree's, there
                    // now: not the piece that was looked at.)
                    // (And looked over soon in their own right: a tuft
                    // filled in on a twig that's about to go, or joined
                    // to one that hangs already.)
                    self.pending_bg_tiles.extend(self.filled.iter().map(|p| CellPos::new(p.x >> FRAGMENT_TILE_BITS, p.y >> FRAGMENT_TILE_BITS)));
                    for p in self.filled.drain(..) {
                        seen.remove(&p);
                    }
                }
                // Weightless (out in space), what comes away doesn't hang
                // there as rubble: a chunk (not too big: bigger, it's an
                // asteroid in its own right) drifts off as a body, away from
                // where it broke, turning a little; a crumb or two drift off
                // as dust.
                if pass == Pass::Front && self.cutting && piece.len() <= SPACE_CHUNK_MAX && self.climate.gravity(piece[0].y) < crate::climate::WEIGHTLESS {
                    let n = piece.len() as f32;
                    let mid = piece.iter().fold([0.0f32; 2], |a, p| [a[0] + p.x as f32 + 0.5, a[1] + p.y as f32 + 0.5]);
                    let mid = [mid[0] / n, mid[1] / n];
                    let away = [mid[0] - center.x as f32 - 0.5, mid[1] - center.y as f32 - 0.5];
                    let l = (away[0] * away[0] + away[1] * away[1]).sqrt().max(1e-3);
                    let mut rng = self.rng_for(0x5BAC, piece[0]);
                    let push = SPACE_DRIFT * (0.6 + rng.next_u8() as f32 / 255.0 * 0.8);
                    let v = [away[0] / l * push, away[1] / l * push];
                    if piece.len() >= OBJECT_MIN_CELLS {
                        let cells = std::mem::take(&mut piece);
                        let id = self.lift_cells(cells);
                        if let Some(b) = self.body_mut(id) {
                            b.vel = v;
                            b.omega = (rng.next_u8() as f32 / 255.0 - 0.5) * 0.02;
                        }
                    } else {
                        for &p in &piece {
                            let Some(mut c) = self.get(p) else { continue };
                            self.set(p, Cell::AIR);
                            c.flags &= !flags::LOOSE;
                            let jig = |r: &mut Rng| (r.next_u8() as f32 / 255.0 - 0.5) * 0.1;
                            self.particles.push(Particle::new(center_of(p), [v[0] + jig(&mut rng), v[1] + jig(&mut rng)], c, 600, Landing::Settle));
                        }
                    }
                    loosened += n as usize;
                    continue;
                }
                // A thing (a log, a casting: with anything stuck to it) falls
                // whole; lying on sand or rock it stays (it rests there:
                // lifted, it would only land and settle again). On a liquid
                // it sinks if it's heavier (gold in magma, stone in water:
                // a body passes through liquid to the bottom, pushing it
                // aside), else it floats, and is looked at again now and
                // then in case the liquid drains away from under it.
                let object = pass == Pass::Front && piece.len() >= OBJECT_MIN_CELLS && piece.iter().any(|&p| self.get(p).is_some_and(|c| mats.phys(c.material).object));
                // A chunk of anything solid (rock cut out of a roof, a
                // piece of a wall blown free) comes away whole too, and
                // falls as one: it tumbles, lands, and breaks if it lands
                // hard (`fractures`). Crumbs are rubble, as is anything
                // past what the tick's bodies can carry. (Weightless,
                // nothing falls: what isn't cut loose hangs where it is.)
                let chunk = pass == Pass::Front && piece.len() >= CHUNK_MIN_CELLS && self.bodies.len() < MAX_CHUNK_BODIES && self.climate.gravity(piece[0].y) >= crate::climate::WEIGHTLESS;
                // (A tree come to rest, however big: it lies there while
                // something under it holds it, and falls whole when not;
                // never rubble for its size.)
                let wooden = pass == Pass::Front && grown * 2 > piece.len();
                if (object || chunk) && (piece.len() <= OBJECT_MAX || wooden) {
                    let inside: FxHashSet<CellPos> = piece.iter().copied().collect();
                    let weight = piece.iter().filter_map(|&p| self.get(p)).map(|c| mats.phys(c.material).density as u32).sum::<u32>() / piece.len() as u32;
                    let mut on_liquid = false;
                    // (A tree's own size holds nothing of it up: what it
                    // lies on is held if it's on the ground without the
                    // tree. Ash in its fork, a charred twig of its own,
                    // joined to it, would be held by the tree they hold.)
                    let mut apart: FxHashMap<CellPos, bool> = FxHashMap::default();
                    let mut held_apart = |w: &World, at: CellPos| -> bool {
                        if let Some(&held) = apart.get(&at) {
                            return held;
                        }
                        let mut lump = vec![at];
                        let mut seen: FxHashSet<CellPos> = FxHashSet::default();
                        seen.insert(at);
                        let mut held = false;
                        let mut i = 0;
                        'flood: while i < lump.len() {
                            let p = lump[i];
                            i += 1;
                            if lump.len() > FRONT_HELD || w.get(p).is_some_and(|c| mats.phys(c.material).lifts || mats.phys(c.material).hardness == u8::MAX) {
                                held = true;
                                break;
                            }
                            for (ox, oy) in [(0, -1), (1, 0), (-1, 0), (0, 1)] {
                                let q = p.offset(ox, oy);
                                match w.get(q) {
                                    None => {
                                        held = true;
                                        break 'flood;
                                    }
                                    Some(c) if front_solid(c) && !inside.contains(&q) && seen.insert(q) => lump.push(q),
                                    _ => {}
                                }
                            }
                        }
                        apart.extend(lump.into_iter().map(|p| (p, held)));
                        held
                    };
                    let resting = piece.iter().any(|p| {
                        let q = p.offset(0, -1);
                        let Some(c) = self.get(q).filter(|c| !inside.contains(&q) && !c.is_air()) else { return false };
                        // (Not on rubble that's falling itself: on a heap
                        // of it, lying on something, it rests. Not on
                        // itself, though: rubble caught in a fork of it,
                        // under another limb, held it up in the air.)
                        if c.flags & flags::LOOSE != 0 {
                            let under = (1..=RUBBLE_DEEP).map(|d| q.offset(0, -d)).find(|&u| self.get(u).is_none_or(|c| c.flags & flags::LOOSE == 0));
                            let Some(u) = under else { return true };
                            if inside.contains(&u) || self.get(u).is_some_and(|c| c.is_air()) {
                                return false;
                            }
                            // (A tree's: nor on a heap that lies on ash in
                            // its own fork.)
                            if wooden && self.get(u).is_some_and(|c| matches!(mats.phys(c.material).kind, Kind::Powder | Kind::Static)) {
                                return held_apart(self, u);
                            }
                        }
                        let ph = mats.phys(c.material);
                        match ph.kind {
                            // (Rubble lying on something: as above.)
                            Kind::Powder | Kind::Static if c.flags & flags::LOOSE != 0 => true,
                            // (What it lies on is on the ground itself: a
                            // flake of ash in the air under it, a charred
                            // twig, ice frozen in a burning crown held a
                            // length of trunk up there for good.)
                            Kind::Powder | Kind::Static if wooden => held_apart(self, q),
                            Kind::Powder | Kind::Static => front_held(self, q, &mut fronts, &mut adrift),
                            // (Afloat if it's no heavier than the liquid.)
                            // (Not on a puddle in its own fork, a limb of it
                            // over that: water it carries doesn't carry it.)
                            Kind::Liquid if weight <= ph.density as u32 => {
                                let bed = (1..=RUBBLE_DEEP).map(|d| q.offset(0, -d)).find(|&u| self.get(u).is_none_or(|c| c.is_air() || mats.phys(c.material).kind != Kind::Liquid));
                                if bed.is_some_and(|u| inside.contains(&u)) {
                                    return false;
                                }
                                on_liquid = true;
                                true
                            }
                            _ => false,
                        }
                    });
                    if !resting {
                        let cells = std::mem::take(&mut piece);
                        loosened += cells.len();
                        self.look_behind(&cells);
                        self.lift_cells(cells);
                    } else if on_liquid && self.afloat.len() < MAX_AFLOAT {
                        self.afloat.push((self.tick + AFLOAT_EVERY, piece[0]));
                    }
                    continue;
                }
                if pass == Pass::Front {
                    self.look_behind(&piece);
                }
                for &p in &piece {
                    if pass == Pass::Front
                        && let Some(mut c) = self.get(p)
                    {
                        c.flags |= flags::LOOSE;
                        self.set(p, c);
                    }
                    loosened += 1;
                    // Whatever this piece held up, even by a corner, may be next.
                    for (ox, oy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                        seeds.push(p.offset(ox, oy));
                    }
                }
            }
        }
        self.pending_fragment_tiles.extend(adrift.into_iter().map(|p| CellPos::new(p.x >> FRAGMENT_TILE_BITS, p.y >> FRAGMENT_TILE_BITS)));
        if pass != Pass::Front && self.fronts_kept {
            self.fronts = fronts;
        }
        (loosened, removed)
    }

    /// Share the leaves around a felled `piece` of wood between it and any
    /// other wood nearby, each leaf to the nearest (through leaves). Returns
    /// the piece with its leaves, and the leaves nothing holds any more (no
    /// wood within `LEAF_REACH`).
    fn split_crown(&self, piece: &[CellPos]) -> (Vec<CellPos>, Vec<CellPos>) {
        let mats = &self.materials;
        let leaf = |p: CellPos| self.get_bg(p).is_some_and(|b| !b.is_air() && mats.phys(b.material).kind == Kind::Plant);
        let own: FxHashSet<CellPos> = piece.iter().copied().collect();
        // Which tree the piece is of (`marks::tree`; 0: not known): its
        // leaves are that tree's, and only that tree's other wood has a
        // claim on them (crowns run into each other, and a leaf is its own
        // tree's however near the neighbour's bough).
        let mine = piece.iter().filter_map(|&p| self.get_bg(p)).map(crate::cell::marks::tree).find(|&t| t != 0).unwrap_or(0);
        let ours = |p: CellPos| {
            let t = self.get_bg(p).map_or(0, crate::cell::marks::tree);
            mine == 0 || t == 0 || t == mine
        };
        const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
        // Distance from the felled wood, out to twice the reach: far enough to
        // see every other wood that could hold a leaf within reach of it.
        // (On through another tree's wood and leaves, a little way
        // (`THROUGH`): in front of ours, they cut our leaves off from us
        // only to the eye. No further: the neighbour's crown isn't ours
        // to look through.)
        let mut from_piece: FxHashMap<CellPos, u32> = FxHashMap::default();
        let mut frontier: Vec<(CellPos, i32)> = piece.iter().map(|&p| (p, 0)).collect();
        for d in 1..=2 * LEAF_REACH {
            let mut next = Vec::new();
            for (p, run) in frontier {
                for (dx, dy) in N4 {
                    let q = p.offset(dx, dy);
                    if own.contains(&q) || from_piece.contains_key(&q) {
                        continue;
                    }
                    let run = if ours(q) {
                        if !leaf(q) {
                            continue;
                        }
                        0
                    } else if run < THROUGH && self.get_bg(q).is_some_and(|b| !b.is_air()) {
                        run + 1
                    } else {
                        continue;
                    };
                    from_piece.insert(q, d);
                    next.push((q, run));
                }
            }
            frontier = next;
        }
        // Distance from any other holder: other wood, or leaves resting on
        // solid playfield.
        let holds = |p: CellPos| -> bool {
            N4.iter().any(|&(dx, dy)| {
                let q = p.offset(dx, dy);
                !own.contains(&q) && self.get_bg(q).is_none_or(|b| !b.is_air() && mats.phys(b.material).kind != Kind::Plant) && ours(q)
            }) || self.get(p).is_some_and(|f| !f.is_air() && matches!(mats.phys(f.material).kind, Kind::Static | Kind::Powder))
        };
        let mut keys: Vec<CellPos> = from_piece.keys().copied().collect();
        keys.sort_by_key(|p| (p.y, p.x));
        let mut from_other: FxHashMap<CellPos, u32> = FxHashMap::default();
        let mut frontier: Vec<CellPos> = keys.iter().copied().filter(|&p| holds(p)).collect();
        for &p in &frontier {
            from_other.insert(p, 1);
        }
        for d in 2..=LEAF_REACH {
            let mut next = Vec::new();
            for p in frontier {
                for (dx, dy) in N4 {
                    let q = p.offset(dx, dy);
                    if from_piece.contains_key(&q) && !from_other.contains_key(&q) {
                        from_other.insert(q, d);
                        next.push(q);
                    }
                }
            }
            frontier = next;
        }
        let mut taken = piece.to_vec();
        let mut orphans = Vec::new();
        for p in keys {
            // (Another tree's leaves stay where they are: its own. And its
            // wood, come through.)
            if !ours(p) || !leaf(p) {
                continue;
            }
            let a = from_piece[&p];
            let b = from_other.get(&p).copied().unwrap_or(u32::MAX);
            if a <= LEAF_REACH && a < b {
                taken.push(p);
            } else if a <= LEAF_REACH && b > LEAF_REACH {
                orphans.push(p);
            }
        }
        (taken, orphans)
    }

    /// The cut tree's share of the wood about `cut`: from halfway to the
    /// next trunk on the left to halfway to the next on the right (trunks:
    /// growths rooted in the ground, behind solid playfield, below and about
    /// the cut). `None`: no trunk near (not a tree).
    fn tree_share(&self, cut: CellPos) -> Option<(i32, i32, (i32, i32))> {
        const LOOK: i32 = 240;
        let mats = &self.materials;
        let rooted = |x: i32| {
            (cut.y - 120..=cut.y + 10).any(|y| {
                let p = CellPos::new(x, y);
                self.get_bg(p).is_some_and(|b| mats.phys(b.material).grows && mats.phys(b.material).kind != Kind::Plant)
                    && self.get(p).is_some_and(|f| matches!(mats.phys(f.material).kind, Kind::Static | Kind::Powder))
            })
        };
        // Trunks: runs of rooted columns (from, to).
        let mut trunks: Vec<(i32, i32)> = Vec::new();
        let mut run: Option<i32> = None;
        for x in cut.x - LOOK..=cut.x + LOOK + 1 {
            match (rooted(x) && x <= cut.x + LOOK, run) {
                (true, None) => run = Some(x),
                (false, Some(from)) => {
                    trunks.push((from, x - 1));
                    run = None;
                }
                _ => {}
            }
        }
        let mid = |t: &(i32, i32)| (t.0 + t.1) / 2;
        let ours = *trunks.iter().min_by_key(|t| (mid(t) - cut.x).abs())?;
        let m = mid(&ours);
        let left = trunks.iter().map(mid).filter(|&t| t < m).max().map_or(i32::MIN, |t| (t + m) / 2);
        let right = trunks.iter().map(mid).filter(|&t| t > m).min().map_or(i32::MAX, |t| (t + m) / 2);
        Some((left, right, ours))
    }

    /// Is the trunk cut through at this block's height (a block in the
    /// trunk: over its stump), as far as an axe reaches: wood above it, and none left in its rows (within the tree's
    /// share, near the cut) but what's behind solid ground (a trunk on a
    /// slope, buried on its high side)? Then the bottom of the cut (it
    /// snaps there).
    fn severed(&self, block: CellPos, lo: i32, hi: i32, trunk: (i32, i32)) -> Option<i32> {
        const NEAR: i32 = 40;
        // (In the trunk, its stump's width: not a branch out in the crown.)
        if block.x * BLOCK + BLOCK < trunk.0 - BLOCK || block.x * BLOCK > trunk.1 + BLOCK {
            return None;
        }
        let mats = &self.materials;
        let tree = |p: CellPos| self.get_bg(p).is_some_and(|b| mats.phys(b.material).grows && mats.phys(b.material).kind != Kind::Plant);
        let open = |p: CellPos| self.get(p).is_some_and(|f| f.is_air() || mats.phys(f.material).kind == Kind::Plant);
        let (x0, y0) = (block.x * BLOCK, block.y * BLOCK);
        let xs = (x0 - NEAR).max(lo)..=(x0 + BLOCK + NEAR).min(hi);
        let above = xs.clone().any(|x| (y0 + BLOCK..y0 + BLOCK * 3).any(|y| tree(CellPos::new(x, y))));
        let reachable_left = xs.clone().any(|x| (y0..y0 + BLOCK).any(|y| tree(CellPos::new(x, y)) && open(CellPos::new(x, y))));
        (above && !reachable_left).then_some(y0)
    }

    /// A background piece that lost its hold falls. A big one (a felled tree,
    /// a branch) comes away whole as a rigid body. A small one drops into the
    /// playfield: wood and the like as loose rubble (still burning if it
    /// was), leaves as a flurry that drifts down and is gone.
    /// Returns the cells it took out of the background.
    fn drop_background(&mut self, piece: &[CellPos]) -> Vec<CellPos> {
        let mats = self.materials.clone();
        let mut rng = self.rng_for(0xFA11, piece[0]);
        let is_plant = |b: Cell| mats.phys(b.material).kind == Kind::Plant;
        let solid = piece.iter().filter(|&&p| self.get_bg(p).is_some_and(|b| !is_plant(b))).count();
        if solid >= BODY_MIN_CELLS {
            // Its own crown comes with it: the leaves nearer its wood than any
            // other (a shared canopy splits down the middle).
            let (taken, orphans) = self.split_crown(piece);
            let mut cells: Vec<(CellPos, Cell)> = taken.iter().filter_map(|&p| self.get_bg(p).map(|b| (p, b))).collect();
            // Hash order isn't stable across machines; the body must be.
            cells.sort_by_key(|(p, _)| (p.y, p.x));
            for &(p, _) in &cells {
                self.set_bg(p, Cell::AIR);
            }
            self.fill_behind(&cells);
            self.look_beside(cells.iter().map(|&(p, _)| p));
            // A tree an axe felled: it tips, then cracks up from the cut
            // into logs (`crack`), its crown bursting; anything else
            // (a wall that came away) topples whole, as ever.
            // (Felled by an axe (`felling`), not burnt through, blown or dug
            // out from under; and not burning.)
            let woody = self.felling.is_some()
                && cells.iter().filter(|(_, c)| mats.def(c.material).loot == Loot::Wood).count() * 2 > solid
                && !cells.iter().any(|(_, c)| c.flags & flags::BURNING != 0);
            // One that comes down whole does so in its stem and its
            // larger limbs, each joined at its neck (`bodies::parts`): a
            // limb bends where it lands, and springs back or snaps.
            let parts = if woody { Vec::new() } else { crate::bodies::parts(&cells, &mats) };
            let whole = Body::new(self.next_body, &cells, &mats);
            let mut body = if parts.len() > 1 { Body::new(self.next_body, &parts[0].cells, &mats) } else { Body::new(self.next_body, &cells, &mats) };
            self.next_body = self.next_body.wrapping_add(1);
            // A tree standing on its cut balances forever; nudge it over the
            // side its weight is on (either way if it's centred).
            let low = cells.iter().map(|(p, _)| p.y).min().unwrap_or(0);
            let base: Vec<i32> = cells.iter().filter(|(p, _)| p.y <= low + 1).map(|(p, _)| p.x).collect();
            let base_x = base.iter().sum::<i32>() as f32 / base.len().max(1) as f32 + 0.5;
            let lean = whole.pos[0] - base_x;
            let side = if lean.abs() > 0.5 { lean.signum() } else if rng.coin() { 1.0 } else { -1.0 };
            if woody {
                let band = ((body.rows() + LOG_BANDS - 1) / LOG_BANDS).max(LOG_BAND_LEAST);
                body.crack = Some(Crack { next: 0, band, tile: (band * 3 / 2).max(LOG_TILE_LEAST) });
            }
            // (Dropped on its stump it would stand there, square on the cut,
            // if it were only nudged: over the edge of it, by its height
            // and how broad its foot is.)
            let foot = (base.iter().max().unwrap_or(&0) - base.iter().min().unwrap_or(&0)) as f32 / 2.0 + 1.0;
            let spin = -side * if woody { TIP_SPIN } else { whole.tip_spin(low as f32, foot) };
            // (All of it turning as one about its centre of mass.)
            let turning = |b: &mut Body| {
                b.omega = spin;
                b.vel = [-spin * (b.pos[1] - whole.pos[1]), spin * (b.pos[0] - whole.pos[0])];
            };
            turning(&mut body);
            // It pivots on its stump but passes through other trees.
            let half = (base.iter().max().unwrap_or(&0) - base.iter().min().unwrap_or(&0)) / 2 + 6;
            body.hinge = Some((CellPos::new(base_x.floor() as i32, low), half));
            body.limbs = true;
            let first = self.bodies.len();
            self.bodies.push(body);
            for part in parts.iter().skip(1) {
                let mut limb = Body::new(self.next_body, &part.cells, &mats);
                self.next_body = self.next_body.wrapping_add(1);
                limb.join(&self.bodies[first + part.parent], part.at, part.wide);
                turning(&mut limb);
                limb.limbs = true;
                limb.rests_on_front = true;
                self.bodies.push(limb);
            }
            let mut removed: Vec<CellPos> = cells.into_iter().map(|(p, _)| p).collect();
            // Leaves no wood holds any more: a flurry.
            if !orphans.is_empty() {
                self.drop_background(&orphans);
                removed.extend(orphans);
            }
            return removed;
        }
        let mut gone: Vec<(CellPos, Cell)> = Vec::new();
        for &p in piece {
            let Some(b) = self.get_bg(p) else { continue };
            self.set_bg(p, Cell::AIR);
            gone.push((p, b));
            let open = self.get(p).is_some_and(|f| {
                f.is_air() || matches!(mats.phys(f.material).kind, Kind::Gas | Kind::Fire | Kind::Plant)
            });
            if !open {
                continue;
            }
            let ph = mats.phys(b.material);
            if ph.kind == Kind::Plant {
                if rng.chance(90) {
                    let vx = (rng.next_u8() as f32 / 255.0 - 0.5) * 0.9;
                    let mut leaf = Particle::new(center_of(p), [vx, 0.0], b, 60 + rng.next_u8() as u16 / 2, Landing::Vanish);
                    leaf.gravity = 0.15;
                    self.particles.push(leaf);
                }
            } else {
                let mut c = b;
                if ph.kind == Kind::Static {
                    c.flags |= flags::LOOSE;
                }
                self.set(p, c);
            }
        }
        self.fill_behind(&gone);
        self.look_beside(gone.iter().map(|&(p, _)| p));
        piece.to_vec()
    }

    /// Playfield solids that come away (`piece`) held up what grew behind
    /// them (leaves a fallen bough lay across, their own twig burnt): that
    /// is looked over in its turn.
    fn look_behind(&mut self, piece: &[CellPos]) {
        let mut behind: Vec<CellPos> = piece.iter().filter(|&&p| self.get_bg(p).is_some_and(|b| !b.is_air())).map(|p| CellPos::new(p.x >> FRAGMENT_TILE_BITS, p.y >> FRAGMENT_TILE_BITS)).collect();
        behind.sort();
        behind.dedup();
        self.pending_bg_tiles.extend(behind);
    }

    /// Leaves left beside what just came out of the background (`gone`)
    /// may have hung on it alone: another tree's, their own wood burnt
    /// long since (any wood holds leaves), or a tuft past the reach of the
    /// look that dropped a twig. Looked over in their turn.
    fn look_beside(&mut self, gone: impl Iterator<Item = CellPos>) {
        let mats = self.materials.clone();
        let mut beside: FxHashSet<CellPos> = FxHashSet::default();
        for p in gone {
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let q = p.offset(dx, dy);
                if self.get_bg(q).is_some_and(|b| !b.is_air() && mats.phys(b.material).kind == Kind::Plant) {
                    beside.insert(CellPos::new(q.x >> FRAGMENT_TILE_BITS, q.y >> FRAGMENT_TILE_BITS));
                }
            }
        }
        let mut beside: Vec<CellPos> = beside.into_iter().collect();
        beside.sort();
        self.pending_bg_tiles.extend(beside);
    }

    /// Who knows what stands behind a tree that comes away (`Behind`).
    pub fn set_behind(&mut self, behind: Option<Behind>) {
        self.behind = behind;
    }

    pub fn has_behind(&self) -> bool {
        self.behind.is_some()
    }

    /// A tree's cells just left the background (`gone`, as they were): the
    /// trees it stood in front of show whole where it was (`Behind`). Only
    /// what joins on to a tree still standing there: each cell through its
    /// own tree's cells to one in the world (a neighbour felled or burnt
    /// long ago isn't drawn back in pieces).
    fn fill_behind(&mut self, gone: &[(CellPos, Cell)]) {
        let want = self.hidden_behind(gone);
        self.fill_joined(want);
    }

    /// What the trees behind have where `gone` left (`Behind`), by cell.
    fn hidden_behind(&mut self, gone: &[(CellPos, Cell)]) -> FxHashMap<CellPos, Cell> {
        let Some(behind) = self.behind.clone() else { return FxHashMap::default() };
        let asked: Vec<(CellPos, u16)> = gone
            .iter()
            .map(|&(p, c)| (p, crate::cell::marks::tree(c)))
            .filter(|&(_, t)| t != 0)
            .map(|(p, t)| (p, 1u16 << t | self.left.get(&p).copied().unwrap_or(0)))
            .collect();
        if asked.is_empty() {
            return FxHashMap::default();
        }
        let want: FxHashMap<CellPos, Cell> = behind(&asked).into_iter().filter(|(_, c)| crate::cell::marks::tree(*c) != 0).collect();
        // (Only where trees cross is there anyone to keep out.)
        for &(p, left) in &asked {
            if want.contains_key(&p) {
                self.left.insert(p, left);
            }
        }
        want
    }

    /// Hidden cells (`hidden_behind`) into the background where it's empty,
    /// those that join on to their tree standing in the world (through each
    /// other). Returns the ones that don't.
    fn fill_joined(&mut self, want: FxHashMap<CellPos, Cell>) -> Vec<(CellPos, Cell)> {
        if want.is_empty() {
            return Vec::new();
        }
        const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
        let mut keys: Vec<CellPos> = want.keys().copied().collect();
        keys.sort_by_key(|p| (p.y, p.x));
        let mut joined: FxHashSet<CellPos> = FxHashSet::default();
        let mut frontier: Vec<CellPos> = Vec::new();
        for &p in &keys {
            let tag = crate::cell::marks::tree(want[&p]);
            let stands = N4.iter().any(|&(dx, dy)| {
                let q = p.offset(dx, dy);
                !want.contains_key(&q) && self.get_bg(q).is_some_and(|b| !b.is_air() && crate::cell::marks::tree(b) == tag)
            });
            if stands && self.get_bg(p).is_some_and(|b| b.is_air()) {
                joined.insert(p);
                frontier.push(p);
            }
        }
        while let Some(p) = frontier.pop() {
            let tag = crate::cell::marks::tree(want[&p]);
            for (dx, dy) in N4 {
                let q = p.offset(dx, dy);
                if want.get(&q).is_some_and(|c| crate::cell::marks::tree(*c) == tag) && self.get_bg(q).is_some_and(|b| b.is_air()) && joined.insert(q) {
                    frontier.push(q);
                }
            }
        }
        let mut apart = Vec::new();
        for p in keys {
            if joined.contains(&p) {
                self.set_bg(p, want[&p]);
                self.filled.push(p);
            } else {
                apart.push((p, want[&p]));
            }
        }
        apart
    }

    /// A tree's cells burnt away (`gone`, as they were): the wood the trees
    /// behind have there shows at once (a limb that ran behind a burning
    /// trunk holds), their leaves when the fire about is out
    /// (`show_hidden`): shown at once they'd be the fire's next meal, every
    /// crown in a wood burning once for each tree behind it.
    fn fill_behind_burnt(&mut self, gone: &[(CellPos, Cell)]) {
        let want = self.hidden_behind(gone);
        if want.is_empty() {
            return;
        }
        let mats = self.materials.clone();
        let (leaves, wood): (FxHashMap<CellPos, Cell>, FxHashMap<CellPos, Cell>) = want.into_iter().partition(|(_, c)| mats.phys(c.material).kind == Kind::Plant);
        self.fill_joined(wood);
        self.filled.clear();
        let due = self.tick + HIDDEN_WAIT;
        for (p, c) in leaves {
            let tile = CellPos::new(p.x >> FRAGMENT_TILE_BITS, p.y >> FRAGMENT_TILE_BITS);
            let e = self.hidden.entry(tile).or_insert_with(|| (due, 0, Vec::new()));
            e.0 = due;
            e.2.push((p, c));
            self.hidden_at.insert(p);
        }
    }

    /// Leaves hidden behind what burnt (`fill_behind_burnt`) show where the
    /// fire's out: nothing burning in their tile or just about it.
    fn show_hidden(&mut self) {
        if self.hidden.is_empty() || !self.tick.is_multiple_of(16) {
            return;
        }
        let now = self.tick;
        let mut ready: Vec<CellPos> = self.hidden.iter().filter(|&(_, &(at, ..))| at <= now).map(|(&t, _)| t).collect();
        ready.sort();
        ready.truncate(MAX_HIDDEN_CHECKS);
        let size = 1 << FRAGMENT_TILE_BITS;
        let mut want: FxHashMap<CellPos, Cell> = FxHashMap::default();
        let mut tried: FxHashMap<CellPos, u8> = FxHashMap::default();
        for t in ready {
            let (x0, y0) = (t.x << FRAGMENT_TILE_BITS, t.y << FRAGMENT_TILE_BITS);
            let alight = (y0 - HIDDEN_CLEAR..y0 + size + HIDDEN_CLEAR)
                .any(|y| (x0 - HIDDEN_CLEAR..x0 + size + HIDDEN_CLEAR).any(|x| self.get_bg(CellPos::new(x, y)).is_some_and(|b| b.flags & flags::BURNING != 0)));
            if alight {
                self.hidden.get_mut(&t).unwrap().0 = now + HIDDEN_WAIT;
                continue;
            }
            let (_, tries, cells) = self.hidden.remove(&t).unwrap();
            tried.insert(t, tries);
            for (p, _) in &cells {
                self.hidden_at.remove(p);
            }
            want.extend(cells);
        }
        // (What joins on to nothing yet, its tree's nearer leaves still to
        // show from the next tile: a few more tries.)
        for (p, c) in self.fill_joined(want) {
            let tile = CellPos::new(p.x >> FRAGMENT_TILE_BITS, p.y >> FRAGMENT_TILE_BITS);
            let tries = tried.get(&tile).copied().unwrap_or(0) + 1;
            if tries <= HIDDEN_TRIES {
                self.hidden.entry(tile).or_insert_with(|| (now + HIDDEN_WAIT, tries, Vec::new())).2.push((p, c));
                self.hidden_at.insert(p);
            } else {
                // (Given up on: what it held meanwhile is looked over.)
                self.pending_bg_tiles.push(tile);
            }
        }
        // (What they joined on to may hold nothing itself, a tuft whose
        // twig burnt: looked over as anything that lost its hold.)
        let filled = std::mem::take(&mut self.filled);
        self.pending_bg_tiles.extend(filled.iter().map(|p| CellPos::new(p.x >> FRAGMENT_TILE_BITS, p.y >> FRAGMENT_TILE_BITS)));
    }

    // ---- time -------------------------------------------------------------

    /// Apply queued edits and pending explosions, then advance one tick.
    pub fn step(&mut self) -> StepStats {
        let mut clock = std::time::Instant::now();
        let mut lap = || {
            let now = std::time::Instant::now();
            let d = now - clock;
            clock = now;
            d
        };
        for edit in std::mem::take(&mut self.edits) {
            self.apply_edit(&edit);
        }
        self.detonate_pending();
        let detonated = std::mem::take(&mut self.blasts);
        let edits = lap();
        self.tick += 1;
        let wind = self.wind();
        let mut stats = step_chunks(&mut self.chunks, &self.materials, self.seed, self.tick, self.climate, wind, self.wrap);
        // (The chunks are stepped where they're stored: what they made, as
        // the copy nearest the focus.)
        if self.wrap.is_some() {
            let near = |p: &mut CellPos| p.x = self.near(p.x);
            stats.explosions.iter_mut().for_each(|(p, _)| near(p));
            stats.flashed.iter_mut().for_each(|(p, _)| near(p));
            stats.broken.iter_mut().chain(&mut stats.broken_bg).for_each(near);
            stats.gone_bg.iter_mut().for_each(|(p, _)| near(p));
            stats.particles.iter_mut().for_each(|p| p.pos[0] = self.near_f(p.pos[0]));
        }
        let cells = lap();
        stats.detonated = detonated;
        let mut flashed = std::mem::take(&mut self.flashes);
        flashed.append(&mut stats.flashed);
        stats.flashed = flashed;
        self.pending_explosions.extend(stats.explosions.iter().copied());
        self.check_broken(&stats.broken, Layer::Front);
        self.fronts_kept = true;
        // A tree burnt away in front of another: that one shows, before
        // what's left is looked over.
        if !stats.gone_bg.is_empty() {
            self.fill_behind_burnt(&stats.gone_bg);
        }
        self.show_hidden();
        self.check_broken(&stats.broken_bg, Layer::Back);
        self.check_scorched(&stats.broken_bg, &stats.scorched_bg);
        self.fronts_kept = false;
        self.fronts.clear();
        let broken = lap();
        self.particles.extend(stats.particles.iter().copied());
        let mut flying = std::mem::take(&mut self.particles);
        // Flight reads the world (in parallel); what they did is applied
        // after, in order.
        let effects = particles::fly(&mut flying, &ParticleView { world: self, wind });
        particles::apply(&effects, &mut ParticleCtx { world: self });
        flying.append(&mut self.particles); // anything emitted while landing
        self.particles = flying;
        let particles = lap();
        self.step_bodies();
        let bodies = lap();
        self.step_weather(wind, &stats.vapour);
        // (Rain and snow fallen out under the view, gone: they'd land
        // unseen, and keep the sky's share from what's seen.)
        if let Some((_, bottom)) = self.view {
            let under = (bottom - RAIN_UNDER_VIEW) as f32;
            self.particles.retain(|p| !(matches!(p.landing, Landing::Rain | Landing::Snow) && p.pos[1] < under));
        }
        self.gather();
        stats.lightning = std::mem::take(&mut self.strikes);
        stats.zaps = std::mem::take(&mut self.zaps);
        stats.phases = [edits, cells, broken, particles, bodies, lap()];
        stats
    }

    /// Clouds drift and rain; vapour from below feeds them. Drops and flakes
    /// start over loaded ground only (elsewhere nobody would see them).
    fn step_weather(&mut self, wind: f32, vapour: &[i32]) {
        let Some(weather) = &mut self.weather else { return };
        for &x in vapour {
            weather.feed(x, VAPOUR_MOISTURE);
        }
        let out = weather.step(self.tick, wind);
        let top = weather.ceiling();
        if out.is_empty() {
            return;
        }
        let (water, snow) = (self.materials.id("water"), self.materials.id("snow"));
        let mut rng = self.rng_for(0x5A1F, CellPos::new(0, 0));
        // Rain and snow come in from above, not out of a cloud in the world
        // (its band could sit inside a mountain): drops start just over what
        // the players see (or the top of what's loaded under the sky's
        // ceiling, if that's lower), where their column's open to the sky
        // above (under a roof, or underground, none).
        let start = self.view.map_or(top - 1, |(v, _)| (v + RAIN_OVER_VIEW).min(top - 1));
        let weather = self.weather.as_ref().unwrap();
        let out: Vec<_> = out
            .into_iter()
            .filter_map(|mut p| {
                p.x = self.near(p.x);
                p.y = self.top_loaded_far(p.x, start)?;
                // One weather sample spans six cells. A hole at its left
                // edge must not open the whole span to precipitation.
                let open: [bool; weather::TEXEL as usize] = std::array::from_fn(|dx| {
                    self.open_to_rain(CellPos::new(p.x + dx as i32, p.y), weather)
                });
                open.contains(&true).then_some((p, open))
            })
            .collect();
        let mut bolts = Vec::new();
        for (p, open) in &out {
            // Severe storms throw lightning now and then (rain, however
            // hard, short of that: none).
            if p.severe && rng.next_u32().is_multiple_of(LIGHTNING_ONE_IN) {
                let dx = rng.next_u8() % weather::TEXEL as u8;
                if open[dx as usize] {
                    bolts.push((p.x + dx as i32, p.y));
                }
            }
        }
        for (x, y) in bolts {
            self.lightning(x, y);
        }
        // Reserve room for a full column in flight. Spending the entire
        // budget on the first few ticks creates a dense horizontal sheet
        // followed by empty sky until that sheet lands. Slow flakes need
        // more time than rain. Spread the remaining capacity over several
        // ticks too, in case debris or a moving camera changes the estimate.
        let mut flights = Vec::with_capacity(out.len());
        let mut load = 0.;
        for (p, open) in out {
            // Snow or rain: whatever it would be when it lands. (The cloud
            // itself is nearly always below freezing.)
            let ground = match self.grounds.get(&self.canon(p.x)) {
                Some(&(g, at)) if g < p.y && self.tick < at + GROUND_STALE => g,
                _ => {
                    let g = self.ground_below(p.x, p.y);
                    self.grounds.insert(self.canon(p.x), (g, self.tick));
                    g
                }
            };
            let frozen = self.climate.ambient(p.x, ground) <= 0;
            let Some(id) = (if frozen { snow } else { water }) else { continue };
            let floor = self.view.map_or(ground, |(_, bottom)| ground.max(bottom - RAIN_UNDER_VIEW));
            let fall = (p.y - floor).max(1) as f32;
            let ticks = if frozen { fall / 0.65 } else { fall / 2.55 };
            // Use the cloud's full output until its projected load
            // reaches the budget. In particular, a small local shower
            // must still be able to quench a fire quickly.
            let rate = p.amount * DROPS_PER_MOISTURE;
            load += rate * ticks.max(1.);
            flights.push((p, open, frozen, id, rate));
        }
        let budget = RAIN_BUDGET as f32;
        let room = (budget - self.particles.len() as f32).max(0.);
        let share = (0.84 * budget / load.max(1.)).min(1.).min(room / (budget * 0.16));
        for (p, open, frozen, id, rate) in flights {
            let n = stochastic_round(rate * share, &mut rng);
            // (It comes in at a slant: with the wind, a little even in a
            // still one, more in a storm.)
            let storm = (p.amount / weather::STORM_RAIN).min(1.5);
            let lean = (if wind.abs() < 0.05 { RAIN_LEAN } else { RAIN_LEAN * wind.signum() } + wind * 1.1) * (1.0 + 0.6 * storm);
            for _ in 0..n {
                let x = p.x as f32 + rng.next_u8() as f32 / 256.0 * weather::TEXEL as f32;
                let y = p.y as f32 - rng.next_u8() as f32 / 256.0 * 24.0;
                // The vertical jitter can cross a thin roof just above the
                // screen. Check the entire strip down to the actual drop.
                let at = CellPos::from_world(x, y);
                if open.get((at.x - p.x) as usize) != Some(&true)
                    || self.get(at).is_none_or(|c| !c.is_air())
                    || !self.under_sky(at, p.y - at.y)
                {
                    continue;
                }
                let cell = self.materials.spawn(id, &mut rng);
                // A little spread in both terminal speed and slant
                // breaks up the leading edge and the sides of a shower.
                let pace = 0.79 + 0.42 * rng.next_u8() as f32 / 255.;
                let drift = rng.next_u8() as f32 / 255. - 0.5;
                let particle = if frozen {
                    Particle { gravity: 0.03 * pace, ..Particle::new([x, y], [drift * 0.65 + lean * 0.35, -0.45 * pace], cell, particles::SNOW_LIFE, Landing::Snow) }
                } else {
                    let slant = lean * pace + drift * 0.38;
                    Particle { gravity: particles::RAIN_GRAVITY * pace, ..Particle::new([x, y], [slant, -2.25 * pace], cell, particles::RAIN_LIFE, Landing::Rain) }
                };
                self.particles.push(particle);
            }
        }
    }

    /// Wand lightning (`WorldEdit::Zap`): the sky's lightning, smaller. A
    /// jagged walk from `from` toward `to` (each step onward, and a step
    /// aside now and then, pulled back to the line), stopped by the first
    /// solid, liquid or plant cell; what burns along it catches, some air
    /// cells flare, embers fly; where it lands it bursts, heats and lights.
    /// Returns where it ended (a spell carries on from there).
    pub fn zap(&mut self, from: CellPos, to: CellPos) -> CellPos {
        let mats = self.materials.clone();
        let mut rng = self.rng_for(0x2A9, to);
        let (dx, dy) = ((to.x - from.x) as f32, (to.y - from.y) as f32);
        let len = (dx * dx + dy * dy).sqrt().max(1.0);
        let (ux, uy) = (dx / len, dy / len);
        let open = |c: Cell| c.is_air() || matches!(mats.phys(c.material).kind, Kind::Gas | Kind::Fire);
        let mut channel = Vec::new();
        let (mut t, mut off) = (0.0f32, 0.0f32);
        let mut end = from;
        while t < len {
            t += 1.0;
            // Wander sideways, pulled back toward the line, and gathered in
            // at both ends: out of the wand, onto what it's aimed at.
            off += (rng.next_u8() as f32 / 255.0 - 0.5) * 2.4 - off * 0.12;
            let side = off * (t / 9.0).min(1.0) * ((len - t) / 18.0).clamp(0.0, 1.0);
            let p = CellPos::new((from.x as f32 + ux * t - uy * side).round() as i32, (from.y as f32 + uy * t + ux * side).round() as i32);
            let Some(c) = self.get(p) else { break };
            end = p;
            if !open(c) {
                break;
            }
            channel.push(p);
        }
        // Two forks off it, through open air only (a fork stops at what it
        // meets): part of the bolt, burning what they pass like it.
        let mut path = channel.clone();
        path.push(end);
        for _ in 0..2 {
            let Some(&start) = channel.get(rng.next_u32() as usize % channel.len().max(1)) else { break };
            let a = (rng.next_u8() as f32 / 255.0 - 0.5) * 1.6;
            let (fx, fy) = (ux * a.cos() - uy * a.sin(), ux * a.sin() + uy * a.cos());
            let mut off = 0.0f32;
            for k in 1..(len / 5.0) as i32 + 3 {
                off += (rng.next_u8() as f32 / 255.0 - 0.5) * 3.3 - off * 0.1;
                let p = CellPos::new((start.x as f32 + fx * k as f32 - fy * off).round() as i32, (start.y as f32 + fy * k as f32 + fx * off).round() as i32);
                if !self.get(p).is_some_and(open) {
                    break;
                }
                channel.push(p);
                path.push(p);
            }
        }
        let fire = mats.fire();
        for (i, &p) in channel.iter().enumerate() {
            if let Some(mut b) = self.get_bg(p)
                && mats.phys(b.material).flammability > 0
            {
                if b.flags & flags::BURNING == 0 {
                    b.flags |= flags::BURNING;
                    b.life = mats.phys(b.material).burn_time;
                }
                b.heat = ZAP_HEAT;
                self.set_bg(p, b);
            }
            // (Not in the first cells out of the wand: that's the caster's hand.)
            if i >= ZAP_CLEAR && fire != MaterialId::AIR && self.get(p).is_some_and(|c| c.is_air()) && rng.chance(35) {
                let flame = mats.spawn(fire, &mut rng);
                self.set(p, flame);
            }
            if i % 13 == 6 && fire != MaterialId::AIR {
                let spark = mats.spawn(fire, &mut rng);
                let vel = [(rng.next_u8() as f32 / 255.0 - 0.5) * 1.8, 0.3 + rng.next_u8() as f32 / 255.0 * 0.9];
                self.particles.push(Particle { gravity: 0.1, ..Particle::new(center_of(p), vel, spark, 20 + rng.next_u8() as u16 / 8, Landing::Ember) });
            }
        }
        // (Traced before its burst blows the water at its end away.)
        let charged = self.charge(end);
        self.apply_edit(&WorldEdit::Explode { center: end, radius: 3, power: ZAP_BLAST });
        self.apply_edit(&WorldEdit::Heat { center: end, radius: 6, amount: ZAP_HEAT });
        self.apply_edit(&WorldEdit::Ignite { center: end, radius: 3 });
        self.zaps.push(Zap { from, to: end, path, charged });
        end
    }

    /// A spark: a zap's jagged, forking path from `from` toward `to`
    /// through open air (stopping at what it meets), and what it charges
    /// where it ends (a pool it lands in, all of it connected); but none of
    /// a zap's fire, heat or burst, and nothing changed. What's hurt is the
    /// caller's to say (storm boots: not their wearer).
    pub fn spark(&self, from: CellPos, to: CellPos) -> Zap {
        let mats = &self.materials;
        let mut rng = self.rng_for(0x59A2, to);
        let (dx, dy) = ((to.x - from.x) as f32, (to.y - from.y) as f32);
        let len = (dx * dx + dy * dy).sqrt().max(1.0);
        let (ux, uy) = (dx / len, dy / len);
        let open = |c: Cell| c.is_air() || matches!(mats.phys(c.material).kind, Kind::Gas | Kind::Fire);
        let (mut channel, mut t, mut off, mut end) = (Vec::new(), 0.0f32, 0.0f32, from);
        while t < len {
            t += 1.0;
            off += (rng.next_u8() as f32 / 255.0 - 0.5) * 2.6 - off * 0.14;
            let side = off * (t / 6.0).min(1.0) * ((len - t) / 10.0).clamp(0.0, 1.0);
            let p = CellPos::new((from.x as f32 + ux * t - uy * side).round() as i32, (from.y as f32 + uy * t + ux * side).round() as i32);
            let Some(c) = self.get(p) else { break };
            end = p;
            if !open(c) {
                break;
            }
            channel.push(p);
        }
        let mut path = channel.clone();
        path.push(end);
        // (A fork off it, through open air only.)
        if let Some(&start) = channel.get(channel.len() / 3 + rng.next_u32() as usize % (channel.len() / 2).max(1)) {
            let a = (rng.next_u8() as f32 / 255.0 - 0.5) * 1.8;
            let (fx, fy) = (ux * a.cos() - uy * a.sin(), ux * a.sin() + uy * a.cos());
            let mut off = 0.0f32;
            for k in 1..(len / 4.0) as i32 + 2 {
                off += (rng.next_u8() as f32 / 255.0 - 0.5) * 3.0 - off * 0.1;
                let p = CellPos::new((start.x as f32 + fx * k as f32 - fy * off).round() as i32, (start.y as f32 + fy * k as f32 + fx * off).round() as i32);
                if !self.get(p).is_some_and(open) {
                    break;
                }
                path.push(p);
            }
        }
        let charged = self.charge(end);
        Zap { from, to: end, path, charged }
    }

    /// The cells a charge at `at` spreads through: everything that carries
    /// electricity (`charges`) connected to it or to a cell within 2 of it, up to
    /// `MAX_CHARGED` cells (a lake conducts as far as that reaches).
    fn charge(&self, at: CellPos) -> Vec<CellPos> {
        let mats = &self.materials;
        let carries = |p: CellPos| self.get(p).is_some_and(|c| mats.phys(c.material).charges);
        let mut seen = FxHashSet::default();
        // (Seeded from what its burst reaches: striking a pool's rim
        // charges the pool.)
        let mut todo: Vec<CellPos> = (-3..=3).flat_map(|dy| (-3..=3).map(move |dx| at.offset(dx, dy))).filter(|&p| carries(p)).collect();
        seen.extend(todo.iter().copied());
        let mut out = Vec::new();
        while let Some(p) = todo.pop() {
            out.push(p);
            if out.len() >= MAX_CHARGED {
                break;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let n = p.offset(dx, dy);
                if carries(n) && seen.insert(n) {
                    todo.push(n);
                }
            }
        }
        out
    }

    /// Take a cell out of the playfield (a spell lifting it): it's gone from
    /// the world and the caller holds it. After taking solids, call
    /// `loosen_fragments` so what they held up falls.
    pub fn pluck(&mut self, p: CellPos) -> Option<Cell> {
        let c = self.get(p)?;
        if c.is_air() {
            return None;
        }
        self.set(p, Cell::AIR);
        Some(c)
    }

    /// Lightning down column `x`: strikes the first solid, liquid, plant or
    /// background (a tree) below the cloud base (or `from_y`), sets it alight
    /// and scorches it.
    fn lightning(&mut self, x: i32, from_y: i32) {
        // From above (the sky's, not a cloud's in the world): the bolt is
        // drawn from `from_y`, the strike traced from what's loaded.
        let top = from_y;
        let Some(start) = self.top_loaded(x, top) else { return };
        let mats = self.materials.clone();
        let mut y = start;
        let hit = loop {
            let p = CellPos::new(x, y);
            let Some(f) = self.get(p) else { return };
            let solid = !f.is_air() && !matches!(mats.phys(f.material).kind, Kind::Gas | Kind::Fire);
            if solid || self.get_bg(p).is_some_and(|b| !b.is_air()) {
                break p;
            }
            y -= 1;
            if top - y > 3_000 {
                return;
            }
        };
        let open = |c: Cell| c.is_air() || matches!(mats.phys(c.material).kind, Kind::Gas | Kind::Fire);
        // A tree doesn't stop it at the first leaf: it runs down through the
        // wood (the wettest path) to the ground.
        let mut channel = vec![hit];
        let mut earth = hit;
        if self.get(hit).is_some_and(open) {
            let (mut cx, mut cy) = (hit.x, hit.y);
            while hit.y - cy < LIGHTNING_CHANNEL {
                let Some(below) = self.get(CellPos::new(cx, cy - 1)) else { break };
                if !open(below) {
                    earth = CellPos::new(cx, cy - 1);
                    break;
                }
                let wood = |dx: i32| self.get_bg(CellPos::new(cx + dx, cy - 1)).is_some_and(|b| mats.phys(b.material).kind == Kind::Static);
                cx += [0, -1, 1, -2, 2].into_iter().find(|&dx| wood(dx)).unwrap_or(0);
                cy -= 1;
                channel.push(CellPos::new(cx, cy));
            }
        }
        // Everything flammable along its path flashes alight at full heat,
        // spitting flames and embers.
        let mut rng = self.rng_for(0x1165, hit);
        let fire = mats.fire();
        for (i, &p) in channel.iter().enumerate() {
            for q in disc(p, 2) {
                if let Some(mut b) = self.get_bg(q)
                    && self.get(q).is_some_and(open)
                    && mats.phys(b.material).flammability > 0
                {
                    if b.flags & flags::BURNING == 0 {
                        b.flags |= flags::BURNING;
                        b.life = mats.phys(b.material).burn_time;
                    }
                    b.heat = LIGHTNING_HEAT;
                    self.set_bg(q, b);
                }
            }
            if fire != MaterialId::AIR && self.get(p).is_some_and(|c| c.is_air()) && rng.chance(90) {
                let flame = mats.spawn(fire, &mut rng);
                self.set(p, flame);
            }
            if let Some(b) = self.get_bg(p)
                && !b.is_air()
                && i % 4 == 0
            {
                let side = if rng.next_u8() < 128 { -1.0 } else { 1.0 };
                let vel = [side * (0.45 + rng.next_u8() as f32 / 255.0 * 1.05), 0.6 + rng.next_u8() as f32 / 255.0 * 1.2];
                let life = 50 + rng.next_u8() as u16 / 2;
                self.particles.push(Particle { gravity: 0.06, ..Particle::new(center_of(p), vel, b, life, Landing::Ember) });
            }
        }
        // Into water (or anything that carries it) it charges all of it
        // that's connected. (Traced before the burst blows the water away.)
        let charged = match self.charge(hit) {
            c if c.is_empty() => self.charge(earth),
            c => c,
        };
        // Where it strikes it bursts (a shredded crown, a small crater),
        // setting what's around alight; where it earths the ground glows
        // and sand fuses to glass.
        self.apply_edit(&WorldEdit::Explode { center: hit, radius: 6, power: LIGHTNING_BLAST });
        self.apply_edit(&WorldEdit::Heat { center: hit, radius: 12, amount: LIGHTNING_HEAT / 2 });
        self.apply_edit(&WorldEdit::Heat { center: earth, radius: 3, amount: EARTH_HEAT });
        self.apply_edit(&WorldEdit::Ignite { center: earth, radius: 5 });
        self.strikes.push(Strike { x, top, hit, earth, charged });
    }

    /// Height of the first solid (or liquid) cell below `y` in column `x`,
    /// or `y - 300` if there's none that close.
    fn ground_below(&self, x: i32, y: i32) -> i32 {
        let mats = &self.materials;
        (y - 450..y)
            .rev()
            .find(|&yy| {
                self.get(CellPos::new(x, yy))
                    .is_some_and(|c| !c.is_air() && matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder | Kind::Liquid))
            })
            .unwrap_or(y - 450)
    }

    /// The highest loaded cell at or below `y` in column `x`, searching as
    /// far down as it takes (rain and snow start there: the sky's band may
    /// be far above what's loaded).
    fn top_loaded_far(&self, x: i32, y: i32) -> Option<i32> {
        let end = self.key(CellPos::new(x, y).chunk());
        let start = ChunkPos::new(end.x, i32::MIN);
        self.roofs.range(start..=end).rev().find_map(|(pos, _)| {
            self.chunks.contains_key(pos).then(|| y.min(pos.origin().y + CHUNK - 1))
        })
    }

    /// The highest loaded cell at or below `y` in column `x` (searching a
    /// few chunks down), where weather coming from above enters the world.
    fn top_loaded(&self, x: i32, y: i32) -> Option<i32> {
        let mut p = CellPos::new(x, y);
        for _ in 0..16 {
            if self.is_loaded(p.chunk()) {
                return Some(p.y);
            }
            let origin = p.chunk().origin();
            p = CellPos::new(x, origin.y - 1);
        }
        None
    }

    /// A felled tree, tipping, cracks up from its cut: a band of it at a
    /// time breaks off as logs (a puff of chips), the last its crown
    /// bursting into leaves.
    fn crack(&mut self, body: &mut Body, mats: &MaterialTable) {
        let Some(mut crack) = body.crack else { return };
        if body.age < TIP_TICKS || (body.age - TIP_TICKS) % CRACK_TICKS != 0 {
            return;
        }
        let mut rng = self.rng_for(0xC4AC, CellPos::new(body.id as i32, body.age as i32));
        let rows = crack.next..crack.next + crack.band;
        crack.next = rows.end;
        let mut next = self.next_body;
        let logs = body.carve(rows, crack.tile, mats, &mut next);
        self.next_body = next;
        // (Its foot's gone: it pivots on nothing now.)
        body.hinge = None;
        for mut log in logs {
            // Popped off: a little sideways, a little up, turning.
            let side = (rng.next_u8() as f32 / 255.0 - 0.5) * 2.0;
            log.vel = [log.vel[0] + side * LOG_KICK, log.vel[1] + LOG_KICK * 0.6 * (rng.next_u8() as f32 / 255.0)];
            log.omega += side * 0.03;
            // Chips.
            for (p, c) in log.world_cells().filter(|_| rng.chance(CHIP_CHANCE)).collect::<Vec<_>>() {
                let mut chip = c;
                chip.flags = 0;
                let v = [log.vel[0] + (rng.next_u8() as f32 / 255.0 - 0.5) * 1.4, log.vel[1] + rng.next_u8() as f32 / 255.0 * 0.9];
                let mut d = Particle::new(center_of(p), v, chip, 14 + rng.next_u8() as u16 / 12, Landing::Vanish);
                d.gravity = 0.6;
                self.particles.push(d);
            }
            self.bodies.push(log);
        }
        if crack.next >= body.rows() || body.is_empty() {
            // All of it cracked: the crown bursts.
            body.crack = None;
            for (at, leaf, vel) in body.shed(mats) {
                if rng.chance(140) {
                    let out = [at[0] - body.pos[0], at[1] - body.pos[1]];
                    let l = (out[0] * out[0] + out[1] * out[1]).sqrt().max(1.0);
                    let burst = 0.5 + rng.next_u8() as f32 / 255.0 * 0.7;
                    let v = [vel[0] * 0.5 + out[0] / l * burst, vel[1] * 0.3 + out[1] / l * burst * 0.6 + 0.25];
                    let mut p = Particle::new(at, v, leaf, 70 + rng.next_u8() as u16 / 2, Landing::Vanish);
                    p.gravity = 0.12;
                    self.particles.push(p);
                }
            }
        } else {
            body.crack = Some(crack);
        }
    }

    /// Logs come to rest since the last call: where, and what they're
    /// made of (the game makes them loot).
    pub fn take_logged(&mut self) -> Vec<Logged> {
        std::mem::take(&mut self.logged)
    }

    /// A log taken up (the player walked into it): out of the world, what
    /// it was made of. None if it's not a log (or gone).
    pub fn collect_log(&mut self, id: u32) -> Option<Logged> {
        let i = self.bodies.iter().position(|b| b.id == id && b.log)?;
        let body = self.bodies.swap_remove(i);
        Some(Logged { at: body.pos, loot: body.loot(&self.materials) })
    }

    fn step_bodies(&mut self) {
        if self.bodies.is_empty() {
            return;
        }
        let mats = self.materials.clone();
        let mut bodies: Vec<Option<Body>> = std::mem::take(&mut self.bodies).into_iter().map(Some).collect();
        let n = bodies.len();
        let mut evs: Vec<Option<crate::bodies::BodyEvents>> = (0..n).map(|_| None).collect();
        // Limbs joined to what they grew from (`Body::joint`) are stepped
        // with it, all that hang together at once (`step_group`). A joint
        // with nothing to hold any more (its body gone, the wood at the
        // neck snapped or carved away) lets go.
        let index: FxHashMap<u32, usize> = bodies.iter().enumerate().map(|(i, b)| (b.as_ref().unwrap().id, i)).collect();
        for i in 0..n {
            let Some(j) = bodies[i].as_ref().unwrap().neck_of() else { continue };
            let held = index.get(&j.0).is_some_and(|&p| p != i && bodies[p].as_ref().unwrap().holds(j.1, &mats)) && bodies[i].as_ref().unwrap().holds(j.2, &mats);
            if !held {
                bodies[i].as_mut().unwrap().let_go();
            }
        }
        let mut root: Vec<usize> = (0..n).collect();
        for i in 0..n {
            let mut r = i;
            for _ in 0..8 {
                let Some(j) = bodies[r].as_ref().unwrap().neck_of() else { break };
                r = index[&j.0];
            }
            root[i] = r;
        }
        // (The necks on each: its limbs', and its own.)
        let mut necks: FxHashMap<u32, Vec<[f32; 2]>> = FxHashMap::default();
        for b in bodies.iter().flatten() {
            if let Some((parent, at, own)) = b.neck_of() {
                necks.entry(parent).or_default().push(at);
                necks.entry(b.id).or_default().push(own);
            }
        }
        let mut together: Vec<Vec<usize>> = vec![Vec::new(); n];
        for i in 0..n {
            together[root[i]].push(i);
        }
        let mut flying = Vec::with_capacity(bodies.len());
        let mut settled = Vec::new();
        for i in 0..n {
            if evs[i].is_some() {
                continue;
            }
            if together[root[i]].len() > 1 {
                let group = &together[root[i]];
                let mut members: Vec<Body> = group.iter().map(|&k| bodies[k].take().unwrap()).collect();
                let (group_evs, broke) = {
                    let world = &*self;
                    let surface = |p: CellPos, hinge: Option<(CellPos, i32)>| world.body_surface(p, hinge);
                    let mats = &world.materials;
                    let liquid = |p: CellPos| world.get(p).filter(|c| !c.is_air()).map(|c| mats.phys(c.material)).filter(|ph| ph.kind == Kind::Liquid).map(|ph| ph.density as f32);
                    let g = world.climate.gravity_f(members[0].pos[1]);
                    crate::bodies::step_group(&mut members, &surface, &liquid, g)
                };
                // A limb bent past what it bears snapped off: splinters.
                for (k, at) in broke {
                    let limb = &mut members[k];
                    limb.rests_on_front = true;
                    self.snapped += 1;
                    let Some(mut c) = limb.sample(at).or_else(|| limb.world_cells().map(|(_, c)| c).find(|&c| mats.phys(c.material).kind != Kind::Plant)) else { continue };
                    c.flags = 0;
                    let v = limb.velocity_at(at);
                    let mut rng = self.rng_for(0x54A9, CellPos::new(limb.id as i32, limb.age as i32));
                    for _ in 0..8 {
                        let jig = |r: &mut Rng| (r.next_u8() as f32 / 255.0 - 0.5) * 3.0;
                        let p = [at[0] + jig(&mut rng), at[1] + jig(&mut rng)];
                        let v = [v[0] * 0.5 + (rng.next_u8() as f32 / 255.0 - 0.5) * 1.6, v[1] * 0.3 + rng.next_u8() as f32 / 255.0 * 1.1];
                        let mut d = Particle::new(p, v, c, 16 + rng.next_u8() as u16 / 10, Landing::Vanish);
                        d.gravity = 0.6;
                        self.particles.push(d);
                    }
                }
                for ((&k, body), ev) in group.iter().zip(members).zip(group_evs) {
                    bodies[k] = Some(body);
                    evs[k] = Some(ev);
                }
                continue;
            }
            let Some(mut body) = bodies[i].take() else { continue };
            let ev = {
                let world = &*self;
                let hinge = body.hinge;
                let solid = |p: CellPos| world.body_surface(p, hinge);
                let mats = &world.materials;
                let liquid = |p: CellPos| world.get(p).filter(|c| !c.is_air()).map(|c| mats.phys(c.material)).filter(|ph| ph.kind == Kind::Liquid).map(|ph| ph.density as f32);
                body.step(&solid, &liquid, &mut bodies, world.climate.gravity_f(body.pos[1]))
            };
            bodies[i] = Some(body);
            evs[i] = Some(ev);
        }
        for (body, ev) in bodies.into_iter().zip(evs) {
            let (Some(mut body), Some(ev)) = (body, ev) else { continue };
            if ev.shed {
                let mut rng = self.rng_for(0x1EAF, CellPos::new(body.id as i32, 0));
                for (at, leaf, vel) in body.shed(&mats) {
                    if rng.chance(110) {
                        let jitter = |r: &mut Rng| (r.next_u8() as f32 / 255.0 - 0.5) * 0.8;
                        let v = [vel[0] * 0.6 + jitter(&mut rng), vel[1].max(-1.0) * 0.3 + 0.3 + jitter(&mut rng).abs()];
                        let mut p = Particle::new(at, v, leaf, 60 + rng.next_u8() as u16 / 2, Landing::Vanish);
                        p.gravity = 0.15;
                        self.particles.push(p);
                    }
                }
            }
            if body.crack.is_some() {
                self.crack(&mut body, &mats);
            }
            // A limb the ground knocked harder than it bears snaps off: it
            // flies on as a piece of its own, in a puff of splinters.
            // (Never at a joint or past one: the joints give there.)
            if let Some((at, push)) = ev.knock.filter(|_| !body.logging() && body.age >= SNAP_AFTER) {
                let mut next = self.next_body;
                let whole = self.bodies.len() < MAX_SNAPPED;
                let keep = necks.get(&body.id).map_or(&[][..], |k| &k[..]);
                if let Some(snap) = body.snap(at, push, SNAP_STRENGTH, whole, keep, &mats, &mut next) {
                    self.next_body = next;
                    let mut rng = self.rng_for(0x54A9, CellPos::new(body.id as i32, body.age as i32));
                    for (p, mut c, v) in snap.chips {
                        c.flags = 0;
                        let v = [v[0] * 0.5 + (rng.next_u8() as f32 / 255.0 - 0.5) * 1.6, v[1] * 0.3 + rng.next_u8() as f32 / 255.0 * 1.1];
                        let mut d = Particle::new(p, v, c, 16 + rng.next_u8() as u16 / 10, Landing::Vanish);
                        d.gravity = 0.6;
                        self.particles.push(d);
                    }
                    for (p, mut c, v) in snap.crumbs {
                        c.flags |= flags::LOOSE;
                        let jig = |r: &mut Rng| (r.next_u8() as f32 / 255.0 - 0.5) * 0.5;
                        self.particles.push(Particle::new(p, [v[0] * 0.6 + jig(&mut rng), v[1] * 0.4 + jig(&mut rng).abs()], c, 150, Landing::Settle));
                    }
                    self.snapped += 1;
                    if let Some(piece) = snap.piece {
                        self.bodies.push(piece);
                    }
                }
            }
            if body.is_empty() {
                continue;
            }
            if body.log && ev.settled {
                self.logged.push(Logged { at: body.pos, loot: body.loot(&mats) });
                continue;
            }
            if self.fractures(&body, ev.impact) {
                self.fracture(body);
                continue;
            }
            // (A cut tree come to rest square on its stump is pushed over.)
            if ev.settled
                && let Some(spin) = body.stands()
            {
                body.omega = spin;
                body.wake();
                flying.push(body);
                continue;
            }
            if ev.settled { settled.push(body) } else { flying.push(body) }
        }
        // Bodies made while settling (a piece that lost its hold again) come after.
        flying.append(&mut self.bodies);
        self.bodies = flying;
        // (A tree come to rest in its jointed pieces is one thing still:
        // all of it set down, then looked at, its necks made good.)
        if settled.iter().any(|b| b.jointed()) {
            let looks: Vec<_> = settled.into_iter().map(|body| self.set_down(body)).collect();
            // (One look over all of it, each layer: a look for each piece
            // floods the whole tree again each time.)
            for layer in [Layer::Front, Layer::Back] {
                let of: Vec<_> = looks.iter().filter(|l| l.2 == layer).collect();
                if of.is_empty() {
                    continue;
                }
                let (x0, x1) = (of.iter().map(|l| l.0.x - l.1).min().unwrap(), of.iter().map(|l| l.0.x + l.1).max().unwrap());
                let (y0, y1) = (of.iter().map(|l| l.0.y - l.1).min().unwrap(), of.iter().map(|l| l.0.y + l.1).max().unwrap());
                let center = CellPos::new((x0 + x1) / 2, (y0 + y1) / 2);
                let reach = ((x1 - x0).max(y1 - y0) + 1) / 2;
                self.look_at_settled((center, reach, layer, of.iter().find_map(|l| l.3)));
            }
        } else {
            for body in settled {
                self.settle_body(body);
            }
        }
    }

    /// Whether a knock this hard breaks this body: brittle (most of it), big
    /// enough to break (`FRACTURE_MIN`), not just broken off (a few ticks
    /// old), and past its limit: its hardness / 20 cells a tick (a boulder
    /// of rock 3: a fall of ~18 cells, not a kick).
    fn fractures(&self, body: &Body, impact: f32) -> bool {
        if body.age < FRACTURE_AFTER || body.mass() < FRACTURE_MIN || impact <= 0.0 {
            return false;
        }
        let mats = &self.materials;
        let (mut n, mut brittle, mut hard) = (0u32, 0u32, 0u32);
        for (_, c) in body.world_cells() {
            let ph = mats.phys(c.material);
            n += 1;
            // (Brittle things, and plain ground: rock, earth, brick. Not
            // wood or metal: a log or an ingot lands whole.)
            if ph.brittle || (!ph.object && ph.kind == Kind::Static && !ph.grows) {
                brittle += 1;
                hard += ph.hardness as u32;
            }
        }
        brittle * 2 > n && impact > hard as f32 / brittle as f32 / 13.3
    }

    /// A body breaks in two along a line through its middle (a direction from
    /// its id and age); a half big enough flies on as a body, apart from the
    /// other; a smaller one is rubble.
    fn fracture(&mut self, body: Body) {
        const DIRS: [[f32; 2]; 4] = [[1.0, 0.0], [0.707, 0.707], [0.0, 1.0], [-0.707, 0.707]];
        let dir = DIRS[(hash(&[body.id as u64, body.age as u64, 0xF4AC]) % 4) as usize];
        let vel = body.vel;
        let mats = self.materials.clone();
        let mut rng = self.rng_for(0xF4AC, CellPos::new(body.pos[0] as i32, body.pos[1] as i32));
        for (side, cells) in body.split(dir).into_iter().enumerate() {
            let away = if side == 1 { 1.0 } else { -1.0 } * FRACTURE_PART;
            let v = [vel[0] * 0.7 + dir[0] * away, vel[1] * 0.7 + dir[1] * away];
            if cells.len() >= OBJECT_MIN_CELLS {
                let mut part = Body::new(self.next_body, &cells, &mats);
                self.next_body = self.next_body.wrapping_add(1);
                part.vel = v;
                part.omega = away * 0.02;
                part.rests_on_front = true;
                self.bodies.push(part);
            } else {
                for (p, mut c) in cells {
                    c.flags |= flags::LOOSE;
                    let jig = |r: &mut Rng| (r.next_u8() as f32 / 255.0 - 0.5) * 0.9;
                    self.particles.push(Particle::new(center_of(p), [v[0] + jig(&mut rng), v[1] + jig(&mut rng).abs()], c, 150, Landing::Settle));
                }
            }
        }
    }

    /// What a flying body bumps into at `p`: solid playfield (not what's
    /// already tumbling as rubble), the unloaded world, and solid background
    /// only around its `hinge` (the stump it pivots on). Other trees it passes
    /// through: caught in a neighbour's branches, a trunk hung in mid-air.
    fn body_surface(&self, p: CellPos, hinge: Option<(CellPos, i32)>) -> Option<Surface> {
        let mats = &self.materials;
        // (The unloaded world is a wall, as it is to cells: a body flying off
        // the loaded area stops there instead of falling out of the world.)
        let Some(front) = self.get(p) else { return Some(Surface::Front) };
        if !front.is_air() && matches!(mats.phys(front.material).kind, Kind::Static | Kind::Powder) {
            return Some(Surface::Front);
        }
        let back = self.get_bg(p)?;
        let (h, r) = hinge?;
        let near = (p.x - h.x).abs() <= r && (p.y - h.y).abs() <= r;
        (near && !back.is_air() && mats.phys(back.material).kind == Kind::Static).then_some(Surface::Back)
    }

    /// The object at `at` (its material's connected cells, `object`
    /// materials only, at most `OBJECT_MAX`) out of the playfield as a
    /// rigid body. Its id, or none (not an object, or too big: ground).
    pub fn lift(&mut self, at: CellPos) -> Option<u32> {
        let c = self.get(at)?;
        let mats = self.materials.clone();
        if c.is_air() || !mats.phys(c.material).object {
            return None;
        }
        let m = c.material;
        let mut piece = vec![at];
        let mut seen: FxHashSet<CellPos> = FxHashSet::default();
        seen.insert(at);
        let mut i = 0;
        while i < piece.len() {
            let p = piece[i];
            i += 1;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let q = p.offset(dx, dy);
                if seen.insert(q) && self.get(q).is_some_and(|c| c.material == m) {
                    piece.push(q);
                    if piece.len() > OBJECT_MAX {
                        return None;
                    }
                }
            }
        }
        (piece.len() >= OBJECT_MIN_CELLS).then(|| self.lift_cells(piece))
    }

    /// Cells out of the playfield into a body (it lands in the playfield).
    fn lift_cells(&mut self, piece: Vec<CellPos>) -> u32 {
        let mats = self.materials.clone();
        let mut cells: Vec<(CellPos, Cell)> = piece.iter().filter_map(|&p| self.get(p).map(|c| (p, c))).collect();
        // (Hash order isn't stable across machines; the body must be.)
        cells.sort_by_key(|(p, _)| (p.y, p.x));
        for &(p, _) in &cells {
            self.set(p, Cell::AIR);
        }
        let id = self.next_body;
        self.next_body = self.next_body.wrapping_add(1);
        let mut body = Body::new(id, &cells, &mats);
        body.rests_on_front = true;
        self.bodies.push(body);
        // What it held up may go next.
        let (lo, hi) = cells.iter().fold((CellPos::new(i32::MAX, i32::MAX), CellPos::new(i32::MIN, i32::MIN)), |(a, b), (p, _)| (CellPos::new(a.x.min(p.x), a.y.min(p.y)), CellPos::new(b.x.max(p.x), b.y.max(p.y))));
        let broken: Vec<CellPos> = (lo.x - 1..=hi.x + 1).flat_map(|x| [CellPos::new(x, hi.y + 1)]).collect();
        self.check_broken(&broken, Layer::Front);
        id
    }

    /// A flying body, by id.
    pub fn body_mut(&mut self, id: u32) -> Option<&mut Body> {
        self.bodies.iter_mut().find(|b| b.id == id)
    }

    /// Every flying body (force and gravity magic move them).
    pub fn bodies_mut(&mut self) -> &mut [Body] {
        &mut self.bodies
    }

    /// A kick (Noita's): whatever's loose in the box `lo..=hi` is sent along
    /// `dir` (cells/tick at full strength): objects there lift out as bodies
    /// and take the kick by their mass (`power`: the impulse, in cells of
    /// mass × cells/tick), flying bodies too; loose powder and rubble fly as
    /// specks; particles in flight are pushed. Ground takes nothing. Returns
    /// what was moved (bodies, cells).
    pub fn kick(&mut self, lo: CellPos, hi: CellPos, dir: [f32; 2], power: f32) -> (usize, usize) {
        let mats = self.materials.clone();
        let mut rng = self.rng_for(0x41C4, lo);
        let mut ids: Vec<u32> = Vec::new();
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let p = CellPos::new(x, y);
                let Some(c) = self.get(p) else { continue };
                if c.is_air() {
                    continue;
                }
                let ph = mats.phys(c.material);
                if ph.object {
                    if let Some(id) = self.lift(p) {
                        ids.push(id);
                    }
                } else if ph.kind == Kind::Powder || (ph.kind == Kind::Static && c.flags & flags::LOOSE != 0) {
                    self.set(p, Cell::AIR);
                    let mut speck = c;
                    speck.flags &= !flags::LOOSE;
                    let jig = |r: &mut Rng| r.next_u8() as f32 / 255.0 - 0.5;
                    let v = [dir[0] * (0.7 + 0.3 * jig(&mut rng)) + jig(&mut rng) * 0.6, dir[1] * 0.8 + 0.75 + jig(&mut rng).abs() * 0.75];
                    self.particles.push(Particle::new(center_of(p), v, speck, 120, Landing::Settle));
                    ids.push(u32::MAX);
                }
            }
        }
        let specks = ids.iter().filter(|&&i| i == u32::MAX).count();
        ids.retain(|&i| i != u32::MAX);
        // Bodies in the box (lifted just now, or already flying).
        let box_ = ([lo.x as f32, lo.y as f32], [hi.x as f32 + 1.0, hi.y as f32 + 1.0]);
        for b in &self.bodies {
            let (a, z) = b.bounds();
            if !ids.contains(&b.id) && a.x as f32 <= box_.1[0] && z.x as f32 >= box_.0[0] && a.y as f32 <= box_.1[1] && z.y as f32 >= box_.0[1] {
                ids.push(b.id);
            }
        }
        // (Through its middle: a kick at a log's end would only lever it up
        // on its other end.)
        for &id in &ids {
            if let Some(b) = self.body_mut(id) {
                let at = b.pos;
                // (A light thing takes no more than `KICK_SPEED`: a kick
                // sends it, not shoots it.)
                let p = power.min(b.mass() * KICK_SPEED);
                b.impulse([dir[0] * p, dir[1] * p + p * 0.35], at);
            }
        }
        for p in &mut self.particles {
            if p.pos[0] >= box_.0[0] && p.pos[0] <= box_.1[0] && p.pos[1] >= box_.0[1] && p.pos[1] <= box_.1[1] {
                p.vel = [p.vel[0] + dir[0], p.vel[1] + dir[1] + 0.45];
            }
        }
        (ids.len(), specks)
    }

    /// A body at rest becomes cells again: a log in the playfield if it came
    /// down on the ground, back into the background if something in the
    /// background holds it (leaning on another tree). Leaves still on it
    /// flutter off. Whatever it is then resting on is checked like any other
    /// piece: a log balanced on nothing crumbles.
    fn settle_body(&mut self, body: Body) {
        let look = self.set_down(body);
        self.look_at_settled(look);
    }

    /// The first half of `settle_body`: its cells into the world. Returns
    /// what the second half (`look_at_settled`) looks at: where, how far
    /// round, which layer, and a cell of it in the playfield.
    fn set_down(&mut self, mut body: Body) -> (CellPos, i32, Layer, Option<CellPos>) {
        let mats = self.materials.clone();
        let mut rng = self.rng_for(0x5E77, CellPos::new(body.id as i32, 1));
        for (at, leaf, _) in body.shed(&mats) {
            if rng.chance(90) {
                let mut p = Particle::new(at, [0.0, 0.0], leaf, 60 + rng.next_u8() as u16 / 2, Landing::Vanish);
                p.gravity = 0.15;
                self.particles.push(p);
            }
        }
        let front = body.rests_on_front;
        // (A limb stays at the angle it folded to, its neck on its stem.)
        let neck = body.neck();
        if neck.is_none() {
            body.square_up();
        }
        let cells: Vec<(CellPos, Cell)> = body.world_cells().collect();
        let mut weld: Vec<(CellPos, Cell)> = Vec::new();
        // Its neck made good: turned against its stem, the two are drawn
        // on the grid apart, and a cell's gap there would be a limb
        // hanging by nothing.
        if let Some(at) = neck
            && let Some(wood) = body.sample(at).filter(|c| mats.phys(c.material).kind != Kind::Plant).or_else(|| cells.iter().map(|&(_, c)| c).find(|c| mats.phys(c.material).kind != Kind::Plant))
        {
            let c = CellPos::new(at[0].floor() as i32, at[1].floor() as i32);
            for dy in -NECK_WELD..=NECK_WELD {
                for dx in -NECK_WELD..=NECK_WELD {
                    if dx * dx + dy * dy <= NECK_WELD * NECK_WELD + 1 {
                        weld.push((c.offset(dx, dy), wood));
                    }
                }
            }
        }
        let mut spilt: Vec<(CellPos, Cell)> = Vec::new();
        let mut first = None;
        for (p, c) in cells {
            if front {
                // (Sunk a little into what it rests on: a cell that meets
                // something solid goes just above it (up to 15), not lost.)
                let open = |w: &World, q: CellPos| w.get(q).map(|f| (f, if f.is_air() { Kind::Empty } else { mats.phys(f.material).kind })).filter(|(_, k)| matches!(k, Kind::Empty | Kind::Gas | Kind::Fire | Kind::Plant | Kind::Liquid));
                let Some((p, (f, kind))) = (0..=15).map(|dy| p.offset(0, dy)).find_map(|q| open(self, q).map(|o| (q, o))) else { continue };
                if kind == Kind::Liquid {
                    spilt.push((p, f));
                }
                let mut c = c;
                c.flags &= !flags::LOOSE;
                self.set(p, c);
                first.get_or_insert(p);
            } else if self.get_bg(p).is_some_and(|b| b.is_air()) {
                self.set_bg(p, c);
            }
        }
        // (Only where there's nothing: its stem's wood is there already.)
        for (p, mut c) in weld {
            if front {
                if self.get(p).is_some_and(|f| f.is_air() || matches!(mats.phys(f.material).kind, Kind::Gas | Kind::Fire | Kind::Plant)) {
                    c.flags &= !flags::LOOSE;
                    self.set(p, c);
                }
            } else if self.get_bg(p).is_some_and(|b| b.is_air()) {
                self.set_bg(p, c);
            }
        }
        // Liquid it came to rest in is pushed up out of the way, not lost:
        // to the first open cell over where it was (its surface rises), or
        // thrown up if there's none in reach.
        for (p, f) in spilt {
            match (1..=64).map(|dy| p.offset(0, dy)).find(|&q| self.get(q).is_none_or(|c| c.is_air())).filter(|&q| self.get(q).is_some()) {
                Some(q) => {
                    self.set(q, f);
                }
                None => self.particles.push(Particle::new(center_of(p), [0.0, 0.9], f, 120, Landing::Settle)),
            }
        }
        let center = CellPos::new(body.pos[0].floor() as i32, body.pos[1].floor() as i32);
        let reach = body.radius.ceil() as i32;
        let layer = if front { Layer::Front } else { Layer::Back };
        (center, reach, layer, first)
    }

    /// The second half of `settle_body`: what was set down, and what it
    /// rests on, looked at as anything that might have lost its hold.
    fn look_at_settled(&mut self, (center, reach, layer, first): (CellPos, i32, Layer, Option<CellPos>)) {
        self.loosen_around(center, reach, &mut FxHashSet::default(), layer);
        if let Some(p) = first.filter(|_| self.relook.len() < MAX_AFLOAT) {
            self.relook.push((self.tick + RELOOK[0], p, 0));
        }
    }

    /// Specks: a few tiles a call about `center` (cycling through the
    /// `half`-sized area round it, so all of it is looked at every few
    /// seconds), and any lone solid in them (no solid next to it, or two on
    /// their own) is checked as if what held it had broken: it falls. What
    /// left it is the world's business (a drop crusting in the air, a
    /// broken stalk); this catches whatever did.
    pub fn sweep_specks(&mut self, center: CellPos, half: (i32, i32)) {
        const TILES_A_CALL: usize = 32;
        let t = 1 << FRAGMENT_TILE_BITS;
        let (tw, th) = ((half.0 * 2) / t + 1, (half.1 * 2) / t + 1);
        let n = (tw * th).max(1) as u64;
        let mats = self.materials.clone();
        let solid = |w: &World, p: CellPos| w.get(p).is_some_and(|c| !c.is_air() && matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder));
        let neighbours = |w: &World, p: CellPos| [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().filter(|&(dx, dy)| solid(w, p.offset(dx, dy))).count();
        for k in 0..TILES_A_CALL as u64 {
            let i = (self.speck_sweep + k) % n;
            let (tx, ty) = ((i % tw as u64) as i32, (i / tw as u64) as i32);
            let x0 = (center.x - half.0).div_euclid(t) * t + tx * t;
            let y0 = (center.y - half.1).div_euclid(t) * t + ty * t;
            // What dries away (blood, spilt goo; rain water where it's hot):
            // a cell of it open to the air above, now and then, or lying
            // on ground that soaks it up; what something living holds
            // stays.
            let tick = self.tick;
            let dry: Vec<CellPos> = (0..t)
                .flat_map(|dy| (0..t).map(move |dx| CellPos::new(x0 + dx, y0 + dy)))
                .filter(|&p| {
                    self.get(p).is_some_and(|c| {
                        let hot_rain = c.marks & crate::cell::marks::RAIN != 0 && self.climate.ambient(p.x, p.y) >= HOT_DRY;
                        let e = if hot_rain { RAIN_DRIES } else { mats.phys(c.material).evaporates };
                        if e == 0 || c.flags & flags::HELD != 0 {
                            return false;
                        }
                        let roll = |k: u64| crate::rng::hash(&[tick, p.x as u64, p.y as u64, k]) % 256;
                        // (And what lies on ground that soaks (earth, grass,
                        // sand) drains into it from below: half the
                        // ground's chance for rain. A pool on it goes down
                        // from its bed as well as its top.)
                        let seeps = !hot_rain && self.get(p.offset(0, -1)).is_some_and(|b| !b.is_air() && roll(1) < mats.phys(b.material).soaks as u64 / 2);
                        seeps || (self.get(p.offset(0, 1)).is_some_and(|a| a.is_air()) && roll(0) < e as u64)
                    })
                })
                .collect();
            for p in dry {
                self.set(p, Cell::AIR);
            }
            // (Charred wood, carrying nothing, hangs till it burns away; a
            // fire out, a lone char would hang for ever: it drops now.)
            let chars: Vec<CellPos> = (0..t)
                .flat_map(|dy| (0..t).map(move |dx| CellPos::new(x0 + dx, y0 + dy)))
                .filter(|&p| self.get(p).is_some_and(|c| !c.is_air() && mats.phys(c.material).kind == Kind::Static && c.flags & flags::LOOSE == 0 && !mats.bears_load(c)) && neighbours(self, p) == 0)
                .collect();
            for p in chars {
                if let Some(mut c) = self.get(p) {
                    c.flags |= flags::LOOSE;
                    self.set(p, c);
                }
            }
            let lone = (0..t).flat_map(|dy| (0..t).map(move |dx| CellPos::new(x0 + dx, y0 + dy))).any(|p| {
                let Some(c) = self.get(p) else { return false };
                if c.is_air() || mats.phys(c.material).kind != Kind::Static || c.flags & flags::LOOSE != 0 {
                    return false;
                }
                match neighbours(self, p) {
                    0 => true,
                    // (Two alone: its one neighbour has only it.)
                    1 => [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().map(|(dx, dy)| p.offset(dx, dy)).find(|&q| solid(self, q)).is_some_and(|q| neighbours(self, q) == 1),
                    _ => false,
                }
            });
            if lone {
                self.pending_fragment_tiles.push(CellPos::new(x0 >> FRAGMENT_TILE_BITS, y0 >> FRAGMENT_TILE_BITS));
            }
            // The same behind: a cell or two of a growth alone in the air
            // (what a fire or a fall left of a tree) is looked at as if
            // what held it had gone.
            let growth = |w: &World, p: CellPos| w.get_bg(p).is_some_and(|b| !b.is_air() && (mats.phys(b.material).grows || mats.phys(b.material).kind == Kind::Plant));
            let behind = |w: &World, p: CellPos| [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().filter(|&(dx, dy)| w.get_bg(p.offset(dx, dy)).is_none_or(|b| !b.is_air())).count();
            let lone_behind = (0..t).flat_map(|dy| (0..t).map(move |dx| CellPos::new(x0 + dx, y0 + dy))).any(|p| {
                // (Not what's burning: it'll be gone by itself.)
                if !growth(self, p) || solid(self, p) || self.get_bg(p).is_some_and(|b| b.flags & flags::BURNING != 0) {
                    return false;
                }
                match behind(self, p) {
                    0 => true,
                    1 => [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().map(|(dx, dy)| p.offset(dx, dy)).find(|&q| self.get_bg(q).is_some_and(|b| !b.is_air())).is_some_and(|q| growth(self, q) && !solid(self, q) && behind(self, q) == 1),
                    _ => false,
                }
            });
            if lone_behind {
                let tile = CellPos::new(x0 >> FRAGMENT_TILE_BITS, y0 >> FRAGMENT_TILE_BITS);
                self.scorched.entry(tile).or_insert(tick);
            }
        }
        self.speck_sweep = self.speck_sweep.wrapping_add(TILES_A_CALL as u64);
    }

    /// A solid taken out by hand (a creature digging cell by cell, not an
    /// edit): what it held up is checked with the step's other losses, a
    /// few tiles a tick (a digger's tunnel left floating crumbs before).
    pub fn note_broken(&mut self, p: CellPos) {
        self.pending_fragment_tiles.push(CellPos::new(p.x >> FRAGMENT_TILE_BITS, p.y >> FRAGMENT_TILE_BITS));
    }

    /// Where background burnt (`lost`: wood, leaves), a last look once the
    /// fire there is done, a few tiles a tick.
    fn check_scorched(&mut self, wood: &[CellPos], leaves: &[CellPos]) {
        let due = self.tick + SCORCHED_WAIT;
        for p in wood.iter().chain(leaves) {
            self.scorched.insert(CellPos::new(p.x >> FRAGMENT_TILE_BITS, p.y >> FRAGMENT_TILE_BITS), due);
        }
        if self.scorched.is_empty() || !self.tick.is_multiple_of(4) {
            return;
        }
        let now = self.tick;
        let mut ready: Vec<CellPos> = self.scorched.iter().filter(|&(_, &at)| at <= now).map(|(&t, _)| t).collect();
        ready.sort();
        ready.truncate(MAX_SCORCHED_CHECKS);
        let half = 1 << (FRAGMENT_TILE_BITS - 1);
        let mut anchored = FxHashSet::default();
        self.late_look = true;
        for t in ready {
            self.scorched.remove(&t);
            let center = CellPos::new((t.x << FRAGMENT_TILE_BITS) + half, (t.y << FRAGMENT_TILE_BITS) + half);
            self.loosen_around(center, half + 2, &mut anchored, Layer::Back);
        }
        self.late_look = false;
    }

    /// Fire, melting and acid destroy solids inside the step; afterwards,
    /// loosen whatever those losses left hanging (same rule as for edits).
    fn check_broken(&mut self, broken: &[CellPos], layer: Layer) {
        // (What floats, due a look again: as if what's under it had broken.)
        if layer == Layer::Front && !self.afloat.is_empty() {
            let now = self.tick;
            let (due, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.afloat).into_iter().partition(|&(at, _)| at <= now);
            self.afloat = wait;
            self.pending_fragment_tiles.extend(due.into_iter().map(|(_, p)| CellPos::new(p.x >> FRAGMENT_TILE_BITS, p.y >> FRAGMENT_TILE_BITS)));
        }
        // (And what came to rest a while ago.)
        if layer == Layer::Front && !self.relook.is_empty() {
            let now = self.tick;
            let (due, mut wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.relook).into_iter().partition(|&(at, ..)| at <= now);
            for (_, p, n) in due {
                self.pending_fragment_tiles.push(CellPos::new(p.x >> FRAGMENT_TILE_BITS, p.y >> FRAGMENT_TILE_BITS));
                if let Some(&later) = RELOOK.get(n as usize + 1) {
                    wait.push((now + later, p, n + 1));
                }
            }
            self.relook = wait;
        }
        let tiles = broken.iter().map(|p| CellPos::new(p.x >> FRAGMENT_TILE_BITS, p.y >> FRAGMENT_TILE_BITS));
        let pending = match layer {
            Layer::Front => &mut self.pending_fragment_tiles,
            Layer::Back => &mut self.pending_bg_tiles,
        };
        pending.extend(tiles);
        if pending.is_empty() {
            return;
        }
        pending.sort();
        pending.dedup();
        // Background checks flood whole trees; a burning forest asks for many,
        // so fewer a tick (the rest wait a tick or two) keeps ticks even.
        let cap = match layer {
            Layer::Front => MAX_FRAGMENT_CHECKS_PER_TICK,
            Layer::Back => MAX_BG_CHECKS_PER_TICK,
        };
        let n = pending.len().min(cap);
        let now: Vec<CellPos> = pending.drain(..n).collect();
        let half = 1 << (FRAGMENT_TILE_BITS - 1);
        let mut anchored = FxHashSet::default();
        for t in now {
            let center = CellPos::new((t.x << FRAGMENT_TILE_BITS) + half, (t.y << FRAGMENT_TILE_BITS) + half);
            self.loosen_around(center, half + 2, &mut anchored, layer);
        }
    }

    /// Merge nearby requests (a burning gas pocket asks for hundreds) and apply
    /// at most a few per tick; the rest are covered by the blasts that happen.
    fn detonate_pending(&mut self) {
        if self.pending_explosions.is_empty() {
            return;
        }
        let mut requests = std::mem::take(&mut self.pending_explosions);
        requests.sort_by_key(|(p, _)| (p.y, p.x));
        let mut chosen: Vec<(CellPos, ExplosionDef)> = Vec::new();
        for (p, ex) in requests {
            if chosen.len() >= MAX_EXPLOSIONS_PER_TICK {
                break;
            }
            if chosen.iter().all(|(q, qe)| distance(p, *q) > (ex.radius.max(qe.radius) as f32) * 1.2) {
                chosen.push((p, ex));
            }
        }
        for &(center, ex) in &chosen {
            self.apply_edit(&WorldEdit::Explode { center, radius: ex.radius, power: ex.power });
        }
    }
}

/// Rain's slant in a still wind (cells a tick across, against 2.25 down).
const RAIN_LEAN: f32 = 0.35;
/// A body faster than this (cells/tick) splashes liquid out instead of
/// pushing it up.
const SPLASH_SPEED: f32 = 3.75;
/// Chance /256 per displaced cell that it splashes, at speed.
const SPLASH_CHANCE: u8 = 120;
/// Cloud moisture a faded cell of steam adds.
const VAPOUR_MOISTURE: f32 = 0.05;
/// Raindrops or flakes per unit of moisture rained out (a heavy column rains
/// out ~0.1 per weather step).
const DROPS_PER_MOISTURE: f32 = 37.5;
/// A severe storm's column throws lightning once per this many weather
/// steps (one over a screen: a strike every ~10 s).
const LIGHTNING_ONE_IN: u32 = 12_000;
/// Heat a strike leaves in the wood along its path (°C; the most a
/// background cell holds), and half that through the crown around it.
const LIGHTNING_HEAT: i16 = 1200;
/// Heat where it earths: enough to fuse sand (1100) into glass.
const EARTH_HEAT: i16 = 1500;
/// Wand lightning: heat along it and where it lands (°C), and its burst.
const ZAP_HEAT: i16 = 600;
const ZAP_BLAST: u8 = 14;
/// How far up a splash from inside a liquid looks for its surface.
const SPLASH_SURFACE: i32 = 96;
/// Rain water dries in view where it's this hot (°C), the chance (/256) a
/// cell of it open to the air goes each time the sweep passes.
const HOT_DRY: i32 = 30;
const RAIN_DRIES: u8 = 10;
/// A blow into a liquid reaches this many cells round it (`slosh`), and
/// throws up its top this many cells deep.
const SLOSH_REACH: i32 = 5;
const SLOSH_DEEP: i32 = 4;
/// A zap doesn't flare air this close to the wand.
const ZAP_CLEAR: usize = 12;
/// Most cells one zap charges (a big lake conducts only this far).
const MAX_CHARGED: usize = 13_500;
/// Blast power where it strikes: shreds leaves, not wood.
const LIGHTNING_BLAST: u8 = 24;
/// A background fire hotter than this (°C) boils a raindrop off, losing
/// `RAIN_QUENCH`, instead of going out; the drop is spent. Cooler flames
/// are put out as the drop falls on through them. So rain puts out a
/// spreading fire's edges at once and wears down its heart (or a
/// lightning-struck trunk) from the top.
const BOILS_RAIN: i16 = 800;
const RAIN_QUENCH: i16 = 60;
/// How long (ticks) a weather column's ground height is trusted.
const GROUND_STALE: u64 = 600;
/// Rain and snow come in this far over the top of the view, and go this
/// far under its bottom (cells).
const RAIN_OVER_VIEW: i32 = 40;
const RAIN_UNDER_VIEW: i32 = 60;
/// Longest run down through a tree to the ground.
const LIGHTNING_CHANNEL: i32 = 600;
/// New drops stop above this many particles in flight (the cap is 67 500).
const RAIN_BUDGET: u32 = 40_500;

/// Chance /256 that a cell destroyed by a blast flies as debris.
const DEBRIS_CHANCE: u8 = 120;
/// Liquid near a blast's heart that flashes to vapour (/256), and how hot.
const BLAST_BOIL: u8 = 70;
const BLAST_VAPOUR_HEAT: i16 = 140;
/// How far past the crater loose material (sand, gravel, water) is flung.
const FLING_RIM: i32 = 11;
/// Extra heat on blast debris, so it glows in flight.
const BLAST_DEBRIS_HEAT: i16 = 450;
/// A felled tree tips this many ticks before it starts cracking, then a
/// band of it breaks off as logs every `CRACK_TICKS`: about this many bands
/// (never shorter than `LOG_BAND_LEAST` rows; a log never narrower than
/// `LOG_TILE_LEAST`).
const TIP_TICKS: u32 = 14;
const CRACK_TICKS: u32 = 2;
const LOG_BANDS: i32 = 7;
const LOG_BAND_LEAST: i32 = 8;
const LOG_TILE_LEAST: i32 = 12;
/// How hard it starts tipping (radians a tick).
const TIP_SPIN: f32 = 0.012;
/// How hard a log pops off (cells a tick), and its chips (chance /256 a
/// cell).
const LOG_KICK: f32 = 0.35;
const CHIP_CHANCE: u8 = 10;

/// Weightless, a piece this big (cells) or smaller that comes away drifts
/// off (a body, or dust); bigger stays where it is, an asteroid of its own.
/// How fast it drifts off (cells a tick, about).
const SPACE_CHUNK_MAX: usize = 400;
const SPACE_DRIFT: f32 = 0.12;

/// A log come to rest (or taken up): where it was, what it was made of
/// (material, cells).
#[derive(Clone, Debug)]
pub struct Logged {
    pub at: [f32; 2],
    pub loot: Vec<(MaterialId, u32)>,
}

/// Chance /256 that a mined cell puffs out as dust.
const DUST_CHANCE: u8 = 90;

fn center_of(p: CellPos) -> [f32; 2] {
    [p.x as f32 + 0.5, p.y as f32 + 0.5]
}

/// Ejection velocity for something at `p` thrown by a blast (or pick) at
/// `from`: sideways away from the centre, and always up and out of the hole
/// (material below the centre would otherwise be fired into the ground).
fn outward(from: CellPos, p: CellPos, rng: &mut Rng, speed: f32) -> [f32; 2] {
    let (mut dx, mut dy) = ((p.x - from.x) as f32, (p.y - from.y) as f32);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.5 {
        let a = rng.next_u32() as f32 / u32::MAX as f32 * std::f32::consts::TAU;
        (dx, dy) = (a.cos(), a.sin());
    } else {
        (dx, dy) = (dx / len, dy / len);
    }
    let jitter = (rng.next_u8() as f32 / 255.0 - 0.5) * 0.7;
    let (dx, dy) = (dx + jitter, dy.abs() * 0.6 + 0.8);
    let n = (dx * dx + dy * dy).sqrt().max(0.001);
    [dx / n * speed, dy / n * speed]
}

/// The world as particles see it.
struct ParticleCtx<'a> {
    world: &'a mut World,
}

/// The world as particles in flight see it (read only, shared), and this
/// tick's wind (worked out once, not for every particle).
struct ParticleView<'a> {
    world: &'a World,
    wind: f32,
}

impl particles::ParticleView for ParticleView<'_> {
    fn get(&self, p: CellPos) -> Option<Cell> {
        self.world.get(p)
    }

    fn mats(&self) -> &MaterialTable {
        &self.world.materials
    }

    fn wind(&self) -> f32 {
        self.wind
    }

    fn ambient(&self, x: i32, y: i32) -> i32 {
        self.world.climate.ambient(x, y)
    }

    fn gravity(&self, y: f32) -> f32 {
        self.world.climate.gravity_f(y)
    }

    fn water(&self) -> Option<Cell> {
        self.world.materials.id("water").map(|id| Cell::new(id, 0))
    }

    fn rain_at(&self, p: CellPos) -> (bool, bool) {
        // Nothing burns where its chunk is asleep: fire keeps its own cells
        // awake. Most of a storm's drops fall through quiet air, so one look
        // at the chunk's awake rect settles the whole strip.
        let (lx, ly) = (p.local().0 as i32, p.local().1 as i32);
        if (1..CHUNK - 1).contains(&lx) {
            let Some(chunk) = self.world.chunk(p.chunk()) else { return (false, false) };
            let r = chunk.dirty_rect();
            if r.is_empty() || lx + 1 < r.min_x || lx - 1 > r.max_x || ly < r.min_y || ly > r.max_y {
                return (false, false);
            }
        }
        let mats = &self.world.materials;
        let (mut any, mut spent) = (false, false);
        for dx in -1..=1 {
            let q = p.offset(dx, 0);
            if let Some(c) = self.world.get(q)
                && !c.is_air()
                && (mats.phys(c.material).kind == Kind::Fire || c.flags & flags::BURNING != 0)
            {
                any = true;
            }
            if let Some(b) = self.world.get_bg(q)
                && b.flags & flags::BURNING != 0
            {
                any = true;
                spent |= b.heat > BOILS_RAIN;
            }
        }
        (any, spent)
    }

    fn ember_at(&self, p: CellPos, catch: u8) -> (bool, bool) {
        let Some(b) = self.world.get_bg(p) else { return (false, false) };
        if b.is_air() || b.flags & flags::BURNING != 0 {
            return (false, false);
        }
        let bp = self.world.materials.phys(b.material);
        let mut rng = Rng::seeded(&[self.world.seed, self.world.tick, 0xE3B6, p.x as u64, p.y as u64, catch as u64]);
        // It touches (more often the more flammable), and is spent whether
        // or not that lights it.
        if bp.flammability == 0 || !rng.chance(bp.flammability / 4 + 1) {
            return (false, false);
        }
        (true, rng.chance(catch))
    }
}

impl ParticleWorld for ParticleCtx<'_> {
    fn get(&self, p: CellPos) -> Option<Cell> {
        self.world.get(p)
    }

    fn set(&mut self, p: CellPos, cell: Cell) -> bool {
        self.world.set(p, cell)
    }

    fn emit(&mut self, p: Particle) {
        self.world.particles.push(p);
    }

    fn mats(&self) -> &MaterialTable {
        &self.world.materials
    }

    fn ignite_at(&mut self, p: CellPos) {
        let Some(c) = self.world.get(p) else { return };
        let ph = *self.world.materials.phys(c.material);
        let mut rng = self.world.rng_for(0xE3BE, p);
        self.world.ignite_cell(p, &ph, &mut rng);
    }

    fn light_bg(&mut self, p: CellPos) {
        let Some(b) = self.world.get_bg(p) else { return };
        let bp = *self.world.materials.phys(b.material);
        self.world.ignite_bg_cell(p, &bp);
    }

    fn douse(&mut self, p: CellPos) -> bool {
        let mats = self.world.materials.clone();
        let mut spent = false;
        if let Some(c) = self.world.get(p)
            && !c.is_air()
        {
            if mats.phys(c.material).kind == Kind::Fire {
                self.world.set(p, Cell::AIR);
            } else if c.flags & flags::BURNING != 0 {
                let mut c = c;
                c.flags &= !flags::BURNING;
                c.heat = c.heat.min(120);
                self.world.set(p, c);
            }
        }
        if let Some(mut b) = self.world.get_bg(p)
            && b.flags & flags::BURNING != 0
        {
            if b.heat > BOILS_RAIN {
                b.heat -= RAIN_QUENCH;
                spent = true;
            } else {
                b.flags &= !flags::BURNING;
                b.heat = b.heat.min(120);
            }
            self.world.set_bg(p, b);
        }
        spent
    }

}

/// Two octaves of smoothly interpolated seeded noise over time. Only +, −, ×,
/// ÷ — no trig — so it is bit-identical on every platform.
fn wind_at(seed: u64, tick: u64) -> f32 {
    let octave = |period: u64, salt: u64| {
        let (i, f) = (tick / period, (tick % period) as f32 / period as f32);
        let v = |k: u64| (hash(&[seed, salt, k]) >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0;
        let t = f * f * (3.0 - 2.0 * f);
        v(i) + (v(i + 1) - v(i)) * t
    };
    (0.75 * octave(1_800, 0x71ED) + 0.25 * octave(240, 0x6057)).clamp(-1.0, 1.0)
}

fn distance(a: CellPos, b: CellPos) -> f32 {
    (((a.x - b.x).pow(2) + (a.y - b.y).pow(2)) as f32).sqrt()
}

/// 2.3 → 2 or 3 with 30% chance of 3, so small per-tick amounts still add up.
fn stochastic_round(v: f32, rng: &mut Rng) -> u32 {
    let v = v.max(0.0);
    let base = v.floor();
    base as u32 + ((rng.next_u32() as f32 / u32::MAX as f32) < v - base) as u32
}

/// The two-cell strip of a chunk that faces the neighbour at (dx, dy).
fn edge_facing(dx: i32, dy: i32) -> Rect {
    let span = |d: i32| match d {
        -1 => (0, 1),
        1 => (CHUNK - 2, CHUNK - 1),
        _ => (0, CHUNK - 1),
    };
    let ((min_x, max_x), (min_y, max_y)) = (span(dx), span(dy));
    Rect { min_x, min_y, max_x, max_y }
}
