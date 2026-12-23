//! Two textures per loaded chunk: the background layer (dimmed, behind) and
//! the playfield (SPEC §4). A chunk re-colours only when its cells changed.
//!
//! Grass is drawn separately on top of a cached base image, shifted sideways
//! by wind and by `FoliageSprings` that creatures excite as they move through.
//! That sway is purely visual: the cells never move, so it costs the
//! simulation nothing.
//!
//! Leaves (background) don't sway for now. A crown has to move as one piece
//! or it tears, and one offset for every crown on screen looks mechanical;
//! doing it well needs to know which tree a leaf belongs to, which trees get
//! when they become bodies that can be felled.

use bevy::asset::RenderAssetUsages;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use platypus_sim::cell::flags;
use platypus_sim::{CHUNK, Cell, CellPos, ChunkPos, Climate, Kind, MaterialId, MaterialTable};

use crate::creatures::Kinematics;
use crate::camera::MainCamera;
use crate::world::{ChunkLoader, SimWorld};
use rayon::prelude::*;

mod geology;
mod relief;

pub struct ChunkRenderPlugin;

pub const SKY_COLOR: Color = Color::srgb(0.42, 0.66, 0.92);
pub const Z_BACKGROUND: f32 = -1.0;
pub const Z_WORLD: f32 = 0.0;

const N: usize = CHUNK as usize;
/// Plant sway is recomposed at this rate (Hz).
const SWAY_HZ: f32 = 30.0;

/// Marks the sprites that show a chunk.
#[derive(Component)]
pub struct ChunkSprite;

/// A cell of a slung web: where it is in the chunk, its colour.
#[derive(Clone, Copy)]
struct WebPx {
    x: u8,
    y: u8,
    rgba: [u8; 4],
}

/// One plant pixel: where it is in the chunk, its colour, and how far it is
/// above its root (more height, more sway).
#[derive(Clone, Copy)]
struct PlantPx {
    x: u8,
    y: u8,
    rgba: [u8; 4],
    lift: u8,
}

/// A cell of a still liquid's surface (air over it, more of it under it):
/// where it is in the chunk, its colour, how many cells of air are over it
/// and of liquid under it (each up to `WAVE_MOST`: how far a wave may lift
/// or sink it there).
#[derive(Clone, Copy)]
struct SurfPx {
    x: u8,
    y: u8,
    rgba: [u8; 4],
    room: u8,
    depth: u8,
    cave_water: bool,
}

/// A gas cell drawn softly in `compose` with feathered edges and billowing drift
/// so underground gas pockets look atmospheric and light-catching instead of blocky.
#[derive(Clone, Copy)]
struct GasPx {
    x: u8,
    y: u8,
    rgb: [u8; 3],
    /// 1 = outer air-bordering fringe, 2 = near edge, 3..4 = interior cloud.
    depth: u8,
    /// Extra density from material opacity (smoke/thick fumes stay fuller).
    dense: u8,
    look: GasLook,
    lower_edge: bool,
}

#[derive(Clone, Copy)]
enum GasLook {
    Other,
    Firedamp,
    Methane,
    FlashFire(u8),
}

impl GasPx {
    fn colour(&self, x: i32, y: i32, t: f32, swirl: f32, fog: f32) -> [u8; 4] {
        let [r, g, b] = self.rgb;
        let (u, v) = (x as f32, y as f32);
        match self.look {
            GasLook::Firedamp => {
                // Long, thin silver streamers with spaces between them.
                let strand = (v * 0.57 + 3.1 * swirl + (u * 0.085 + t * 1.1).sin() - t * 0.65).sin();
                let lace = (0.5 + 0.5 * strand).powi(4) * (0.32 + swirl);
                let alpha = fog * 0.38 + 12.0 + 91.0 * lace;
                [r.saturating_sub(20), g.saturating_add((lace * 34.0) as u8), b.saturating_add(34), alpha as u8]
            }
            GasLook::Methane => {
                // Dense oily folds. A breathing amber edge remains visible
                // on small pockets even when the core is too thin to show.
                let pulse = 0.5 + 0.5 * (t * 3.4 + u * 0.06).sin();
                let rim = if self.lower_edge { 0.70 + pulse * 0.30 } else if self.depth == 1 { 0.36 } else { 0.0 };
                let fleck = relief::grain(x, y - (t * 3.0) as i32) < 4;
                if fleck && swirl > 0.56 {
                    return [255, 218, 109, 235];
                }
                let k = 0.66 + 0.44 * swirl;
                [(r as f32 * k + 130.0 * rim) as u8, (g as f32 * k + 68.0 * rim) as u8,
                 (b as f32 * k + 18.0 * rim) as u8, (fog + 60.0 + rim * 90.0).min(227.0) as u8]
            }
            GasLook::FlashFire(life) => {
                let front = (life as f32 / 6.0).min(1.0);
                [(r as f32 * front) as u8, (g as f32 * (0.5 + 0.5 * front)) as u8, 255, (40.0 + front * 193.0) as u8]
            }
            GasLook::Other => {
                let glint = swirl > 0.84 && ((x.wrapping_mul(31) ^ y.wrapping_mul(17) ^ (t * 4.0) as i32) & 7) == 0;
                let boost = if glint { 42 } else { (swirl * 18.0) as u8 };
                [r.saturating_add(boost), g.saturating_add(boost), b.saturating_add(boost / 2), fog.clamp(14.0, 215.0) as u8]
            }
        }
    }
}

struct Layer {
    entity: Entity,
    image: Handle<Image>,
    /// RGBA without plants or animated gas (texture row order: row 0 = top).
    base: Vec<u8>,
    plants: Vec<PlantPx>,
    /// A slung web's cells: drawn off their places as it swings (webs.rs).
    webs: Vec<WebPx>,
    /// A pool's top cells (`SurfPx`): its waves are drawn off them.
    surface: Vec<SurfPx>,
    /// Volumetric feathered gas cells (`GasPx`): animated with billowing drift in `compose`.
    gas: Vec<GasPx>,
    /// Cells that shed motes (`MaterialDef::motes`).
    glints: Vec<Glint>,
    faces: Vec<relief::Face>,
    /// This frame's picture, composed off the main thread, then copied
    /// into the image (`sync_chunks`).
    out: Vec<u8>,
    /// Composed this frame: to be copied in.
    composed: bool,
}

/// A cell that sheds glowing motes (spores).
#[derive(Clone, Copy)]
struct Glint {
    x: u8,
    y: u8,
    rgb: [u8; 3],
}

/// A mote: a little light over the dark, drifting up for a moment.
#[derive(Component)]
struct Sparkle {
    age: f32,
    life: f32,
    vel: Vec2,
    rgb: [f32; 3],
}

/// Motes draw over the light (they're lights themselves).
const Z_SPARKLES: f32 = 16.0;
/// At most this many at once.
const MAX_SPARKLES: usize = 160;

struct ChunkGfx {
    front: Layer,
    back: Layer,
    /// Where it's drawn: round a wrapping world, the copy of the chunk
    /// nearest the players (`World::near_chunk`), moved when that changes.
    at: ChunkPos,
    /// Its aerolite (a sky island's underside), if any: the box round it
    /// (cells in the chunk, low and high corners), for its shimmer.
    aero: Option<(IVec2, IVec2)>,
    /// What's solid in front, a bit a cell (a row a word): the background's
    /// shading (`occlusion`) is only redone when it changes, not every time
    /// blood or a spark dirties the front.
    solid: Vec<u64>,
    /// The drifters' cells in it, left out (`drift::Drifting`: they're drawn
    /// themselves, gliding): redrawn when they change.
    hidden: Option<[u64; N]>,
    /// Drawn at least once (off screen after that, it waits).
    drawn: bool,
}

/// The box round a chunk's aerolite (cells in it), if it has enough to
/// shimmer.
fn aerolite_box(cells: &[Cell], aerolite: Option<MaterialId>) -> Option<(IVec2, IVec2)> {
    let id = aerolite?;
    let (mut lo, mut hi, mut n) = (IVec2::MAX, IVec2::MIN, 0);
    for (i, c) in cells.iter().enumerate() {
        if c.material == id {
            let p = IVec2::new(i as i32 % CHUNK, i as i32 / CHUNK);
            (lo, hi, n) = (lo.min(p), hi.max(p), n + 1);
        }
    }
    (n >= AEROLITE_SHIMMERS).then_some((lo, hi))
}

/// A chunk's solid front cells, a bit a cell.
fn solid_mask(front: &[Cell], mats: &MaterialTable) -> Vec<u64> {
    (0..N)
        .map(|y| {
            (0..N).fold(0u64, |m, x| {
                let c = front[y * N + x];
                m | (((!c.is_air() && matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder)) as u64) << x)
            })
        })
        .collect()
}

#[derive(Resource, Default)]
struct ChunkGfxs(HashMap<ChunkPos, ChunkGfx>);

/// The aerolite in view, a patch an island (the boxes round it, world
/// cells, low and high corners, merged where they touch): space bends
/// under each (`magic::field::show`, the warp pass).
#[derive(Resource, Default)]
pub struct Aerolite(pub Vec<(Vec2, Vec2)>);

/// Aerolite cells in a chunk, at least, for it to shimmer.
const AEROLITE_SHIMMERS: usize = 24;

/// Springs that bend foliage, one per 2×8-cell tile, created where creatures
/// move and removed once they settle. Displacement is in cells.
#[derive(Resource, Default)]
pub struct FoliageSprings {
    springs: HashMap<(i32, i32), Spring>,
}

#[derive(Clone, Copy, Default)]
struct Spring {
    disp: f32,
    vel: f32,
}

const SPRING_COL_BITS: i32 = 1;
const SPRING_ROW_BITS: i32 = 3;

/// Bodies part the foliage within this of a player (cells).
const FOLIAGE_NEAR: f32 = 700.0;

impl FoliageSprings {
    fn disp(&self, x: i32, y: i32) -> f32 {
        self.springs.get(&(x >> SPRING_COL_BITS, y >> SPRING_ROW_BITS)).map_or(0.0, |s| s.disp)
    }
}

