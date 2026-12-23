//! The cell world inside Bevy: owns the simulation, steps it on the fixed
//! tick, streams chunks around every `ChunkLoader`, and hot-reloads materials.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use platypus_sim::store::ChunkStore;
use platypus_sim::{CHUNK, CellPos, ChunkPos, MaterialTable, StepStats, Weather, World, WorldEdit};
use platypus_worldgen::ChunkGenerator;
use rayon::prelude::*;

use crate::data::Watched;
use crate::fx::{Explosion, Lightning};

/// Ticks per second of the simulation and all gameplay (SPEC §3.3).
pub const TICK_HZ: f64 = 60.0;

pub struct WorldPlugin {
    pub seed: u64,
    pub materials: Arc<MaterialTable>,
    /// Watched for hot reload.
    pub materials_path: PathBuf,
    pub generator: Arc<dyn ChunkGenerator>,
}

/// Runs in `FixedUpdate`, in this order. Gameplay plugins put their systems
/// in the matching set instead of ordering against each other's internals.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum TickSet {
    /// Read input / AI, produce intents and `WorldEdit`s.
    Intent,
    /// Move bodies against the grid.
    Bodies,
    /// Apply queued edits and step the cells.
    Cells,
}

#[derive(Resource)]
pub struct SimWorld {
    pub world: World,
    pub generator: Arc<dyn ChunkGenerator>,
    pub store: ChunkStore,
}

impl SimWorld {
    pub fn new(seed:u64, mats:Arc<MaterialTable>, generator:Arc<dyn ChunkGenerator>) -> Self {
        let mut world = World::new(seed, mats);
        world.set_climate(generator.climate());
        // (A world that loops: walk off one edge and you're back at the
        // other.)
        world.set_wrap(generator.wraps());
        if let Some((y0, height)) = generator.cloud_band() {
            let (lo, hi) = generator.bounds();
            let width = (hi.x - lo.x + 1) * CHUNK;
            world.set_weather(Weather::new(seed, width, y0, height).rain_from(generator.rain_from().unwrap_or(y0 + height)).over_ground(|x| generator.surface_hint(x)));
            world.seed_roofs(generator.rain_roofs());
        }
        Self { world, generator, store: ChunkStore::default() }
    }

    pub fn materials(&self) -> &Arc<MaterialTable> {
        self.world.materials()
    }

    pub fn queue(&mut self, edit: WorldEdit) {
        self.world.queue_edit(edit);
    }
}

/// Keeps the chunks under a rectangle loaded (camera, each co-op player).
#[derive(Component, Clone, Copy, Debug)]
pub struct ChunkLoader {
    /// Half-size of the area that must be loaded, in cells.
    pub half_extent: Vec2,
}

/// Timings for the debug HUD and the scenario runner.
#[derive(Resource, Default)]
pub struct SimMetrics {
    pub last: StepStats,
    pub tick_time: Duration,
    /// Exponential moving average of `tick_time`.
    pub tick_time_avg: Duration,
    pub loaded_this_frame: usize,
    /// In-bounds cells of the loader rectangles, counted in chunks.
    pub coverage: (usize, usize),
    pub stream_time: Duration,
}

#[derive(Resource)]
struct MaterialsSource(Watched);

/// Chunks beyond the loaded area that stay loaded, so turning around is free.
const UNLOAD_HYSTERESIS: i32 = 2;
/// Cap on chunks generated per frame, so a teleport doesn't stall a frame.
const MAX_LOADS_PER_FRAME: usize = 108;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(TICK_HZ))
            .insert_resource(SimWorld::new(self.seed, self.materials.clone(), self.generator.clone()))
            .insert_resource(MaterialsSource(Watched::new(self.materials_path.clone())))
            .init_resource::<SimMetrics>()
            .init_resource::<FreshChunks>()
            .init_resource::<LoadedChunks>()
            .init_resource::<Generating>()
            .configure_sets(FixedUpdate, (TickSet::Intent, TickSet::Bodies, TickSet::Cells).chain())
            .add_systems(FixedUpdate, (sweep_specks, step_cells).chain().in_set(TickSet::Cells))
            .add_systems(Startup, cap_catch_up)
            .add_systems(PreUpdate, (stream_chunks, gather).chain())
            .add_systems(Update, hot_reload_materials);
    }
}

/// A slow frame is made up with at most this many ticks: past that the
/// world runs a little slow for a moment instead (each catching-up tick
/// making the next frame slower still, the frame rate would fall through
/// the floor).
const CATCH_UP_TICKS: f64 = 2.0;

