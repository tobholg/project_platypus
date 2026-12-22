//! Parallel, deterministic stepping.
//!
//! Each tick runs four checkerboard passes. In one pass, every awake chunk of
//! that parity is updated by its own job, concurrently. A job reads and writes
//! only cells within `MAX_REACH` (half a chunk) of its chunk, and same-parity
//! chunks are two chunks apart, so no two jobs of a pass ever touch the same
//! cell. That is the invariant everything unsafe in this file relies on; debug
//! builds assert it on every access. (A look, reads only, may go further,
//! to the edge of the 3×3 chunks, where no job of the pass holds the chunk
//! two over: none can be writing there. `Hood::sight`.)

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use rayon::prelude::*;

use rustc_hash::FxHashMap;

use crate::cell::{Cell, flags};
use crate::chunk::{AtomicRect, Chunk};
use crate::climate::Climate;
use crate::coords::{CHUNK, CHUNK_BITS, CellPos, ChunkPos, MAX_REACH, Rect};
use crate::material::{ExplosionDef, MaterialId, MaterialTable};
use crate::particles::Particle;
use crate::rng::Rng;
use crate::rules;

/// Raw access to one chunk, handed to jobs.
#[derive(Clone, Copy)]
pub(crate) struct ChunkRaw {
    cells: *mut Cell,
    bg: *mut Cell,
    next_dirty: *const AtomicRect,
    render_dirty: *const AtomicBool,
    bg_render_dirty: *const AtomicBool,
    modified: *const AtomicBool,
    save_dirty: *const AtomicBool,
    nav_dirty: *const AtomicBool,
}

// SAFETY: jobs only dereference these for disjoint cells (module docs) or
// through atomics, and the owning `World` is exclusively borrowed by `step`
// for as long as any job runs.
unsafe impl Send for ChunkRaw {}
unsafe impl Sync for ChunkRaw {}

impl ChunkRaw {
    pub(crate) fn of(chunk: &mut Chunk) -> Self {
        ChunkRaw {
            cells: chunk.cells.as_mut_ptr(),
            bg: chunk.bg.as_mut_ptr(),
            next_dirty: &chunk.next_dirty,
            render_dirty: &chunk.render_dirty,
            bg_render_dirty: &chunk.bg_render_dirty,
            modified: &chunk.modified,
            save_dirty: &chunk.save_dirty,
            nav_dirty: &chunk.nav_dirty,
        }
    }
}

/// The 3×3 chunks around the one being updated, addressed in coordinates
/// local to the centre chunk (`-CHUNK..2*CHUNK`).
/// Soaked, a living plant catches a little hotter (°C)...
pub const WET_IGNITION: f32 = 60.0;
/// ... and, hot enough, is this much less likely to catch each moment, and
/// flames reach it this much less readily (shares). (By chance rather than
/// by heat alone: a raised ignition point was a switch, all or nothing.)
pub const WET_CATCH: f32 = 0.85;
pub const WET_SPREAD: f32 = 0.6;

pub(crate) struct Hood<'a> {
    chunks: [Option<ChunkRaw>; 9],
    dirty: [Rect; 9],
    touched: u16,
    /// Chunks whose background it wrote.
    touched_bg: u16,
    pub mats: &'a MaterialTable,
    pub rng: Rng,
    pub clock: u8,
    pub tick: u64,
    /// World cell of the centre chunk's (0,0).
    pub origin: CellPos,
    pub climate: Climate,
    /// Explosions requested by igniting cells; the world applies them next tick.
    pub explosions: Vec<(CellPos, ExplosionDef)>,
    /// Gas cells that caught fire (flashed into flame) this tick.
    pub flashes: Vec<(CellPos, MaterialId)>,
    /// Where solid cells were destroyed (burned, melted, dissolved); the world
    /// checks those spots for pieces left hanging.
    pub broken: Vec<CellPos>,
    /// Particles emitted this tick (embers).
    pub particles: Vec<Particle>,
    /// Background cells destroyed this tick (burned out).
    pub broken_bg: Vec<CellPos>,
    /// Background that carried nothing (leaves) burnt away this tick.
    pub scorched_bg: Vec<CellPos>,
    /// A tree's background cells burnt away this tick, as they were.
    pub gone_bg: Vec<(CellPos, Cell)>,
    /// Columns (world x) where vapour faded into the air, feeding the clouds.
    pub vapour: Vec<i32>,
    /// Wind this tick: -1 (hard left) … 1 (hard right).
    pub wind: f32,
    /// The last run of liquid scanned for pressure along a row, each way
    /// (`rules::through_to_open`): the cells after it in the row share it.
    pub pressure: [Option<RowScan>; 2],
    /// Whether a job of this pass holds the chunk two over (left, right,
    /// down, up): if so it may be writing up to its reach, so a look stops
    /// at this job's.
    busy: [bool; 4],
}