/// Waves on still liquid, for the eye only (the cells never move, as the
/// grass's sway): a spring a column of a pool's surface, each pulled level
/// and toward its neighbours' height, so what disturbs one runs along the
/// surface as a wave, comes back off the pool's ends, and dies away. Made
/// where bodies go into or through the surface, dropped once settled.
/// Heights in cells.
///
/// A column's spring is kept by its column and the band of rows its
/// surface is in (`WAVE_BAND`), and found from a row or two off (`WAVE_OFF`):
/// a splash takes the top cells off a pool and they come back, and the
/// wave stays the surface's as it does.
#[derive(Resource, Default)]
pub struct WaterWaves {
    springs: HashMap<(i32, i32), Wave>,
}

/// A column's wave: how far it's lifted (cells), how fast it's moving, and
/// the row its surface was last seen in.
#[derive(Clone, Copy)]
struct Wave {
    disp: f32,
    vel: f32,
    row: i32,
}

/// A wave lifts or sinks a surface at most this far (cells).
const WAVE_MOST: u8 = 5;
/// How hard a column's pulled toward its neighbours (a wave runs at the
/// root of this, cells a second), pulled level, slowed, and viscously
/// smoothed against its neighbours so 1-pixel spikes never form.
const WAVE_TENSION: f32 = 1550.0;
const WAVE_LEVEL: f32 = 3.0;
const WAVE_DAMP: f32 = 1.0;
const WAVE_VISC: f32 = 2.5;
/// A wave spreads to the next column while it's at least this high.
const WAVE_SPREADS: f32 = 0.12;
/// At most this many columns waving at once.
const WAVE_COLUMNS: usize = 6_000;
/// Rows to a band (a power of two), and how far off its row a surface is
/// still the same one (cells).
const WAVE_BAND: i32 = 4;
const WAVE_OFF: i32 = 4;

impl WaterWaves {
    /// How far past a body's sides it stirs the surface (cells).
    const REACH: f32 = 10.0;
    /// The fastest kicks leave a column (cells a second).
    const KICK_MOST: f32 = 90.0;

    /// The key of the wave on the surface at (or a little off) row `y` of
    /// column `x`, if there's one.
    fn key(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        [0, WAVE_OFF, -WAVE_OFF].into_iter().map(|d| (x, (y + d) >> WAVE_BAND)).find(|k| self.springs.get(k).is_some_and(|w| (w.row - y).abs() <= WAVE_OFF))
    }

    fn disp(&self, x: i32, y: i32) -> f32 {
        self.key(x, y).map_or(0.0, |k| self.springs[&k].disp)
    }

    /// How far (cells) the surface at row `y` of column `x` is drawn
    /// lifted (or sunk): horizontally smoothed wave (eliminates 1-pixel
    /// surface spikes!) plus a gentle chop in wind.
    fn lift(&self, x: i32, y: i32, sway: &Sway) -> i32 {
        let smooth = 0.22 * self.disp(x - 1, y) + 0.56 * self.disp(x, y) + 0.22 * self.disp(x + 1, y);
        let chop = (sway.t * 1.7 + x as f32 * 0.16).sin() * (sway.t * 0.9 - x as f32 * 0.11).sin() * (0.18 + 0.45 * sway.wind.abs());
        (smooth + chop).round() as i32
    }

    /// Where the top of the liquid in column `x` is drawn this frame,
    /// looking from row `from` down to `to`: the height of its upper edge
    /// (cells), its waves and all, as `compose` draws it. None: no liquid
    /// under air there. (For what's drawn over the water to keep to its
    /// surface: the sky mirrored in it.)
    pub fn drawn_top(&self, world: &platypus_sim::World, mats: &MaterialTable, x: i32, from: i32, to: i32, t: f32) -> Option<i32> {
        let liquid = |c: Cell| !c.is_air() && mats.phys(c.material).kind == Kind::Liquid;
        let mut over = world.get(CellPos::new(x, from + 1))?;
        for y in (to..=from).rev() {
            let c = world.get(CellPos::new(x, y))?;
            if liquid(c) && over.is_air() {
                let most = WAVE_MOST as i32;
                let depth = (1..=most).take_while(|k| world.get(CellPos::new(x, y - k)).is_some_and(|b| b.material == c.material)).count() as i32;
                // (As `rebuild` takes a pool's top cells.)
                if c.vy != 0 || c.flags & flags::HELD != 0 || depth == 0 {
                    return Some(y + 1);
                }
                let room = (1..=most).take_while(|k| world.get(CellPos::new(x, y + k)).is_some_and(|a| a.is_air())).count() as i32;
                let d = self.lift(x, y, &Sway { t, wind: world.wind() });
                return Some(y + 1 + d.clamp(-depth, room));
            }
            over = c;
        }
        None
    }

    /// A body at a surface: where it's going down through it the surface
    /// is pushed down by it (coming up, lifted), and moving along it a
    /// bow wave is pushed up ahead of it and a trough left behind.
    /// `surface`: the surface's row in a column, if there's one by the body.
    fn push(&mut self, pos: Vec2, half: f32, vel: Vec2, dt: f32, surface: impl Fn(i32) -> Option<i32>) {
        if vel.length_squared() < 100.0 {
            return;
        }
        // (Well past its sides: a body shoulders the liquid out of its own
        // columns, so the surface it stirs is what's beside it.)
        let reach = half + Self::REACH;
        for x in (pos.x - reach) as i32..=(pos.x + reach) as i32 {
            let Some(y) = surface(x) else { continue };
            let dx = x as f32 + 0.5 - pos.x;
            let close = (1.0 - (dx.abs() - half).max(0.0) / Self::REACH).clamp(0.0, 1.0);
            let along = (dx * vel.x).signum() * (vel.x.abs() * 0.08).min(4.0);
            let most = WAVE_MOST as f32;
            let target = ((vel.y * 0.14).clamp(-most, most) + along).clamp(-most, most) * close;
            let k = self.key(x, y).unwrap_or((x, y >> WAVE_BAND));
            let s = self.springs.entry(k).or_insert(Wave { disp: 0.0, vel: 0.0, row: y });
            s.row = y;
            s.vel += (target - s.disp) * 760.0 * close * dt;
        }
    }

    /// Something small through the surface at column `x`, row `row` (a
    /// drop landing, an arrow, a bolt): that column kicked `by` (cells a
    /// second; down is negative).
    fn kick(&mut self, x: i32, row: i32, by: f32) {
        if self.springs.len() >= WAVE_COLUMNS {
            return;
        }
        let k = self.key(x, row).unwrap_or((x, row >> WAVE_BAND));
        let s = self.springs.entry(k).or_insert(Wave { disp: 0.0, vel: 0.0, row });
        s.row = row;
        s.vel = (s.vel + by).clamp(-Self::KICK_MOST, Self::KICK_MOST);
    }

    /// The springs a step on: each toward its neighbours and toward level.
    /// A neighbour that isn't waving counts as level if there's surface
    /// there (`surface`: its row, by a column and about what row; the wave
    /// spreads to it), else as this one's own height (the pool's end: the
    /// wave comes back off it).
    fn relax(&mut self, dt: f32, surface: impl Fn(i32, i32) -> Option<i32>) {
        // Clamp substep dt so frame hitches never excite Nyquist sawtooth spikes!
        let dt = dt.min(1.0 / 60.0);
        let mut spread: Vec<(i32, i32)> = Vec::new();
        let old: Vec<((i32, i32), Wave)> = self.springs.iter().map(|(k, s)| (*k, *s)).collect();
        for (k, w) in old {
            let x = k.0;
            let side = |dx: i32, spread: &mut Vec<(i32, i32)>| match self.key(x + dx, w.row) {
                Some(n) => {
                    let nw = self.springs[&n];
                    (nw.disp, nw.vel)
                }
                None => match surface(x + dx, w.row) {
                    Some(row) => {
                        if w.disp.abs() > WAVE_SPREADS {
                            spread.push((x + dx, row));
                        }
                        (0.0, 0.0)
                    }
                    None => (w.disp, w.vel),
                },
            };
            let ((l, lv), (r, rv)) = (side(-1, &mut spread), side(1, &mut spread));
            let s = self.springs.get_mut(&k).expect("just listed");
            let accel = WAVE_TENSION * (l + r - 2.0 * w.disp)
                + WAVE_VISC * (lv + rv - 2.0 * w.vel)
                - WAVE_LEVEL * w.disp
                - WAVE_DAMP * s.vel;
            s.vel = (s.vel + accel * dt).clamp(-Self::KICK_MOST, Self::KICK_MOST);
        }
        for s in self.springs.values_mut() {
            s.disp = (s.disp + s.vel * dt).clamp(-(WAVE_MOST as f32), WAVE_MOST as f32);
        }
        self.springs.retain(|_, s| s.disp.abs() > 0.03 || s.vel.abs() > 0.3);
        // (After the settled are dropped: a new one starts level and still.)
        if self.springs.len() < WAVE_COLUMNS {
            for (x, row) in spread {
                self.springs.entry((x, row >> WAVE_BAND)).or_insert(Wave { disp: 0.0, vel: 0.0, row });
            }
        }
    }
}