fn cap_catch_up(mut virt: ResMut<Time<bevy::time::Virtual>>) {
    virt.set_max_delta(Duration::from_secs_f64(CATCH_UP_TICKS / TICK_HZ));
}

pub(crate) fn step_cells(
    mut sim: ResMut<SimWorld>,
    mut metrics: ResMut<SimMetrics>,
    mut fx: MessageWriter<Explosion>,
    mut bolts: MessageWriter<Lightning>,
    mut zaps: MessageWriter<crate::fx::Zapped>,
) {
    let t = Instant::now();
    metrics.last = sim.world.step();
    for s in std::mem::take(&mut metrics.last.lightning) {
        bolts.write(Lightning(s));
    }
    for &(p, radius, power) in &metrics.last.detonated {
        fx.write(Explosion { at: Vec2::new(p.x as f32 + 0.5, p.y as f32 + 0.5), radius: radius as f32, power: power as f32 });
    }
    for z in std::mem::take(&mut metrics.last.zaps) {
        zaps.write(crate::fx::Zapped(z));
    }
    metrics.tick_time = t.elapsed();
    #[cfg(feature = "spikes")]
    if metrics.tick_time.as_secs_f32() > 0.004 {
        let phases: Vec<String> = platypus_sim::PHASES.iter().zip(metrics.last.phases).map(|(n, d)| format!("{n} {:.1}", d.as_secs_f32() * 1000.0)).collect();
        info!("slow tick {:.1} ms: {} (active {}, particles {})", metrics.tick_time.as_secs_f32() * 1000.0, phases.join(", "), metrics.last.active_chunks, sim.world.particles().len());
    }
    metrics.tick_time_avg = metrics.tick_time_avg.mul_f64(0.95) + metrics.tick_time.mul_f64(0.05);
}

/// Load what any loader needs, unload what nobody needs (writing modified
/// chunks to the store). Co-op: the loaded set is the union over players.
/// What the chunks generated this frame (not loaded from the store) start
/// with besides cells: chests, a crypt's guards.
#[derive(Resource, Default)]
pub struct FreshChunks(pub Vec<(platypus_sim::CellPos, platypus_worldgen::Spawn)>);

/// The chunks loaded this frame: from the store (true) or generated; and
/// those put in the store.
#[derive(Resource, Default)]
pub struct LoadedChunks(pub Vec<(ChunkPos, bool)>, pub Vec<ChunkPos>);

/// Chunks being generated off the frame, on the async pool
/// (`stream_chunks`).
#[derive(Resource, Default)]
pub struct Generating {
    tasks: std::collections::HashMap<ChunkPos, bevy::tasks::Task<Made>>,
    /// Done, waiting their turn to go in (`INSERT_MOST` a frame).
    ready: Vec<Made>,
}

type Made = (platypus_sim::Chunk, Vec<(platypus_sim::CellPos, platypus_worldgen::Spawn)>);

/// The part of a loader's reach generated in the frame if it's missing (a
/// start, a jump across the world): about what's on screen. The rest, out
/// of sight, is generated off the frame and put in when it's done.
const URGENT: f32 = 0.65;
/// Chunks generating off the frame at once, at most.
const GENERATING_MOST: usize = 96;
/// Chunks generated off the frame put in the world a frame, at most: each
/// new chunk is stepped whole once, and its light read, so a batch landing
/// at once was a spike of its own.
const INSERT_MOST: usize = 12;

/// Cells of weather simulated beyond the loaded chunks, either side.
const WEATHER_MARGIN: i32 = 2_304;

/// Specks about the player looked at, a few tiles a tick (`World::sweep_specks`):
/// a lone solid hanging in the air falls.
fn sweep_specks(mut sim: ResMut<SimWorld>, player: Query<&crate::creatures::Kinematics, With<crate::creatures::player::LocalPlayer>>) {
    let Ok(k) = player.single() else { return };
    sim.world.sweep_specks(CellPos::from_world(k.body.pos.x, k.body.pos.y), (720, 420));
}