/// A row scanned through one liquid: past `from` its cells are `m` up to
/// `end`, which is what ends the run (`end_open`: open, air or a plant, or
/// something else) or, not known yet, the first cell not looked at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RowScan {
    pub y: i32,
    pub m: crate::material::MaterialId,
    pub from: i32,
    pub end: i32,
    pub end_open: Option<bool>,
}

const LOCAL_MASK: i32 = CHUNK - 1;

impl<'a> Hood<'a> {
    /// Where a cell it writes (or reads within reach) is.
    #[inline(always)]
    fn slot(lx: i32, ly: i32) -> (usize, usize) {
        debug_assert!(
            (-MAX_REACH..CHUNK + MAX_REACH).contains(&lx) && (-MAX_REACH..CHUNK + MAX_REACH).contains(&ly),
            "cell access ({lx},{ly}) is outside the job's reach; same-pass jobs could collide"
        );
        Self::place(lx, ly)
    }

    /// Where a cell it reads is: within reach, or past it in a row or a
    /// column where no job of this pass can be writing (`sight`).
    #[inline(always)]
    fn read_slot(&self, lx: i32, ly: i32) -> (usize, usize) {
        debug_assert!(
            {
                let near = |l: i32| (-MAX_REACH..CHUNK + MAX_REACH).contains(&l);
                let far = |l: i32, lo: bool, hi: bool| (if lo { -MAX_REACH } else { -CHUNK }..if hi { CHUNK + MAX_REACH } else { 2 * CHUNK }).contains(&l);
                (near(ly) && far(lx, self.busy[0], self.busy[1])) || (near(lx) && far(ly, self.busy[2], self.busy[3]))
            },
            "cell read ({lx},{ly}) is past what the job may see; a same-pass job could be writing it"
        );
        Self::place(lx, ly)
    }

    #[inline(always)]
    fn place(lx: i32, ly: i32) -> (usize, usize) {
        let sx = ((lx + CHUNK) >> CHUNK_BITS) as usize;
        let sy = ((ly + CHUNK) >> CHUNK_BITS) as usize;
        let i = ((ly & LOCAL_MASK) << CHUNK_BITS | (lx & LOCAL_MASK)) as usize;
        (sy * 3 + sx, i)
    }

    /// How many cells from `lx` in `dir` (-1, 1) a job may write and read:
    /// its reach. (A look to decide is held to it too: past it, a job of
    /// the same pass may be writing the cell.)
    #[inline(always)]
    pub fn room(lx: i32, dir: i32) -> i32 {
        if dir < 0 { lx + MAX_REACH } else { CHUNK + MAX_REACH - 1 - lx }
    }

    /// How far a look (reads only, to decide) may go from `lx` along its row
    /// in `dir` (-1, 1): to the edge of the chunks the job holds, unless a
    /// job of this pass holds the chunk two over that way; then its reach.
    #[inline(always)]
    pub fn sight(&self, lx: i32, dir: i32) -> i32 {
        if self.busy[(dir > 0) as usize] {
            Self::room(lx, dir)
        } else if dir < 0 {
            lx + CHUNK
        } else {
            2 * CHUNK - 1 - lx
        }
    }