/// What goes through a still liquid's surface near a player makes waves
/// on it, and the waves run (`WaterWaves`): bodies (creatures, the
/// player), the sim's rigid pieces (a log, a trunk coming down), arrows
/// and bolts, and anything flying that lands in it (drops of a splash
/// coming back, rubble, a liquid poured in).
fn excite_water(
    time: Res<Time>,
    sim: Res<SimWorld>,
    mut waves: ResMut<WaterWaves>,
    bodies: Query<&Kinematics, Without<crate::creatures::Dormant>>,
    players: Query<&Kinematics, With<crate::creatures::player::LocalPlayer>>,
    arrows: Query<(&Transform, &crate::archery::Arrow)>,
    bolts: Query<&crate::magic::Spell>,
) {
    let dt = time.delta_secs().min(0.05);
    let world = &sim.world;
    let mats = sim.materials();
    let hz = crate::world::TICK_HZ as f32;
    let liquid = |x: i32, y: i32| world.get(CellPos::new(x, y)).is_some_and(|c| c.flags & flags::HELD == 0 && mats.phys(c.material).kind == Kind::Liquid);
    let top = |x: i32, y: i32| liquid(x, y) && liquid(x, y - 1) && world.get(CellPos::new(x, y + 1)).is_some_and(|c| c.is_air());
    let near: Vec<Vec2> = players.iter().map(|k| k.body.pos).collect();
    let by_us = |p: Vec2| near.iter().any(|n| n.distance(p) < FOLIAGE_NEAR);
    for k in &bodies {
        let b = &k.body;
        if !by_us(b.pos) {
            continue;
        }
        let (lo, hi) = ((b.pos.y - b.half.y - 2.0) as i32, (b.pos.y + b.half.y + 2.0) as i32);
        // (How it really moved this tick: a body at rest in water is
        // still pulled at, and held.)
        let moved = (b.pos - k.prev_pos) * hz;
        waves.push(b.pos, b.half.x, moved, dt, |x| (lo..=hi).rev().find(|&y| top(x, y)));
    }
    for b in world.bodies() {
        let (pos, r) = (Vec2::from(b.pos), b.radius);
        if !by_us(pos) {
            continue;
        }
        let (lo, hi) = ((pos.y - r - 2.0) as i32, (pos.y + r + 2.0) as i32);
        waves.push(pos, (r * 0.6).min(24.0), Vec2::from(b.vel) * hz, dt, |x| (lo..=hi).rev().find(|&y| top(x, y)));
    }
    // Small things: where one's at the surface this frame (or goes through
    // it before the next), the columns there are kicked, the middle most.
    let mut small = |pos: Vec2, vel: Vec2, weight: f32| {
        if vel.y.abs() < 12.0 || !by_us(pos) {
            return;
        }
        let (x, y) = (pos.x.floor() as i32, pos.y.floor() as i32);
        let far = (vel.y.abs() * dt).ceil() as i32 + 1;
        let Some(row) = (0..=far).map(|d| y + d * vel.y.signum() as i32).find(|&r| top(x, r)) else { return };
        for (dx, part) in [(0, 1.0), (-1, 0.6), (1, 0.6), (-2, 0.25), (2, 0.25)] {
            if let Some(r) = (row - 1..=row + 1).find(|&r| top(x + dx, r)) {
                waves.kick(x + dx, r, vel.y * weight * part);
            }
        }
    };
    for (t, a) in &arrows {
        if a.flying() {
            small(t.translation.truncate(), a.vel, 0.25);
        }
    }
    for b in &bolts {
        let (pos, vel) = b.flight();
        small(pos, vel, 0.3);
    }
    // (Flying cells: the first few thousand, a storm of them is waves
    // enough.)
    for p in world.particles().iter().take(4_000) {
        if p.vel[1] < -0.2 {
            small(Vec2::from(p.pos), Vec2::from(p.vel) * hz, 0.12);
        }
    }
    if waves.springs.is_empty() {
        return;
    }
    // (Two steps a frame: steady at any frame rate. The surface by a row:
    // at it, or the nearest a little off it.)
    let by = |x: i32, row: i32| (0..=WAVE_OFF).flat_map(|d| [row + d, row - d]).find(|&y| top(x, y));
    for _ in 0..2 {
        waves.relax(dt / 2.0, by);
    }
}

#[derive(Resource)]
struct SwayClock(Timer);

impl Plugin for ChunkRenderPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(SKY_COLOR))
            .init_resource::<ChunkGfxs>()
            .init_resource::<Aerolite>()
            .init_resource::<FoliageSprings>()
            .init_resource::<WaterWaves>()
            .insert_resource(SwayClock(Timer::from_seconds(1.0 / SWAY_HZ, TimerMode::Repeating)))
            .add_systems(Update, (excite_foliage, excite_water, sparkle, cave_dust))
            .add_systems(Update, shock_world.after(crate::fx::shocks).before(excite_foliage).before(excite_water))
            .add_systems(PostUpdate, sync_chunks);
    }
}

// ---- colours -----------------------------------------------------------------

/// Sways in the wind (drawn over the base image, see `compose`).
fn is_plant(mats: &MaterialTable, c: Cell) -> bool {
    !c.is_air() && mats.phys(c.material).kind == Kind::Plant && !mats.def(c.material).still
}

/// A flame's colour through its life: white-hot when it's new, then yellow,
/// orange, red, and nearly out.
const FLAME: [[f32; 3]; 5] = [[255.0, 250.0, 215.0], [255.0, 214.0, 90.0], [255.0, 146.0, 36.0], [225.0, 76.0, 20.0], [130.0, 34.0, 18.0]];

/// Per-cell noise that changes as the cell does (0..100).
fn flicker(lx: usize, ly: usize, life: u8) -> u32 {
    ((lx as u32).wrapping_mul(73856093) ^ (ly as u32).wrapping_mul(19349663) ^ (life as u32).wrapping_mul(83492791)) % 100
}

/// A fire cell: along `FLAME` by how much of its life it has left, jittered
/// a step either way each tick, so a fire flickers from hot to dull.
fn flame_rgba(ph: &platypus_sim::material::MatPhys, c: Cell, lx: usize, ly: usize) -> [u8; 4] {
    let left = c.life as f32 / ph.life_max.max(1) as f32;
    let n = flicker(lx, ly, c.life) as f32 / 100.0;
    let x = ((1.0 - left) * 3.2 + (n - 0.5) * 1.4).clamp(0.0, 3.999);
    let (i, k) = (x as usize, x.fract());
    let (a, b) = (FLAME[i], FLAME[i + 1]);
    [(a[0] + (b[0] - a[0]) * k) as u8, (a[1] + (b[1] - a[1]) * k) as u8, (a[2] + (b[2] - a[2]) * k) as u8, 255]
}

/// How opaque a gas cell is drawn when rendered statically outside `compose`.
const GAS_ALPHA: u32 = 120;

pub(crate) fn cell_rgba(mats: &MaterialTable, c: Cell, ambient: i32, dim: f32, lx: usize, ly: usize) -> [u8; 4] {
    cell_rgba_rime(mats, c, ambient, dim, lx, ly, 1.0, lx as i32, ly as i32)
}

fn cell_rgba_rime(mats: &MaterialTable, c: Cell, ambient: i32, dim: f32, lx: usize, ly: usize, rime_exposure: f32, wx: i32, wy: i32) -> [u8; 4] {
    let ph = mats.phys(c.material);
    if ph.kind == Kind::Fire {
        return flame_rgba(ph, c, lx, ly);
    }
    let mut rgba = mats.color(c);
    // Open doorway passable interior (`door_ajar` sentinel index 15): transparent so
    // the wide swinging gothic door leaf renders cleanly without a 6px slab in the opening.
    if ph.kind == Kind::Plant && ph.hardness == 22 && c.shade >= 240 && mats.def(c.material).name == "door_open" {
        return [0, 0, 0, 0];
    }
    // Gas is a haze: what's behind it shows through (thicker, the more
    // light it stops).
    if ph.kind == Kind::Gas {
        rgba[3] = (GAS_ALPHA + ph.opacity as u32 * 3).min(210) as u8;
    }
    // Mining damage on solids shows as darkening cracks.
    if c.life > 0 && matches!(ph.kind, Kind::Static | Kind::Powder) && ph.hardness > 0 && c.flags & flags::BURNING == 0 {
        let k = 1.0 - 0.6 * (c.life as f32 / ph.hardness as f32).min(1.0);
        for ch in &mut rgba[..3] {
            *ch = (*ch as f32 * k) as u8;
        }
    }
    if dim < 1.0 {
        for ch in &mut rgba[..3] {
            *ch = (*ch as f32 * dim) as u8;
        }
    }
    // Crystalline surface hoarfrost: strongest on air-exposed stone/brick/wood
    // edges with jagged dendritic crystal lace and sparkling ice-white rim glints;
    // barely touches deep buried rock so cold never looks like a blurry circle!
    let temp = ambient + c.heat as i32;
    if rime_exposure > 0.01 && matches!(ph.kind, Kind::Static | Kind::Powder) && ph.above_at > RIME_ICY && temp < RIME_AT {
        let cold = ((RIME_AT - temp) as f32 / RIME_FULL).clamp(0.0, 1.0);
        let vein_hash = platypus_sim::rng::hash(&[((wx * 3 + wy * 5) >> 1) as u64, ((wx * 5 - wy * 3) >> 1) as u64, 0xF057]);
        let crystal = 0.52 + 0.48 * ((vein_hash % 100) as f32 / 100.0);
        let glint = rime_exposure > 0.85 && cold > 0.45 && (vein_hash % 13) == 0;
        let k = (cold * RIME_MOST * rime_exposure * crystal).clamp(0.0, 0.88);
        let target = if glint { [244.0, 252.0, 255.0] } else { RIME };
        for (ch, h) in rgba.iter_mut().zip(target) {
            *ch = (*ch as f32 + (h - *ch as f32) * k) as u8;
        }
    }
    // (Hot enough to burn a touch: it glows, faintly at first.)
    if ambient + c.heat as i32 > platypus_sim::hazard::HARMFUL_CONTACT {
        glow(&mut rgba, ambient + c.heat as i32);
    }
    if c.flags & flags::BURNING != 0 {
        // Flicker: a per-cell mix toward flame colours that changes as it burns down.
        let n = ((lx as u32).wrapping_mul(73856093) ^ (ly as u32).wrapping_mul(19349663) ^ (c.life as u32).wrapping_mul(83492791)) % 100;
        let flame = if n < 45 { [255.0, 120.0, 20.0] } else if n < 80 { [255.0, 190.0, 60.0] } else { [200.0, 50.0, 10.0] };
        if mats.is_charred(c) {
            // Charred: black with glowing embers, so you can see where a
            // trunk is about to give way.
            let ember = n < 30;
            let char_rgb = [34.0, 24.0, 20.0];
            for (ch, (f, k)) in rgba.iter_mut().zip(flame.into_iter().zip(char_rgb)) {
                *ch = if ember { (k * 0.3 + f * 0.7) as u8 } else { (*ch as f32 * 0.15 + k * 0.85) as u8 };
            }
        } else {
            // Blackening as it burns down.
            let burnt = 1.0 - c.life as f32 / ph.burn_time.max(1) as f32;
            for (ch, f) in rgba.iter_mut().zip(flame) {
                *ch = (*ch as f32 * 0.35 * (1.0 - 0.6 * burnt) + f * 0.65) as u8;
            }
        }
    }
    rgba
}