fn stream_chunks(
    mut sim: ResMut<SimWorld>,
    mut metrics: ResMut<SimMetrics>,
    mut fresh: ResMut<FreshChunks>,
    mut loaded: ResMut<LoadedChunks>,
    mut generating: ResMut<Generating>,
    loading: Option<Res<crate::title::Loading>>,
    loaders: Query<(&GlobalTransform, &ChunkLoader)>,
) {
    loaded.0.clear();
    loaded.1.clear();
    let t = Instant::now();
    let rects: Vec<(IVec2, IVec2)> = loaders
        .iter()
        .map(|(tf, l)| {
            let c = tf.translation().truncate();
            let lo = ((c - l.half_extent) / CHUNK as f32).floor().as_ivec2() - IVec2::ONE;
            let hi = ((c + l.half_extent) / CHUNK as f32).floor().as_ivec2() + IVec2::ONE;
            (lo, hi)
        })
        .collect();
    if rects.is_empty() {
        return;
    }
    // (What the world reports, it reports round the first loader: the
    // camera.)
    if let Some((tf, l)) = loaders.iter().next() {
        sim.world.set_focus(tf.translation().x.floor() as i32);
        let y = tf.translation().y;
        sim.world.set_view((y + l.half_extent.y).ceil() as i32, (y - l.half_extent.y).floor() as i32);
    }
    // Round a wrapping world, chunks are kept as stored (x in 0 … its
    // width); a loader's reach, wherever it is, finds them there.
    let laps = sim.world.wraps().map(|w| w / CHUNK);
    let canon = |p: ChunkPos| laps.map_or(p, |n| ChunkPos::new(p.x.rem_euclid(n), p.y));
    // (The copy of a stored chunk at or past a rect's left edge.)
    let past = |p: ChunkPos, left: i32| laps.map_or(p.x, |n| left + (p.x - left).rem_euclid(n));
    let urgent: Vec<(IVec2, IVec2)> = loaders
        .iter()
        .map(|(tf, l)| {
            let c = tf.translation().truncate();
            (((c - l.half_extent * URGENT) / CHUNK as f32).floor().as_ivec2(), ((c + l.half_extent * URGENT) / CHUNK as f32).floor().as_ivec2())
        })
        .collect();
    let in_sight = |p: ChunkPos| urgent.iter().any(|(lo, hi)| past(p, lo.x) <= hi.x && p.y >= lo.y && p.y <= hi.y);
    let wanted = |p: ChunkPos, pad: i32| {
        rects.iter().any(|(lo, hi)| past(p, lo.x - pad) <= hi.x + pad && p.y >= lo.y - pad && p.y <= hi.y + pad)
    };
    // The weather is simulated over the players and a good way round them
    // (clouds are seen far off); the rest of the world's waits.
    let (x0, x1) = rects.iter().fold((i32::MAX, i32::MIN), |(a, b), (lo, hi)| (a.min(lo.x * CHUNK), b.max((hi.x + 1) * CHUNK)));
    if let Some(w) = sim.world.weather_mut() {
        w.set_window(x0 - WEATHER_MARGIN, x1 + WEATHER_MARGIN);
    }

    // Unload.
    let stale: Vec<ChunkPos> =
        sim.world.chunks().map(|c| c.pos).filter(|&p| !wanted(p, UNLOAD_HYSTERESIS)).collect();
    for pos in stale {
        if let Some(chunk) = sim.world.remove_chunk(pos)
            && chunk.is_modified()
        {
            sim.store.put(&chunk);
            loaded.1.push(pos);
        }
    }

    // Load, nearest to a loader first.
    let mut missing: Vec<(i32, ChunkPos)> = Vec::new();
    let (mut present, mut required) = (0,0);
    for (lo, hi) in &rects {
        let mid = (*lo + *hi) / 2;
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let p = canon(ChunkPos::new(x, y));
                if !sim.generator.in_bounds(p) { continue; }
                required += 1;
                if sim.world.is_loaded(p) { present += 1; continue; }
                if !generating.tasks.contains_key(&p) && !generating.ready.iter().any(|(c, _)| c.pos == p) {
                    missing.push(((IVec2::new(x, y) - mid).length_squared(), p));
                }
            }
        }
    }
    metrics.coverage = (present, required);
    missing.sort_unstable();
    missing.dedup_by_key(|(_, p)| *p);
    missing.truncate(MAX_LOADS_PER_FRAME);
    metrics.loaded_this_frame = missing.len();

    let sim = &mut *sim;
    let from_store: Vec<_> = missing.iter().filter_map(|(_, p)| sim.store.take(*p)).collect();
    let generator = sim.generator.clone();
    // What's on screen (or nearly) now; the rest off the frame (walking into
    // new land, generating it in the frame took 20-40 ms a column: a
    // stutter every second or two).
    let (now, later): (Vec<ChunkPos>, Vec<ChunkPos>) = missing.iter().map(|(_, p)| *p).filter(|p| !from_store.iter().any(|c| c.pos == *p)).partition(|p| loading.is_none() && in_sight(*p));
    let mut generated: Vec<_> = now.par_iter().map(|p| generator.generate_with_spawns(*p)).collect();
    let pool = bevy::tasks::AsyncComputeTaskPool::get();
    for p in later {
        if generating.tasks.len() >= GENERATING_MOST {
            break;
        }
        let generator = generator.clone();
        generating.tasks.insert(p, pool.spawn(async move { generator.generate_with_spawns(p) }));
    }
    // Those done since: in line to go in, if still wanted (gone out of reach
    // meanwhile: dropped; it's made again if it's wanted again); a few a
    // frame, nearest a loader first.
    let g8 = &mut *generating;
    let done: Vec<ChunkPos> = g8.tasks.iter_mut().filter_map(|(p, task)| bevy::tasks::block_on(bevy::tasks::poll_once(task)).map(|g| { g8.ready.push(g); *p })).collect();
    for p in done {
        g8.tasks.remove(&p);
    }
    g8.ready.retain(|(c, _)| wanted(c.pos, UNLOAD_HYSTERESIS) && !sim.world.is_loaded(c.pos));
    let near = |p: ChunkPos| rects.iter().map(|(lo, hi)| (IVec2::new(past(p, lo.x), p.y) - (*lo + *hi) / 2).length_squared()).min().unwrap_or(0);
    g8.ready.sort_by_key(|(c, _)| std::cmp::Reverse(near(c.pos)));
    for _ in 0..INSERT_MOST {
        match g8.ready.pop() {
            Some(g) => generated.push(g),
            None => break,
        }
    }
    generated.retain(|(c, _)| !sim.world.is_loaded(c.pos));
    let (generated, spawns): (Vec<_>, Vec<_>) = generated.into_iter().unzip();
    // (Where the chunk's stored: round a wrapping world, `world_spawns`
    // puts each where it's seen.)
    fresh.0 = spawns.into_iter().flatten().collect();
    loaded.0 = from_store.iter().map(|c| (c.pos, true)).chain(generated.iter().map(|c| (c.pos, false))).collect();
    for chunk in from_store.into_iter().chain(generated) {
        sim.world.insert_chunk(chunk);
    }
    metrics.stream_time = t.elapsed();
}