    /// The same, up a column from `ly`.
    #[inline(always)]
    pub fn sight_up(&self, ly: i32) -> i32 {
        if self.busy[3] { Self::room(ly, 1) } else { 2 * CHUNK - 1 - ly }
    }

    /// `None` = chunk not loaded; callers treat it as solid.
    #[inline(always)]
    pub fn get(&self, lx: i32, ly: i32) -> Option<Cell> {
        let (s, i) = self.read_slot(lx, ly);
        // SAFETY: see module docs.
        self.chunks[s].map(|c| unsafe { *c.cells.add(i) })
    }

    /// Write a cell and wake it and its 8 neighbours. Writes to unloaded chunks are dropped.
    #[inline(always)]
    pub fn set(&mut self, lx: i32, ly: i32, cell: Cell) {
        let (s, i) = Self::slot(lx, ly);
        let Some(c) = self.chunks[s] else { return };
        // SAFETY: see module docs.
        unsafe { *c.cells.add(i) = cell };
        self.touched |= 1 << s;
        self.wake(lx, ly);
    }

    /// Background cell; `None` = chunk not loaded.
    #[inline(always)]
    pub fn get_bg(&self, lx: i32, ly: i32) -> Option<Cell> {
        let (s, i) = self.read_slot(lx, ly);
        // SAFETY: see module docs (the background follows the same reach rule).
        self.chunks[s].map(|c| unsafe { *c.bg.add(i) })
    }

    #[inline(always)]
    pub fn set_bg(&mut self, lx: i32, ly: i32, cell: Cell) {
        let (s, i) = Self::slot(lx, ly);
        let Some(c) = self.chunks[s] else { return };
        // SAFETY: see module docs.
        unsafe { *c.bg.add(i) = cell };
        self.touched_bg |= 1 << s;
        self.wake(lx, ly);
    }

    pub fn note_broken_bg(&mut self, lx: i32, ly: i32) {
        self.broken_bg.push(self.origin.offset(lx, ly));
    }

    /// Leaves burnt away here: nothing to check now, but the place is
    /// looked over once its fire's done (`World::scorched`).
    pub fn note_scorched_bg(&mut self, lx: i32, ly: i32) {
        self.scorched_bg.push(self.origin.offset(lx, ly));
    }

    /// A tree's background cell (as it was) burnt away here: the trees
    /// behind it show (`World::fill_behind`).
    pub fn note_gone_bg(&mut self, lx: i32, ly: i32, was: Cell) {
        if crate::cell::marks::tree(was) != 0 {
            self.gone_bg.push((self.origin.offset(lx, ly), was));
        }
    }

    /// Vapour faded here: it rises to the clouds above.
    pub fn note_vapour(&mut self, lx: i32) {
        self.vapour.push(self.origin.x + lx);
    }