/// Background brightness: trees, plants and built walls close behind,
/// rock further back.
fn bg_dim(mats: &MaterialTable, c: Cell) -> f32 {
    let ph = mats.phys(c.material);
    // (A wall made to stand behind: brighter than a structure's own stone
    // shown behind its rooms, which keeps the dark of rock.)
    // (A window shows its glass whole: daylight's behind it.)
    if mats.def(c.material).window {
        1.0
    } else if ph.kind == Kind::Plant || ph.flammability > 0 || (mats.def(c.material).wall && mats.tile(c.material).is_some()) {
        0.8
    } else {
        0.55
    }
}

/// A wall shaded by what's in front of it (ambient occlusion): darker
/// within `SHADE_REACH` cells of a solid in front, darker still in the
/// shadow under one (a floor, a ceiling, a beam). The share of light each
/// background cell keeps, for a chunk's front cells.
fn occlusion(front: &[Cell], mats: &MaterialTable) -> Vec<f32> {
    let solid = |i: usize| {
        let c = front[i];
        !c.is_air() && matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder)
    };
    // Distance to the nearest solid (a chamfer, in tenths: 10 across, 14
    // diagonally), two passes.
    const FAR: u16 = 255;
    let mut d = vec![FAR; N * N];
    for i in 0..N * N {
        if solid(i) {
            d[i] = 0;
        }
    }
    let at = |x: isize, y: isize| -> Option<usize> { (x >= 0 && y >= 0 && (x as usize) < N && (y as usize) < N).then(|| y as usize * N + x as usize) };
    for y in 0..N as isize {
        for x in 0..N as isize {
            let i = y as usize * N + x as usize;
            for (dx, dy, w) in [(-1, 0, 10), (0, -1, 10), (-1, -1, 14), (1, -1, 14)] {
                if let Some(j) = at(x + dx, y + dy) {
                    d[i] = d[i].min(d[j].saturating_add(w));
                }
            }
        }
    }
    for y in (0..N as isize).rev() {
        for x in (0..N as isize).rev() {
            let i = y as usize * N + x as usize;
            for (dx, dy, w) in [(1, 0, 10), (0, 1, 10), (1, 1, 14), (-1, 1, 14)] {
                if let Some(j) = at(x + dx, y + dy) {
                    d[i] = d[i].min(d[j].saturating_add(w));
                }
            }
        }
    }
    // The shadow under: cells since the last solid above, down each column
    // (y up: from the top row down).
    let mut out = vec![1.0f32; N * N];
    for x in 0..N {
        let mut since = u16::MAX;
        for y in (0..N).rev() {
            let i = y * N + x;
            since = if solid(i) { 0 } else { since.saturating_add(1) };
            let under = (since as f32 / SHADOW_REACH).min(1.0);
            out[i] = (0.38 + 0.62 * near_shade()[d[i] as usize]) * (0.6 + 0.4 * under);
        }
    }
    out
}

/// The shade by distance to the nearest solid (in tenths, as `occlusion`
/// keeps it): `near^0.7`, made once (a `powf` a cell was most of it).
fn near_shade() -> &'static [f32; 256] {
    static T: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| std::array::from_fn(|d| (d as f32 / 10.0 / SHADE_REACH).min(1.0).powf(0.7)));
    &T
}

/// How far a solid in front shades the wall behind it, and how far down its
/// shadow falls (cells).
const SHADE_REACH: f32 = 6.0;
const SHADOW_REACH: f32 = 9.0;

/// Incandescence: dull red from ~450 °C through orange to yellow-white.
fn glow(rgba: &mut [u8; 4], celsius: i32) {
    const START: f32 = 450.0;
    let t = celsius as f32;
    // (From hot enough to burn a touch (`HARMFUL_CONTACT`) to where it's red
    // hot: a dull red creeping in, so nothing that hurts looks cold.)
    let warm = platypus_sim::hazard::HARMFUL_CONTACT as f32;
    if t <= START {
        let mix = WARM_FIRST + (WARM_MIX - WARM_FIRST) * ((t - warm) / (START - warm)).clamp(0.0, 1.0);
        for (ch, h) in rgba.iter_mut().zip(WARM) {
            *ch = (*ch as f32 + (h - *ch as f32) * mix) as u8;
        }
        return;
    }
    let k = ((t - START) / 1100.0).clamp(0.0, 1.0);
    let ramp = |a: [f32; 3], b: [f32; 3], f: f32| [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
    let (red, orange, white) = ([150.0, 24.0, 12.0], [255.0, 118.0, 24.0], [255.0, 236.0, 170.0]);
    let hot = if k < 0.5 { ramp(red, orange, k * 2.0) } else { ramp(orange, white, (k - 0.5) * 2.0) };
    let mix = (WARM_MIX + (0.35 - WARM_MIX) * ((t - START) / 150.0).min(1.0)).max(WARM_MIX) + 0.65 * k;
    for (ch, h) in rgba.iter_mut().zip(hot) {
        *ch = (*ch as f32 + (h - *ch as f32) * mix) as u8;
    }
}

/// Frost on cold ground: from this cold (°C), all of it (`RIME_MOST` of the
/// way to `RIME`'s pale blue-white) this much colder still.
const RIME_AT: i32 = -2;
const RIME_FULL: f32 = 18.0;
const RIME_MOST: f32 = 0.84;
/// What melts at or below this (°C) is ice-like: no rime on it.
const RIME_ICY: i16 = 5;
const RIME: [f32; 3] = [222.0, 236.0, 250.0];

/// What a cell warm enough to burn a touch takes on (a dull red): this much
/// of it from the first, this much by the time it's red hot.
const WARM: [f32; 3] = [140.0, 26.0, 14.0];
const WARM_FIRST: f32 = 0.16;
const WARM_MIX: f32 = 0.32;

/// Byte offset of a chunk cell in its texture (texture row 0 = top).
#[inline]
fn px(lx: usize, ly: usize) -> usize {
    ((N - 1 - ly) * N + lx) * 4
}

/// Cells below the ground as generated before a hole in the background shows
/// rock rather than sky (so a crater at the surface still opens to the sky).
const BACKDROP_BELOW: i32 = 24;

/// What shows through a hole in the background underground, until there is a
/// real far background (DESIGN: parallax layers per band): dark rock, earthy
/// near the top and colder with depth, with broken faces.
fn backdrop(x: i32, y: i32, depth: i32) -> [u8; 4] {
    let (earth, rock, deep) = ([46.0, 33.0, 24.0], [40.0, 40.0, 46.0], [27.0, 27.0, 35.0]);
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0));
    let base = if depth < 180 { mix(earth, rock, (depth - BACKDROP_BELOW) as f32 / 150.0) } else { mix(rock, deep, (depth - 180) as f32 / 2250.0) };
    let [r, g, b] = base.map(|c| c as u8);
    let mut wall = [r, g, b, 255];
    relief::rock_wall(&mut wall, x, y);
    wall
}

/// Adjacent chunks sample the same four lattice corners. Interpolate
/// opacity through tunnel mouths instead of switching a whole chunk.
#[derive(Clone, Copy)]
struct BasinWater {
    level: i32,
    coverage: [f32; 4],
}

impl BasinWater {
    fn at(generator: &dyn platypus_worldgen::ChunkGenerator, o: CellPos) -> Option<Self> {
        let n = CHUNK as i32;
        let levels = [(0, 0), (n, 0), (0, n), (n, n)].map(|(x, y)| generator.cavern_waterline(o.x + x, o.y + y));
        let level = levels.into_iter().flatten().next()?;
        Some(Self { level, coverage: levels.map(|v| if v.is_some() { 1.0 } else { 0.0 }) })
    }

    fn tint(self, rgba: &mut [u8; 4], x: usize, y: usize, wy: i32) {
        let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
        let [a, b, c, d] = self.coverage;
        let amount = (a + (b - a) * u) * (1.0 - v) + (c + (d - c) * u) * v;
        // Leave a trace of the distant water even at the bottom. Smooth
        // both ends of the descent so no opaque stripe crosses the view.
        let t = ((self.level - wy) as f32 / 560.0).clamp(0.0, 1.0);
        let depth = t * t * (3.0 - 2.0 * t);
        rgba[3] = (255.0 - amount * (199.0 - 71.0 * depth)) as u8;
        for ch in &mut rgba[..3] {
            *ch = (*ch as f32 * (1.0 - amount * (0.58 + 0.22 * depth))) as u8;
        }
    }
}