/// Round a wrapping world: whatever's kept a lap away from the players (a
/// station, a chest or a light put down on an earlier lap, a save's things
/// loaded as stored) is moved to the copy of where it is nearest them, so
/// it's there when they come by.
fn gather(
    sim: Res<SimWorld>,
    mut bodies: Query<(&mut crate::creatures::Kinematics, Option<&mut Transform>)>,
    mut lights: Query<(&mut crate::hands::lights::PlacedLight, &mut Transform), Without<crate::creatures::Kinematics>>,
    mut drifters: Query<&mut crate::drift::Drifter>,
) {
    let Some(w) = sim.world.wraps() else { return };
    let (focus, half) = (sim.world.focus() as f32, w as f32 / 2.0);
    let shift = |x: f32| if (x - focus).abs() > half { sim.world.near_f(x) - x } else { 0.0 };
    for (mut k, tf) in &mut bodies {
        let d = shift(k.body.pos.x);
        if d != 0.0 {
            k.body.pos.x += d;
            k.prev_pos.x += d;
            if let Some(mut tf) = tf {
                tf.translation.x += d;
            }
        }
    }
    for mut d in &mut drifters {
        let dx = shift(d.pos.x);
        if dx != 0.0 {
            d.shift(dx);
        }
    }
    for (mut l, mut tf) in &mut lights {
        let d = shift(l.at.x);
        if d != 0.0 {
            l.at.x += d;
            tf.translation.x += d;
        }
    }
}

/// Edit `materials.ron` while the game runs; ids stay stable, errors are
/// logged and the old table is kept.
fn hot_reload_materials(mut src: ResMut<MaterialsSource>, mut sim: ResMut<SimWorld>) {
    if !src.0.changed() {
        return;
    }
    let text = match std::fs::read_to_string(src.0.path()) {
        Ok(t) => t,
        Err(e) => return warn!("materials: {e}"),
    };
    match sim.world.materials().reload_from_ron(&text) {
        Ok(table) => {
            info!("materials reloaded ({} materials)", table.len());
            sim.world.set_materials(Arc::new(table));
        }
        Err(e) => warn!("materials not reloaded: {e}"),
    }
}