    /// Schedule the 3×3 around a cell for next tick without changing it.
    #[inline(always)]
    pub fn wake(&mut self, lx: i32, ly: i32) {
        if lx > 0 && lx < CHUNK - 1 && ly > 0 && ly < CHUNK - 1 {
            // Fast path: the whole neighbourhood is inside the centre chunk.
            self.dirty[4].union(Rect { min_x: lx - 1, min_y: ly - 1, max_x: lx + 1, max_y: ly + 1 });
            return;
        }
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (x, y) = (lx + dx, ly + dy);
                let sx = ((x + CHUNK) >> CHUNK_BITS) as usize;
                let sy = ((y + CHUNK) >> CHUNK_BITS) as usize;
                self.dirty[sy * 3 + sx].include(x & LOCAL_MASK, y & LOCAL_MASK);
            }
        }
    }

    /// Ambient °C at a local cell.
    #[inline(always)]
    pub fn ambient(&self, lx: i32, ly: i32) -> i32 {
        self.climate.ambient(self.origin.x + lx, self.origin.y + ly)
    }

    /// Gravity at a local row, of 256 (none in the void).
    #[inline(always)]
    pub fn gravity(&self, ly: i32) -> u32 {
        self.climate.gravity(self.origin.y + ly)
    }

    /// No air at a local row (the void): nothing burns.
    #[inline(always)]
    pub fn airless(&self, ly: i32) -> bool {
        self.climate.airless(self.origin.y + ly)
    }

    /// The temperature a material catches fire at, here: a living plant's
    /// rises with the land's wetness (`WET_IGNITION` °C more, soaked).
    #[inline(always)]
    pub fn ignites_at(&self, lx: i32, p: &crate::material::MatPhys) -> i32 {
        if p.living { p.ignites_at as i32 + (self.climate.wetness(self.origin.x + lx) * WET_IGNITION) as i32 } else { p.ignites_at as i32 }
    }

    /// How likely a material is to catch here, hot enough (1 = as its
    /// flammability says): a living plant less, the wetter it is.
    #[inline(always)]
    pub fn catch_share(&self, lx: i32, p: &crate::material::MatPhys) -> f32 {
        if p.living { 1.0 - WET_CATCH * self.climate.wetness(self.origin.x + lx) } else { 1.0 }
    }

    /// How readily flames reach a material here (1 = as its `spread` says): a
    /// living plant takes them less, the wetter it is (a quarter as well,
    /// soaked).
    #[inline(always)]
    pub fn spread_share(&self, lx: i32, p: &crate::material::MatPhys) -> f32 {
        if p.living { 1.0 - WET_SPREAD * self.climate.wetness(self.origin.x + lx) } else { 1.0 }
    }

    /// World-space centre of a local cell, for launching particles.
    pub fn centre(&self, lx: i32, ly: i32) -> [f32; 2] {
        [(self.origin.x + lx) as f32 + 0.5, (self.origin.y + ly) as f32 + 0.5]
    }

    pub fn emit(&mut self, p: Particle) {
        self.particles.push(p);
    }

    pub fn note_broken(&mut self, lx: i32, ly: i32) {
        self.broken.push(self.origin.offset(lx, ly));
    }

    pub fn request_explosion(&mut self, lx: i32, ly: i32, ex: ExplosionDef) {
        self.explosions.push((self.origin.offset(lx, ly), ex));
    }

    /// Publish accumulated dirty rects and flags to the chunks.
    fn finish(self) -> JobOutput {
        for s in 0..9 {
            let Some(c) = self.chunks[s] else { continue };
            // SAFETY: atomics; the chunk outlives the job.
            unsafe {
                (*c.next_dirty).include(self.dirty[s]);
                if self.touched & (1 << s) != 0 {
                    (*c.render_dirty).store(true, Relaxed);
                    (*c.modified).store(true, Relaxed);
                    (*c.save_dirty).store(true, Relaxed);
                    (*c.nav_dirty).store(true, Relaxed);
                }
                if self.touched_bg & (1 << s) != 0 {
                    (*c.bg_render_dirty).store(true, Relaxed);
                    (*c.modified).store(true, Relaxed);
                    (*c.save_dirty).store(true, Relaxed);
                    (*c.nav_dirty).store(true, Relaxed);
                }
            }
        }
        JobOutput { explosions: self.explosions, flashes: self.flashes, broken: self.broken, broken_bg: self.broken_bg, scorched_bg: self.scorched_bg, gone_bg: self.gone_bg, particles: self.particles, vapour: self.vapour }
    }
}