/// Rebuild a layer's base image and plant list from its cells. `ground`: the
/// generated surface height of each column, for rock and enclosed pools.
#[allow(clippy::too_many_arguments)]
fn rebuild(layer: &mut Layer, seed: u64, cells: &[Cell], mats: &MaterialTable, origin: CellPos, climate: &Climate, back: bool, ground: Option<&[i32]>, front: Option<&[Cell]>, hidden: Option<&[u64; N]>, basin: Option<BasinWater>) {
    layer.base.fill(0);
    // (A background, shaded by what's in front of it.)
    let shade = front.map(|f| occlusion(f, mats));
    layer.plants.clear();
    layer.webs.clear();
    layer.surface.clear();
    layer.gas.clear();
    layer.glints.clear();
    layer.faces.clear();
    let is_open_at = |x: isize, y: isize| -> bool {
        if x < 0 || y < 0 || x >= N as isize || y >= N as isize {
            return false;
        }
        let nb = cells[y as usize * N + x as usize];
        nb.is_air() || matches!(mats.phys(nb.material).kind, Kind::Gas | Kind::Plant)
    };
    for ly in 0..N {
        // (A chunk has one entry in the across-the-world table.)
        let ambient = climate.ambient(origin.x, origin.y + ly as i32);
        for lx in 0..N {
            let c = cells[ly * N + lx];
            if hidden.is_some_and(|h| h[ly] >> lx & 1 != 0) {
                continue;
            }
            if c.is_air() {
                if back && let Some(ground) = ground {
                    let (x, y) = (origin.x + lx as i32, origin.y + ly as i32);
                    let depth = ground[lx] - y;
                    // (Only just under the ground; deeper, the cave's far
                    // backdrop shows through: `backdrop.rs`.)
                    if (BACKDROP_BELOW..BACKDROP_BELOW + 60).contains(&depth) {
                        layer.base[px(lx, ly)..px(lx, ly) + 4].copy_from_slice(&backdrop(x, y, depth));
                    }
                }
                continue;
            }
            let (wx, wy) = (origin.x + lx as i32, origin.y + ly as i32);
            let ph = mats.phys(c.material);
            // Compute surface exposure for crystalline hoarfrost: exposed stone
            // bordering air gets crisp frost lace, tapering steeply inward so
            // deep solid walls never get blurry blue circles painted inside them.
            let temp = ambient + c.heat as i32;
            let rime_exposure = if !back && matches!(ph.kind, Kind::Static | Kind::Powder) && temp < RIME_AT {
                let (x, y) = (lx as isize, ly as isize);
                let border_air = is_open_at(x + 1, y) || is_open_at(x - 1, y) || is_open_at(x, y + 1) || is_open_at(x, y - 1);
                if border_air {
                    1.0
                } else if is_open_at(x + 2, y) || is_open_at(x - 2, y) || is_open_at(x, y + 2) || is_open_at(x, y - 2)
                    || is_open_at(x + 1, y + 1) || is_open_at(x - 1, y + 1) || is_open_at(x + 1, y - 1) || is_open_at(x - 1, y - 1)
                {
                    0.38
                } else {
                    0.08
                }
            } else if back && temp < RIME_AT {
                0.28
            } else {
                1.0
            };
            let dim = if back { bg_dim(mats, c) * shade.as_ref().map_or(1.0, |s| s[ly * N + lx]) } else { 1.0 };
            let mut rgba = cell_rgba_rime(mats, c, ambient, dim, lx, ly, rime_exposure, wx, wy);
            let def = mats.def(c.material);
            let cave_water = !back && def.name == "water" && ground.is_some_and(|g| g[lx] - wy > 84);
            if cave_water {
                // In a deep pool the blue is mostly lost. Keep a little
                // of the cold colour below the reflected torchlight.
                rgba[1] = (rgba[1] as f32 * 0.83) as u8;
                rgba[2] = (rgba[2] as f32 * 0.58) as u8;
                if let Some(basin) = basin {
                    basin.tint(&mut rgba, lx, ly, wy);
                }
            }
            if back && let Some(depth) = ground.map(|g| g[lx] - wy)
                && depth > 9
                && let Some(gloss) = geology::wall(&mut rgba, &def.name, wx, wy, depth, seed)
            {
                // Keep the outer two rows eligible across chunk boundaries.
                // A cut in the next chunk need not dirty this one.
                let lip = lx < 2 || ly < 2 || lx + 2 >= N || ly + 2 >= N || {
                    let i = ly * N + lx;
                    [1, N, 2, N * 2].into_iter().any(|d| cells[i - d].is_air() || cells[i + d].is_air())
                };
                if (lip || gloss > 0) && front.is_none_or(|f| {
                    let c = f[ly * N + lx];
                    c.is_air() || !matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder)
                }) {
                    layer.faces.push(relief::Face::wall(lx, ly, lip, gloss));
                }
            }
            // Only animate exposed rock. Keep seam candidates because a
            // neighbouring chunk can be mined without rebuilding this one.
            let exposed = || {
                if lx == 0 || ly == 0 || lx + 1 == N || ly + 1 == N {
                    return true;
                }
                let i = ly * N + lx;
                [i - 1, i + 1, i - N, i + N].iter().any(|&j| {
                    let c = cells[j];
                    c.is_air() || !matches!(mats.phys(c.material).kind, Kind::Static | Kind::Powder)
                })
            };
            if let Some(face) = relief::Face::new(lx, ly, back, &def.name, exposed) {
                layer.faces.push(face);
            }
            if def.motes {
                let c = mats.color(c);
                layer.glints.push(Glint { x: lx as u8, y: ly as u8, rgb: [c[0], c[1], c[2]] });
            }
            // Delicate temporary crystalline hoarfrost needles sprouting off deeply
            // frozen exposed floor/ceiling rims (visual only; vanishes as stone thaws!).
            if !back && rime_exposure > 0.9 && ph.above_at > RIME_ICY && temp < -13 {
                let h_n = platypus_sim::rng::hash(&[wx as u64, wy as u64, 0x1CE5]);
                let needle_len = if h_n % 5 == 0 { 2 } else if h_n % 3 == 0 { 1 } else { 0 };
                if needle_len > 0 {
                    // Upward frost crystal spike on frozen floors.
                    if ly + 1 < N && cells[(ly + 1) * N + lx].is_air() {
                        for k in 1..=needle_len {
                            if ly + k < N && cells[(ly + k) * N + lx].is_air() {
                                let i = px(lx, ly + k);
                                let a = if k == 1 { 185 } else { 115 };
                                if layer.base[i + 3] < a {
                                    layer.base[i..i + 4].copy_from_slice(&[224, 242, 255, a]);
                                }
                            }
                        }
                    }
                    // Tiny hanging frost icicle crystal under frozen ceilings/arches!
                    if ly >= 1 && cells[(ly - 1) * N + lx].is_air() {
                        let hang = if h_n % 7 == 0 { 3 } else { needle_len };
                        for k in 1..=hang {
                            if ly >= k && cells[(ly - k) * N + lx].is_air() {
                                let i = px(lx, ly - k);
                                let a = if k == 1 { 195 } else if k == 2 { 140 } else { 85 };
                                if layer.base[i + 3] < a {
                                    layer.base[i..i + 4].copy_from_slice(&[218, 240, 255, a]);
                                }
                            }
                        }
                    }
                }
            }
            // Volumetric feathered gas cells: defer to `compose` for soft feathered
            // edges and animated billowing vapor drift instead of flat blocky squares!
            if !back && ph.kind == Kind::Gas {
                let (x, y) = (lx as isize, ly as isize);
                let air_at = |nx: isize, ny: isize| {
                    nx >= 0 && ny >= 0 && nx < N as isize && ny < N as isize && cells[ny as usize * N + nx as usize].is_air()
                };
                let near_air1 = air_at(x + 1, y) || air_at(x - 1, y) || air_at(x, y + 1) || air_at(x, y - 1);
                let near_air2 = !near_air1
                    && (air_at(x + 2, y) || air_at(x - 2, y) || air_at(x, y + 2) || air_at(x, y - 2)
                        || air_at(x + 1, y + 1) || air_at(x - 1, y + 1) || air_at(x + 1, y - 1) || air_at(x - 1, y - 1));
                let near_air3 = !near_air1 && !near_air2 && (air_at(x, y - 3) || air_at(x + 3, y) || air_at(x - 3, y));
                let depth = if near_air1 { 1 } else if near_air2 { 2 } else if near_air3 { 3 } else { 4 };
                layer.gas.push(GasPx { x: lx as u8, y: ly as u8, rgb: [rgba[0], rgba[1], rgba[2]], depth, dense: ph.opacity,
                    look: match def.name.as_str() {
                        "methane" => GasLook::Methane,
                        "firedamp" => GasLook::Firedamp,
                        "wisp_fire" => GasLook::FlashFire(c.life),
                        _ => GasLook::Other,
                    },
                    lower_edge: air_at(x, y - 1) });
                continue;
            }
            // Flames lick upward: a tongue of a pixel or two above a flame
            // (drawing only), flickering with it.
            if !back && ph.kind == Kind::Fire {
                let n = flicker(lx, ly, c.life.wrapping_add(7));
                let tall = if n < 40 { 0 } else if n < 80 { 1 } else { 2 };
                for k in 1..=tall {
                    if ly + k < N && cells[(ly + k) * N + lx].is_air() {
                        let i = px(lx, ly + k);
                        let fade = if k == 1 { [255, 170, 50, 200] } else { [230, 90, 25, 130] };
                        if layer.base[i + 3] < fade[3] {
                            layer.base[i..i + 4].copy_from_slice(&fade);
                        }
                    }
                }
            }
            // A still liquid's top (air over it, more of it under it, not
            // a slime's): its waves are drawn off it (`compose`).
            if !back && ly + 1 < N && ly > 0 && c.vy == 0 && c.flags & flags::HELD == 0 && mats.phys(c.material).kind == Kind::Liquid && cells[(ly + 1) * N + lx].is_air() {
                let most = WAVE_MOST as usize;
                let room = (1..=most).take_while(|k| ly + k < N && cells[(ly + k) * N + lx].is_air()).count() as u8;
                let depth = (1..=most).take_while(|k| ly >= *k && cells[(ly - k) * N + lx].material == c.material).count() as u8;
                if depth > 0 {
                    layer.surface.push(SurfPx { x: lx as u8, y: ly as u8, rgba, room, depth, cave_water });
                }
            }
            if !back && ph.strung && c.flags & flags::BURNING == 0 {
                layer.webs.push(WebPx { x: lx as u8, y: ly as u8, rgba });
            } else if !back && is_plant(mats, c) && c.flags & flags::BURNING == 0 {
                // Height above its root: plant cells below it in this column.
                let lift = (1..=23).take_while(|d| ly >= *d && is_plant(mats, cells[(ly - d) * N + lx])).count() as u8 + 1;
                layer.plants.push(PlantPx { x: lx as u8, y: ly as u8, rgba, lift });
            } else {
                layer.base[px(lx, ly)..px(lx, ly) + 4].copy_from_slice(&rgba);
            }
        }
    }
}

struct Sway {
    t: f32,
    wind: f32,
}

/// Base + grass shifted by wind and springs, into the image. Each blade bends
/// with its height above the root, so the tip moves most.
fn compose(layer: &Layer, data: &mut [u8], origin: (i32, i32), sway: &Sway, springs: &FoliageSprings, waves: &WaterWaves, webs: &crate::webs::WebRipples) {
    data.copy_from_slice(&layer.base);
    for p in &layer.webs {
        let off = if webs.still() { Vec2::ZERO } else { webs.off(origin.0 + p.x as i32, origin.1 + p.y as i32) };
        let (x, y) = ((p.x as i32 + off.x.round() as i32).clamp(0, CHUNK - 1), (p.y as i32 + off.y.round() as i32).clamp(0, CHUNK - 1));
        let i = px(x as usize, y as usize);
        // (Behind what's there: rock, a pool.)
        if data[i + 3] == 0 {
            data[i..i + 4].copy_from_slice(&p.rgba);
        }
    }
    // A pool's surface, lifted or sunk by its waves (and a chop in a wind):
    // lifted, its top cell's colour drawn that many cells up into the air
    // over it, the crest a little lighter; sunk, that many of its top cells
    // not drawn. The cells themselves never move.
    for p in &layer.surface {
        let (wx, wy) = (origin.0 + p.x as i32, origin.1 + p.y as i32);
        let d = waves.lift(wx, wy, sway);
        if d > 0 {
            let up = d.min(p.room as i32);
            for k in 1..=up {
                let i = px(p.x as usize, p.y as usize + k as usize);
                let mut c = p.rgba;
                if k == up {
                    for v in &mut c[..3] {
                        *v = v.saturating_add(22);
                    }
                }
                data[i..i + 4].copy_from_slice(&c);
            }
        } else if d < 0 {
            for k in 0..(-d).min(p.depth as i32) {
                let i = px(p.x as usize, p.y as usize - k as usize);
                data[i..i + 4].copy_from_slice(&[0; 4]);
            }
        }
    }
    for p in &layer.plants {
        let (wx, wy) = (origin.0 + p.x as i32, origin.1 + p.y as i32);
        let wave = (sway.t * 2.4 + wx as f32 * 0.073).sin();
        let lean = sway.wind * 1.2 + wave * (0.35 + 0.7 * sway.wind.abs());
        let offset = (lean + springs.disp(wx, wy)) * (p.lift as f32 / 7.5).min(1.6);
        let x = (p.x as i32 + offset.round().clamp(-6.0, 6.0) as i32).clamp(0, CHUNK - 1) as usize;
        let i = px(x, p.y as usize);
        data[i..i + 4].copy_from_slice(&p.rgba);
    }
    // Volumetric feathered gas pockets: soft wispy edges, slow billowing drift,
    // and subtle shimmering vapor crests that catch torch & glowstick light!
    for g in &layer.gas {
        let (wx, wy) = (origin.0 + g.x as i32, origin.1 + g.y as i32);
        let t = sway.t;
        let w1 = (wx as f32 * 0.14 + t * 0.85 + (wy as f32 * 0.12 - t * 0.42).sin() * 1.35).sin();
        let w2 = (wy as f32 * 0.19 - t * 0.65 + (wx as f32 * 0.09 + t * 0.31).cos() * 1.1).cos();
        let swirl = (0.5 + 0.5 * w1 * w2).clamp(0.0, 1.0);
        let (lo_a, hi_a) = match g.depth {
            1 => (18.0, 58.0),
            2 => (44.0, 96.0),
            3 => (72.0, 126.0),
            _ => (94.0, 148.0),
        };
        let extra = (g.dense as f32 * 2.4).min(78.0);
        let fog = lo_a + (hi_a - lo_a) * swirl + extra * (g.depth as f32 / 4.0);
        let c = g.colour(wx, wy, t, swirl, fog);
        let i = px(g.x as usize, g.y as usize);
        if data[i + 3] == 0 {
            data[i..i + 4].copy_from_slice(&c);
        }
    }
}

// ---- systems -----------------------------------------------------------------

/// A chunk layer's sprite, drawn at `pos`.
fn layer_transform(pos: ChunkPos, z: f32) -> Transform {
    let (o, half) = (pos.origin(), CHUNK as f32 / 2.0);
    Transform::from_xyz(o.x as f32 + half, o.y as f32 + half, z)
}

fn new_layer(commands: &mut Commands, images: &mut Assets<Image>, pos: ChunkPos, z: f32) -> Layer {
    let image = Image::new_fill(
        Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    let image = images.add(image);
    let entity = commands
        .spawn((Sprite { image: image.clone(), custom_size: Some(Vec2::splat(CHUNK as f32)), ..default() }, layer_transform(pos, z), ChunkSprite))
        .id();
    Layer { entity, image, base: vec![0; N * N * 4], plants: Vec::new(), webs: Vec::new(), surface: Vec::new(), gas: Vec::new(), glints: Vec::new(), faces: Vec::new(), out: Vec::new(), composed: false }
}

#[allow(clippy::too_many_arguments)]
fn sync_chunks(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<SimWorld>,
    springs: Res<FoliageSprings>,
    (waves, webs, mut slack): (Res<WaterWaves>, Res<crate::webs::WebRipples>, Local<bool>),
    mut clock: ResMut<SwayClock>,
    mut gfx: ResMut<ChunkGfxs>,
    mut images: ResMut<Assets<Image>>,
    camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>,
    mut glow: ResMut<Aerolite>,
    drifting: Res<crate::drift::Drifting>,
    shroud: Res<crate::light::VisibilityShroud>,
) {
    gfx.0.retain(|pos, g| {
        let keep = sim.world.is_loaded(*pos);
        if !keep {
            for layer in [&g.front, &g.back] {
                commands.entity(layer.entity).despawn();
                images.remove(layer.image.id());
            }
        }
        keep
    });

    let sway_now = clock.0.tick(time.delta()).just_finished();
    // (Once more after it's come to rest.)
    let swinging = !webs.still() || *slack;
    if sway_now {
        *slack = !webs.still();
    }
    let sway = Sway { t: time.elapsed_secs(), wind: sim.world.wind() };
    // Only chunks on screen (plus a margin) animate.
    let view = camera.single().ok().map(|(tf, l)| {
        let c = tf.translation().truncate();
        let margin = Vec2::splat(CHUNK as f32);
        (c - l.half_extent - margin, c + l.half_extent + margin)
    });
    let mats = sim.materials();
    let climate = sim.world.climate();
    let aerolite = mats.id("aerolite_ore");

    // (Made and placed first, one by one: that needs the commands.)
    for chunk in sim.world.chunks() {
        let at = sim.world.near_chunk(chunk.pos);
        let fresh = !gfx.0.contains_key(&chunk.pos);
        if fresh {
            let front = new_layer(&mut commands, &mut images, at, Z_WORLD);
            let back = new_layer(&mut commands, &mut images, at, Z_BACKGROUND);
            gfx.0.insert(chunk.pos, ChunkGfx { front, back, at, aero: None, solid: Vec::new(), hidden: None, drawn: false });
        }
        let g = gfx.0.get_mut(&chunk.pos).expect("inserted above");
        if g.at != at {
            g.at = at;
            for (layer, z) in [(&g.front, Z_WORLD), (&g.back, Z_BACKGROUND)] {
                commands.entity(layer.entity).insert(layer_transform(at, z));
            }
        }
    }
    // Then drawn, in parallel: each chunk its own layers.
    let generator = &sim.generator;
    let lighting = shroud.surface_light(&images);
    let mut jobs: Vec<(&platypus_sim::Chunk, &mut ChunkGfx)> = gfx.0.iter_mut().filter_map(|(pos, g)| sim.world.chunk(*pos).map(|c| (c, g))).collect();
    jobs.par_iter_mut().for_each(|(chunk, g)| {
        let seen = g.at.origin();
        let visible = view.is_none_or(|(lo, hi)| {
            let (x, y) = (seen.x as f32, seen.y as f32);
            x + CHUNK as f32 >= lo.x && x <= hi.x && y + CHUNK as f32 >= lo.y && y <= hi.y
        });
        // (Off screen, and drawn once: what changed waits, its flags kept,
        // till it comes within a chunk of the view. Falling sand and blood
        // out of sight were redrawn every tick.)
        if !visible && g.drawn {
            return;
        }
        let fresh = !std::mem::replace(&mut g.drawn, true);
        // (Each layer redrawn only when its own cells changed.)
        let hidden = drifting.0.get(&chunk.pos).copied();
        let dirty = chunk.take_render_dirty() || fresh || hidden != g.hidden;
        g.hidden = hidden;
        let bg_dirty = chunk.take_bg_render_dirty() || fresh;
        let o = chunk.pos.origin();
        // (The background's shaded by the front: redrawn when what's solid
        // in front changes.)
        let ground: Option<Vec<i32>> = if dirty || bg_dirty {
            (0..N as i32).map(|lx| generator.surface_hint(o.x + lx)).collect()
        } else {
            None
        };
        let mut reshade = false;
        if dirty {
            let basin = BasinWater::at(generator.as_ref(), o);
            rebuild(&mut g.front, sim.world.seed(), chunk.cells(), mats, o, &climate, false, ground.as_deref(), None, g.hidden.as_ref(), basin);
            g.aero = aerolite_box(chunk.cells(), aerolite);
            let solid = solid_mask(chunk.cells(), mats);
            reshade = solid != g.solid;
            g.solid = solid;
        }
        if bg_dirty || reshade {
            rebuild(&mut g.back, sim.world.seed(), chunk.background(), mats, o, &climate, true, ground.as_deref(), Some(chunk.cells()), None, None);
        }
        for (layer, dirty) in [(&mut g.front, dirty), (&mut g.back, bg_dirty || reshade)] {
            let animate = sway_now && visible && (!layer.plants.is_empty() || !layer.surface.is_empty() || !layer.gas.is_empty() || !layer.webs.is_empty() && swinging);
            layer.composed = dirty || animate || (sway_now && visible && !layer.faces.is_empty());
            if layer.composed {
                let mut out = std::mem::take(&mut layer.out);
                out.resize(N * N * 4, 0);
                compose(layer, &mut out, (seen.x, seen.y), &sway, &springs, &waves, &webs);
                if let Some(light) = &lighting {
                    for p in layer.surface.iter().filter(|p| p.cave_water) {
                        let (x, y) = (seen.x + p.x as i32, seen.y + p.y as i32);
                        let lift = waves.lift(x, y, &sway).clamp(-(p.depth as i32), p.room as i32);
                        let crest = p.y as i32 + lift;
                        // A broken reflection follows the moving surface.
                        // The shimmer falls away rapidly below the crest.
                        // The pale line reflected from the far bank is
                        // composited only over the actual moving crest.
                        let bank = if p.rgba[3] < 255 { light.cave_rim(x, y) * 0.51 } else { 0.0 };
                        let incoming = light.value(x, y + 12).max(light.value(x, y + 34) * 0.85).max(bank);
                        for k in 0..=(p.depth as i32 + lift).min(4) {
                            let i = px(p.x as usize, (crest - k) as usize);
                            let gleam = relief::ripple(x, k, sway.t, incoming);
                            for c in &mut out[i..i + 3] {
                                *c = c.saturating_add(gleam);
                            }
                        }
                    }
                    for face in &layer.faces {
                        face.shade(&mut out, seen, light, &sim.world, chunk);
                    }
                }
                layer.out = out;
            }
        }
    });
    drop(jobs);
    // (Into the images, on the main thread.)
    for g in gfx.0.values_mut() {
        for layer in [&mut g.front, &mut g.back] {
            if !std::mem::take(&mut layer.composed) {
                continue;
            }
            let Some(mut image) = images.get_mut(&layer.image) else { continue };
            let Some(data) = image.data.as_mut() else { continue };
            data.copy_from_slice(&layer.out);
        }
    }
    // The aerolite in view (a margin round it), merged where it touches:
    // a patch an island.
    let mut boxes: Vec<(Vec2, Vec2)> = gfx
        .0
        .values()
        .filter_map(|g| {
            let (lo, hi) = g.aero?;
            let o = g.at.origin();
            let (lo, hi) = (Vec2::new((o.x + lo.x) as f32, (o.y + lo.y) as f32), Vec2::new((o.x + hi.x + 1) as f32, (o.y + hi.y + 1) as f32));
            view.is_none_or(|(a, b)| hi.x >= a.x - 200.0 && lo.x <= b.x + 200.0 && hi.y >= a.y - 200.0 && lo.y <= b.y + 200.0).then_some((lo, hi))
        })
        .collect();
    let touch = |a: &(Vec2, Vec2), b: &(Vec2, Vec2)| a.0.x <= b.1.x + 2.0 && b.0.x <= a.1.x + 2.0 && a.0.y <= b.1.y + 2.0 && b.0.y <= a.1.y + 2.0;
    let mut merged: Vec<(Vec2, Vec2)> = Vec::new();
    while let Some(mut b) = boxes.pop() {
        // (Grown till nothing left touches it.)
        loop {
            let before = boxes.len();
            boxes.retain(|o| {
                if touch(&b, o) {
                    b = (b.0.min(o.0), b.1.max(o.1));
                    false
                } else {
                    true
                }
            });
            if boxes.len() == before {
                break;
            }
        }
        merged.push(b);
    }
    glow.0 = merged;
}

#[derive(Component)]
struct Dust;

/// One slow drifting mote per patch of air. The position follows the
/// world, independent of the camera. Draw behind the player and under
/// the light pass, so a dead torch leaves absolutely nothing to see.
fn cave_dust(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<SimWorld>,
    images: Res<Assets<Image>>,
    shroud: Res<crate::light::VisibilityShroud>,
    camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>,
    mut motes: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<Dust>>,
) {
    let mut pool = motes.iter_mut();
    if let Ok((tf, loader)) = camera.single()
        && let Some(light) = shroud.surface_light(&images)
    {
        let centre = tf.translation().truncate();
        let lo = (centre - loader.half_extent).as_ivec2();
        let hi = (centre + loader.half_extent).as_ivec2();
        let t = time.elapsed_secs();
        let mut count = 0;
        let water = sim.materials().id("water");
        const PITCH: i32 = 29;
        'columns: for u in lo.x.div_euclid(PITCH) - 1..=hi.x.div_euclid(PITCH) + 1 {
            let Some(ground) = sim.generator.surface_hint(u * PITCH) else { continue };
            let ceiling = (ground - 88).min(hi.y + PITCH);
            for v in lo.y.div_euclid(PITCH) - 1..=ceiling.div_euclid(PITCH) {
                let h = platypus_sim::rng::hash(&[u as u64, v as u64, 0xD057]);
                let phase = (h & 255) as f32 * 0.025;
                let angle = phase + t * (0.29 + ((h >> 8) & 15) as f32 * 0.023);
                let x = u * PITCH + ((h >> 12) % PITCH as u64) as i32 + (angle.sin() * 8.0) as i32;
                let y = v * PITCH + ((h >> 20) % PITCH as u64) as i32 + ((angle * 1.3 + phase).cos() * 12.0) as i32;
                let lit = light.value(x, y);
                if lit < 0.20 { continue; }
                let Some(cell) = sim.world.get(CellPos::new(x, y)) else { continue };
                let submerged = Some(cell.material) == water;
                if !cell.is_air() && !submerged { continue; }
                let alpha = (lit - 0.2).min(0.52);
                let color = if submerged {
                    // Suspended silt drifts through the beam without flashing.
                    Color::srgba(0.56, 0.67, 0.70, alpha * 0.30)
                } else {
                    Color::srgba(0.95, 0.90, 0.82, alpha * (0.59 + 0.4 * (angle * 2.3).sin()))
                };
                let pos = Vec3::new(x as f32 + 0.5, y as f32 + 0.5, -0.04);
                if let Some((mut sprite, mut tf, mut vis)) = pool.next() {
                    sprite.color = color;
                    tf.translation = pos;
                    *vis = Visibility::Inherited;
                } else {
                    commands.spawn((Dust, Sprite::from_color(color, Vec2::ONE), Transform::from_translation(pos)));
                }
                count += 1;
                if count >= 160 {
                    break 'columns;
                }
            }
        }
    }
    for (_, _, mut vis) in pool {
        *vis = Visibility::Hidden;
    }
}