#[derive(Clone, Debug, Default)]
pub struct StepStats {
    /// Chunks that had anything to update.
    pub active_chunks: usize,
    /// Cells inside dirty rects (visited, not necessarily moved).
    pub visited_cells: usize,
    /// Explosions requested this tick (burning explosive materials).
    pub explosions: Vec<(CellPos, ExplosionDef)>,
    /// Gas cells that caught fire since the last tick, here and by edits
    /// with the original material, even after the flame moves or expires.
    pub flashed: Vec<(CellPos, MaterialId)>,
    /// Solid cells destroyed by the simulation this tick.
    pub broken: Vec<CellPos>,
    /// Particles the simulation emitted this tick (the world takes them).
    pub particles: Vec<Particle>,
    /// Background cells the simulation destroyed this tick.
    pub broken_bg: Vec<CellPos>,
    /// Leaves it burnt away this tick.
    pub scorched_bg: Vec<CellPos>,
    /// A tree's background cells it burnt away this tick, as they were.
    pub gone_bg: Vec<(CellPos, Cell)>,
    /// Every explosion applied since the last tick and at its start,
    /// whatever set it off (centre, radius, power): for screen shake and
    /// flashes, and for what bodies feel.
    pub detonated: Vec<(CellPos, i32, u8)>,
    /// Columns where vapour faded into the air this tick (the world feeds
    /// them to the clouds).
    pub vapour: Vec<i32>,
    /// Lightning that struck this tick (for the bolt, the flash, the thunder,
    /// and whoever stood there).
    pub lightning: Vec<Strike>,
    /// Wand lightning since the last tick (for the bolt and the flash).
    pub zaps: Vec<Zap>,
    /// Time spent this tick in: edits and detonations, cells, broken support
    /// checks, particles, bodies, weather (see `PHASES`).
    pub phases: [std::time::Duration; 6],
}

/// Names of `StepStats::phases`.
pub const PHASES: [&str; 6] = ["edits", "cells", "broken", "particles", "bodies", "weather"];

/// Wand lightning: from where it left the wand to where it landed, and
/// every cell it went through (the bolt, then its forks) to draw it by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zap {
    pub from: CellPos,
    pub to: CellPos,
    pub path: Vec<CellPos>,
    /// What it charged: every cell of what carries electricity (water,
    /// acid, ore) connected to where it ended.
    pub charged: Vec<CellPos>,
}

/// A lightning strike: down column `x` from `top` to the first cell it hit,
/// then (through a tree) on down to where it `earth`ed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strike {
    pub x: i32,
    pub top: i32,
    pub hit: CellPos,
    pub earth: CellPos,
    /// What it charged: struck into (or next to) water or anything else that
    /// carries electricity, all of it that's connected (`World::charge`).
    pub charged: Vec<CellPos>,
}

/// What one job reports back to the world.
#[derive(Default)]
struct JobOutput {
    explosions: Vec<(CellPos, ExplosionDef)>,
    flashes: Vec<(CellPos, MaterialId)>,
    broken: Vec<CellPos>,
    broken_bg: Vec<CellPos>,
    scorched_bg: Vec<CellPos>,
    gone_bg: Vec<(CellPos, Cell)>,
    particles: Vec<Particle>,
    vapour: Vec<i32>,
}