/// Creatures in foliage part it: every tile near a body is pulled towards a
/// pose bent away from the body (strongest right next to it) and along its
/// direction of travel. When the body leaves, the springs wobble back.
/// Glowing fungi shed motes that drift up. Only on screen; each cell by
/// chance. (Crystals and gems glimmer in the light instead: `light`.)
fn sparkle(
    mut commands: Commands,
    time: Res<Time>,
    gfx: Res<ChunkGfxs>,
    shroud: Res<crate::light::VisibilityShroud>,
    camera: Query<(&GlobalTransform, &ChunkLoader), With<MainCamera>>,
    mut live: Query<(Entity, &mut Sparkle, &mut Sprite, &mut Transform)>,
    mut seed: Local<u64>,
) {
    let dt = time.delta_secs();
    let mut count = 0;
    for (e, mut s, mut sprite, mut tf) in &mut live {
        s.age += dt;
        if s.age >= s.life {
            commands.entity(e).despawn();
            continue;
        }
        count += 1;
        tf.translation += (s.vel * dt).extend(0.0);
        let a = (std::f32::consts::PI * s.age / s.life).sin() * shroud.at(tf.translation.truncate());
        sprite.color = Color::srgba(s.rgb[0], s.rgb[1], s.rgb[2], a);
    }
    let Ok((tf, loader)) = camera.single() else { return };
    let c = tf.translation().truncate();
    let (lo, hi) = (c - loader.half_extent, c + loader.half_extent);
    let mut roll = || {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*seed >> 33) as f32 / (1u64 << 31) as f32
    };
    for g in gfx.0.values() {
        let o = g.at.origin();
        if (o.x as f32) > hi.x || (o.x + CHUNK) as f32 <= lo.x || (o.y as f32) > hi.y || (o.y + CHUNK) as f32 <= lo.y {
            continue;
        }
        for layer in [&g.front, &g.back] {
            for gl in &layer.glints {
                if count >= MAX_SPARKLES {
                    return;
                }
                let at = Vec2::new(o.x as f32 + gl.x as f32 + 0.5, o.y as f32 + gl.y as f32 + 0.5);
                if shroud.at(at) < 0.15 {
                    continue;
                }
                if roll() < dt / 60.0 {
                    let rgb = gl.rgb.map(|c| (c as f32 / 255.0 * 0.7 + 0.3).min(1.0));
                    let vel = Vec2::new((roll() - 0.5) * 6.0, 3.0 + roll() * 6.0);
                    commands.spawn((Sparkle { age: 0.0, life: 2.0 + roll() * 2.0, vel, rgb }, Sprite::from_color(Color::NONE, Vec2::ONE), Transform::from_translation(at.extend(Z_SPARKLES))));
                    count += 1;
                }
            }
        }
    }
}

fn excite_foliage(time: Res<Time>, mut springs: ResMut<FoliageSprings>, bodies: Query<&Kinematics, Without<crate::creatures::Dormant>>, players: Query<&Kinematics, With<crate::creatures::player::LocalPlayer>>) {
    let dt = time.delta_secs().min(0.05);
    // (Only what could be on screen: it's for the eye.)
    let near: Vec<Vec2> = players.iter().map(|k| k.body.pos).collect();
    for k in &bodies {
        if near.iter().any(|p| p.distance(k.body.pos) < FOLIAGE_NEAR) {
            springs.push(&k.body, dt);
        }
    }
    springs.relax(dt);
}

/// What a blast's shockwave (`fx::Shocks`) does as it passes, for the eye:
/// the grass and leaves thrown flat away from it, a pool's surface knocked
/// down, dust blown off the ground. Along the ground only what the blast
/// has a clear line to (not through a wall).
fn shock_world(sim: Res<SimWorld>, shocks: Res<crate::fx::Shocks>, mut springs: ResMut<FoliageSprings>, mut waves: ResMut<WaterWaves>, mut sparks: ResMut<crate::vfx::Sparks>) {
    let world = &sim.world;
    let mats = sim.materials();
    let kind = |x: i32, y: i32| world.get(CellPos::new(x, y)).filter(|c| !c.is_air()).map(|c| (c, mats.phys(c.material).kind));
    for s in &shocks.0 {
        let (r0, r1, hard) = (s.was, s.front(), s.strength());
        if r1 <= r0 {
            continue;
        }
        springs.gust(s.at, r0, r1, hard);
        // (From over the crater, to just over the ground there.)
        let eye = s.at + Vec2::Y * s.radius * 0.5;
        let clear = |to: Vec2| {
            let far = eye.distance(to);
            let dir = (to - eye) / far.max(1.0);
            (0..).map(|i| s.radius + i as f32 * 3.0).take_while(|&d| d < far - 4.0).all(|d| {
                let p = eye + dir * d;
                !kind(p.x.floor() as i32, p.y.floor() as i32).is_some_and(|(_, k)| k == Kind::Static)
            })
        };
        let tall = (r1 * 0.6).min(SHOCK_TALL) as i32;
        for side in [-1.0f32, 1.0] {
            let (a, b) = ((s.at.x + side * r0).floor() as i32, (s.at.x + side * r1).floor() as i32);
            for x in a.min(b)..a.max(b) {
                // The ground or the pool there: the first thing under air.
                let y0 = s.at.y as i32;
                let Some(y) = (y0 - tall..=y0 + tall).rev().find(|&y| kind(x, y).is_some() && kind(x, y + 1).is_none()) else { continue };
                let Some((c, k)) = kind(x, y) else { continue };
                if !clear(Vec2::new(x as f32 + 0.5, y as f32 + 4.0)) {
                    continue;
                }
                if k == Kind::Liquid {
                    waves.kick(x, y, -SHOCK_KICKS * hard);
                } else if matches!(k, Kind::Static | Kind::Powder) && x.rem_euclid(2) == 0 {
                    let colors = mats.def(c.material).colors.clone();
                    if !colors.is_empty() {
                        let e = crate::magic::runes::Emitter { colors, speed: SHOCK_DUST.speed * (0.4 + 0.6 * hard), ..SHOCK_DUST.clone() };
                        sparks.emit(&e, 1 + (hard * 2.0) as usize, Vec2::new(x as f32 + 0.5, y as f32 + 1.5), Vec2::new(side, 0.45).normalize(), Vec2::ZERO);
                    }
                }
            }
        }
    }
}