pub(crate) fn step_chunks(
    chunks: &mut FxHashMap<ChunkPos, Box<Chunk>>,
    mats: &MaterialTable,
    seed: u64,
    tick: u64,
    climate: Climate,
    wind: f32,
    wrap: Option<i32>,
) -> StepStats {
    let key = |p: ChunkPos| crate::world::wrap_key(p, wrap);
    let clock = tick as u8;
    let mut raws: FxHashMap<ChunkPos, ChunkRaw> = FxHashMap::default();
    raws.reserve(chunks.len());
    let mut passes: [Vec<(ChunkPos, Rect)>; 4] = Default::default();
    let mut in_pass: [rustc_hash::FxHashSet<ChunkPos>; 4] = Default::default();
    let mut stats = StepStats::default();

    for (pos, chunk) in chunks.iter_mut() {
        let rect = chunk.next_dirty.take().clamp_to_chunk();
        if !rect.is_empty() {
            stats.active_chunks += 1;
            stats.visited_cells += rect.area();
            passes[pos.parity()].push((*pos, rect));
            in_pass[pos.parity()].insert(*pos);
        }
        raws.insert(*pos, ChunkRaw::of(chunk));
    }

    // One job: a chunk's dirty rect, with its 3×3 hood.
    let run = |pos: ChunkPos, rect: Rect| -> JobOutput {
        let mut hood = Hood {
            chunks: std::array::from_fn(|s| {
                let (dx, dy) = (s as i32 % 3 - 1, s as i32 / 3 - 1);
                raws.get(&key(pos.offset(dx, dy))).copied()
            }),
            dirty: [Rect::EMPTY; 9],
            touched: 0,
            touched_bg: 0,
            mats,
            rng: Rng::seeded(&[seed, tick, pos.x as u64, pos.y as u64]),
            clock,
            tick,
            origin: pos.origin(),
            climate,
            explosions: Vec::new(),
            flashes: Vec::new(),
            broken: Vec::new(),
            particles: Vec::new(),
            broken_bg: Vec::new(),
            scorched_bg: Vec::new(),
            gone_bg: Vec::new(),
            vapour: Vec::new(),
            wind,
            pressure: [None; 2],
            busy: [(-2, 0), (2, 0), (0, -2), (0, 2)].map(|(dx, dy)| in_pass[pos.parity()].contains(&key(pos.offset(dx, dy)))),
        };
        update_rect(&mut hood, rect);
        hood.finish()
    };
    // Each job's output, by its place in its pass (so the lists come out in
    // the same order however the jobs were shared out).
    let outputs: [Vec<std::sync::Mutex<Option<JobOutput>>>; 4] = std::array::from_fn(|k| (0..passes[k].len()).map(|_| std::sync::Mutex::new(None)).collect());
    // Each pass's jobs in parallel, the biggest first (a pass ends when its
    // slowest job does), one job a task so they share out evenly.
    for k in 0..4 {
        let mut order: Vec<usize> = (0..passes[k].len()).collect();
        order.sort_by_key(|&j| std::cmp::Reverse(passes[k][j].1.area()));
        order.par_iter().with_max_len(1).for_each(|&j| {
            let (pos, rect) = passes[k][j];
            *outputs[k][j].lock().unwrap() = Some(run(pos, rect));
        });
    }
    // In job order, so the lists are deterministic.
    for pass in outputs {
        for out in pass.into_iter().filter_map(|o| o.into_inner().unwrap()) {
            stats.explosions.extend(out.explosions);
            stats.flashed.extend(out.flashes);
            stats.broken.extend(out.broken);
            stats.particles.extend(out.particles);
            stats.broken_bg.extend(out.broken_bg);
            stats.scorched_bg.extend(out.scorched_bg);
            stats.gone_bg.extend(out.gone_bg);
            stats.vapour.extend(out.vapour);
        }
    }
    stats
}

fn update_rect(h: &mut Hood, r: Rect) {
    // Bottom-up so falling cells land in rows already visited; alternate the
    // horizontal direction per row and tick so nothing drifts one way.
    for y in r.min_y..=r.max_y {
        let left_to_right = (y as u64 + h.tick) & 1 == 0;
        for i in 0..=(r.max_x - r.min_x) {
            let x = if left_to_right { r.min_x + i } else { r.max_x - i };
            let b = h.get_bg(x, y).expect("centre chunk is loaded");
            if b.flags & flags::BURNING != 0 || b.heat != 0 {
                rules::background(h, x, y, b);
            }
            let c = h.get(x, y).expect("centre chunk is loaded");
            if !h.mats.phys(c.material).active && c.flags & (flags::LOOSE | flags::BURNING) == 0 && c.heat == 0 {
                continue;
            }
            if c.clock == h.clock {
                // Moved here earlier this tick, or a stale clock from 256·k
                // ticks ago (the byte wraps). Either way: look again next tick,
                // or a still-busy cell could put its region to sleep.
                h.wake(x, y);
                continue;
            }
            rules::update_cell(h, x, y, c);
        }
    }
}