/// How far over or under a blast its shockwave looks for ground (cells),
/// and how hard it knocks a pool's surface down (cells a second).
const SHOCK_TALL: f32 = 48.0;
const SHOCK_KICKS: f32 = 45.0;
/// The dust it blows off the ground (the ground's colours), low and away.
static SHOCK_DUST: std::sync::LazyLock<crate::magic::runes::Emitter> = std::sync::LazyLock::new(|| crate::magic::runes::Emitter {
    count: 1.0,
    life: (0.3, 0.9),
    colors: vec![],
    speed: 190.0,
    spread: 0.4,
    gravity: 50.0,
    drag: 3.0,
    size: 1.0,
    jitter: 0.0,
    glow: false,
});

impl FoliageSprings {
    /// A shockwave's front, between `from` and `to` cells out from `at`
    /// this frame: the foliage there's thrown away from it.
    fn gust(&mut self, at: Vec2, from: f32, to: f32, hard: f32) {
        let (c0, c1) = (((at.x - to) as i32) >> SPRING_COL_BITS, ((at.x + to) as i32) >> SPRING_COL_BITS);
        let (r0, r1) = (((at.y - to) as i32) >> SPRING_ROW_BITS, ((at.y + to) as i32) >> SPRING_ROW_BITS);
        for col in c0..=c1 {
            let dx = ((col << SPRING_COL_BITS) + 1) as f32 - at.x;
            for row in r0..=r1 {
                let dy = ((row << SPRING_ROW_BITS) + 4) as f32 - at.y;
                let d = dx.hypot(dy);
                if d >= from && d < to {
                    self.springs.entry((col, row)).or_default().vel += dx.signum() * Self::GUST * hard;
                }
            }
        }
    }

    /// How fast a shockwave at its hardest throws the foliage (cells a second).
    const GUST: f32 = 60.0;

    /// How far (cells beyond its half-width) a body parts the foliage.
    const REACH: f32 = 17.0;

    fn push(&mut self, b: &platypus_physics::Body, dt: f32) {
        let speed = b.vel.length();
        let reach = b.half.x + Self::REACH;
        let (x0, x1) = ((b.pos.x - reach) as i32, (b.pos.x + reach) as i32);
        let (y0, y1) = ((b.pos.y - b.half.y - 3.0) as i32, (b.pos.y + b.half.y) as i32);
        // A body in the grass holds it parted; moving through, parts it further
        // and drags it along the direction of travel.
        let effort = (0.75 + speed / 600.0).min(1.2);
        for col in (x0 >> SPRING_COL_BITS)..=(x1 >> SPRING_COL_BITS) {
            let cx = ((col << SPRING_COL_BITS) + 1) as f32;
            let dx = cx - b.pos.x;
            let edge = 1.0 - dx.abs() / reach;
            if edge <= 0.0 {
                continue;
            }
            let close = edge.powf(0.6);
            let target = dx.signum() * 6.0 * close * effort + b.vel.x * 0.01;
            for row in (y0 >> SPRING_ROW_BITS)..=(y1 >> SPRING_ROW_BITS) {
                let s = self.springs.entry((col, row)).or_default();
                // Strong enough to win against the grass's own springiness.
                s.vel += (target - s.disp) * 450.0 * close * dt;
            }
        }
    }

    /// Underdamped: a few wobbles, then rest (settled springs are dropped).
    fn relax(&mut self, dt: f32) {
        const STIFFNESS: f32 = 55.0;
        const DAMPING: f32 = 5.0;
        self.springs.retain(|_, s| {
            s.vel += (-STIFFNESS * s.disp - DAMPING * s.vel) * dt;
            s.disp = (s.disp + s.vel * dt).clamp(-6.0, 6.0);
            s.disp.abs() > 0.02 || s.vel.abs() > 0.05
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use platypus_physics::Body;

    const DT: f32 = 1.0 / 120.0;

    #[test]
    fn basin_water_loses_detail_with_depth_and_matches_at_chunk_edges() {
        let tint = |coverage, x, depth| {
            let mut c = [40, 85, 119, 255];
            BasinWater { level: 300, coverage }.tint(&mut c, x, N / 2, 300 - depth);
            c
        };
        assert_eq!(tint([0.0; 4], 0, 0), [40, 85, 119, 255]);
        assert_eq!(tint([1.0, 0.0, 1.0, 1.0], N, 10), tint([0.0, 0.0, 1.0, 0.0], 0, 10));
        assert!(tint([1.0; 4], 0, 0)[3] < tint([1.0; 4], 0, 170)[3]);
        let alpha = |d| tint([1.0; 4], 0, d)[3];
        assert!(alpha(1_500) < 150);
        for d in 1..=1_500 {
            assert!((alpha(d - 1)..=alpha(d - 1) + 1).contains(&alpha(d)));
        }
    }

    /// A body dropped through a pool's surface pushes it down there; the
    /// wave runs out along the surface, comes back off the pool's ends
    /// (it never leaves the pool), and it all settles: no springs left.
    #[test]
    fn a_wave_runs_along_a_pool_comes_back_off_its_ends_and_dies() {
        let mut waves = WaterWaves::default();
        // (A pool from column 0 to 99, its surface at row 10.)
        let pool = |x: i32, y: i32| ((y - 10).abs() <= WAVE_OFF && (0..100).contains(&x)).then_some(10);
        let b = Body::new(Vec2::new(50.0, 10.0), Vec2::new(5.0, 14.0));
        for _ in 0..12 {
            waves.push(b.pos, b.half.x, Vec2::new(0.0, -250.0), DT, |x| pool(x, 10));
            waves.relax(DT, pool);
        }
        assert!(waves.disp(50, 10) < -1.0, "pushed down under it: {}", waves.disp(50, 10));
        assert_eq!(waves.disp(20, 10), 0.0, "not there yet");
        let (mut far, mut most) = (0.0f32, 0.0f32);
        for _ in 0..(1.5 / DT) as usize {
            waves.relax(DT, pool);
            far = far.max(waves.disp(20, 10).abs());
            most = most.max(waves.springs.values().fold(0.0, |m, s| m.max(s.disp.abs())));
        }
        assert!(far > 0.4, "the wave reached 30 cells off: {far}");
        assert!(most <= WAVE_MOST as f32);
        assert!(waves.springs.iter().all(|(&(x, _), w)| pool(x, w.row).is_some()), "none of it outside the pool");
        for _ in 0..(20.0 / DT) as usize {
            waves.relax(DT, pool);
        }
        assert!(waves.springs.is_empty(), "settled: {} springs left", waves.springs.len());
    }

    /// A drop landing kicks its column down, and the ring runs out from it.
    #[test]
    fn a_drop_landing_makes_a_ripple_that_runs_out() {
        let mut waves = WaterWaves::default();
        let pool = |x: i32, y: i32| ((y - 10).abs() <= WAVE_OFF && (0..100).contains(&x)).then_some(10);
        waves.kick(50, 10, -60.0);
        let mut far = 0.0f32;
        for _ in 0..(1.0 / DT) as usize {
            waves.relax(DT, pool);
            far = far.max(waves.disp(40, 10).abs());
        }
        assert!(far > 0.15, "the ripple reached 10 cells off: {far}");
        for _ in 0..(20.0 / DT) as usize {
            waves.relax(DT, pool);
        }
        assert!(waves.springs.is_empty());
    }

    #[test]
    fn grass_parts_visibly_around_someone_in_it_and_settles_after() {
        let mut springs = FoliageSprings::default();
        let player = Body::new(Vec2::new(100.0, 20.0), Vec2::new(8.0, 16.0));
        for _ in 0..30 {
            springs.push(&player, DT);
            springs.relax(DT);
        }
        // Grass a few cells to the right of the player (~blade height 5).
        let right = springs.disp(106, 14);
        let left = springs.disp(93, 14);
        assert!(right > 1.5, "grass beside the player bends away visibly: {right}");
        assert!(left < -1.5, "…on both sides: {left}");
        for _ in 0..360 {
            springs.relax(DT);
        }
        assert!(springs.springs.is_empty(), "and it all settles within 3 s once they leave");
    }

    #[test]
    fn running_past_swings_the_grass_and_it_wobbles_back() {
        let mut springs = FoliageSprings::default();
        let mut runner = Body::new(Vec2::new(100.0, 20.0), Vec2::new(8.0, 16.0));
        runner.vel = Vec2::new(95.0, 0.0);
        // Follow one patch of grass the runner passes at x = 130.
        // A swing = clearly bent (>0.1 cell) the opposite way from the last clear bend.
        let (mut peak, mut last_side, mut swings) = (0.0f32, 0.0f32, 0);
        for frame in 0..360 {
            if frame < 90 {
                runner.pos.x += runner.vel.x * DT;
                springs.push(&runner, DT);
            }
            springs.relax(DT);
            let d = springs.disp(130, 14);
            peak = peak.max(d.abs());
            let gone = runner.pos.x - runner.half.x - FoliageSprings::REACH > 131.0;
            if d.abs() > 0.1 {
                if gone && last_side != 0.0 && d.signum() != last_side {
                    swings += 1;
                }
                last_side = d.signum();
            }
        }
        assert!(peak > 2.0, "the grass swings well over a cell as the runner passes: {peak}");
        assert!(swings >= 2, "and wobbles back and forth after ({swings} swings)");
    }
}
