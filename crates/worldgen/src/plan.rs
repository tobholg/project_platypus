//! The world plan (DESIGN §3.1): what is decided once from the seed, before
//! any chunk: the world's size, sea level and vertical bands, biomes, the
//! surface with its mountains, oceans and lakes, sky islands, forests, the
//! climate. Chunks rasterise from it and never read each other, so any chunk
//! can be generated at any time, on any thread, by any co-op peer.

use noise::{Fbm, MultiFractal, NoiseFn, Perlin};
use platypus_sim::climate::CLIMATE_COLUMNS;
use platypus_sim::rng::{Rng, hash};
use platypus_sim::{CHUNK, Climate};

use crate::biome::Biome;
use crate::flora::{Forest, Species};
use crate::islands::{self, Island, IslandCell};
use crate::caves::{self, Caves};
use crate::structures::{self, Structure, Structures};

/// World sizes. `Large` is the world we play in (196 608 × 49 152 cells);
/// `Medium` is the reference world the plan's sizes are written for (a
/// quarter as wide, half as deep); `Small` is quick to look at and to test
/// with (the reference scaled down; small things like hills and trees keep
/// their size). Everything is sized from the preset (`Scale`): a bigger
/// world has more of everything, not bigger things.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Small,
    Medium,
    Large,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Small, Preset::Medium, Preset::Large];

    /// Size in chunks: (width, height).
    pub fn chunks(self) -> (i32, i32) {
        match self {
            Preset::Small => (192, 96),
            Preset::Medium => (768, 384),
            Preset::Large => (3_072, 768),
        }
    }

    /// Chunks of space over the sky (the void: no gravity, no air), on
    /// top of its height (`chunks`): the land and the sky as they were.
    pub fn space_chunks(self) -> i32 {
        match self {
            Preset::Small => 32,
            Preset::Medium => 96,
            Preset::Large => 256,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Preset::Small => "small",
            Preset::Medium => "medium",
            Preset::Large => "large",
        }
    }

    pub fn from_name(name: &str) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.name() == name)
    }
}

/// Vertical bands, top to bottom (DESIGN §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Band {
    Sky,
    Peaks,
    Surface,
    Underground,
    Caverns,
    Deep,
    Underworld,
}

impl Band {
    pub const ALL: [Band; 7] = [Band::Sky, Band::Peaks, Band::Surface, Band::Underground, Band::Caverns, Band::Deep, Band::Underworld];

    pub fn name(self) -> &'static str {
        match self {
            Band::Sky => "sky",
            Band::Peaks => "peaks",
            Band::Surface => "surface",
            Band::Underground => "underground",
            Band::Caverns => "caverns",
            Band::Deep => "deep",
            Band::Underworld => "underworld",
        }
    }
}

/// Where each band below the sky starts, in cells above (+) or below (−)
/// sea level, in the reference world; smaller heights scale them.
const BAND_TOPS: [i32; 6] = [3_750, 1_200, -300, -3_750, -10_500, -16_500];
/// The world the sizes here are written for (the `medium` preset). A smaller
/// world is this one scaled down; a bigger one has more of everything, each
/// the size it is here (`Scale`).
const REF_WIDTH: f64 = 49_152.0;
const REF_HEIGHT: f64 = 24_576.0;
/// Sea level, as a share of the reference world's height (a quarter from
/// the top).
const SEA_LEVEL: f64 = 0.75;
/// A world taller than the reference: this share of the extra height goes
/// to the sky (over the peaks), the rest below the surface...
const EXTRA_SKY: f64 = 0.2;
/// ... shared out as the floors of the bands in `BAND_TOPS` sink: the
/// underground a little taller, the caverns and the deep most, the
/// underworld as it is.
const EXTRA_BELOW: [f64; 6] = [0.0, 0.0, 0.0, 0.12, 0.56, 1.0];

/// How a world's size compares with the reference world's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    /// Sizes (a mountain, a biome's breadth, a lake, a chasm) across and
    /// up: the world's share of the reference, never over 1. A bigger world
    /// has more of each, not bigger ones.
    pub size: (f64, f64),
    /// Counts across the world (how many mountains, lakes, crypts...): its
    /// width's share of the reference's (4 in `large`, ¼ in `small`).
    pub count: f64,
}

impl Scale {
    pub fn of(width: i32, height: i32) -> Scale {
        let (w, h) = (width as f64 / REF_WIDTH, height as f64 / REF_HEIGHT);
        Scale { size: (w.min(1.0), h.min(1.0)), count: w }
    }

    /// The greatest of a kind (a great lake, a great hall, the biggest
    /// flooded chambers) is this many times its plain size: more in a
    /// bigger world (1.5 in `small`, 2 in the reference, 2.5 in `large`).
    /// (Sizes don't grow past the reference's; the greatest do.)
    pub fn grand(&self) -> f64 {
        (2.0 + 0.25 * self.count.log2()).clamp(1.25, 3.0)
    }
}

/// Sea level and the floors of the bands (`Band::ALL` order) for a world
/// this tall: the reference's scaled down, or, taller, the reference's with
/// the extra height shared out (`EXTRA_SKY`, `EXTRA_BELOW`).
/// The high air's layers over a sky band from `floor` to the sky's top
/// (`height`), and space over it to the world's top (`space` more).
fn sky_layers(floor: i32, height: i32, space: i32) -> crate::SkyLayers {
    let (lo, span) = (floor as f64, (height - 1 - floor) as f64);
    let at = |share: f64| (lo + share * span) as i32;
    crate::SkyLayers { jet: (at(JET.0), at(JET.1)), thin_from: at(THIN_FROM), weightless: (at(WEIGHTLESS.0), at(WEIGHTLESS.1)), top: height + space - 1 }
}

fn bands(height: i32, sy: f64) -> (i32, [i32; 7]) {
    let extra = (height as f64 - REF_HEIGHT).max(0.0);
    let above = REF_HEIGHT * (1.0 - SEA_LEVEL) * sy + extra * EXTRA_SKY;
    let sea_level = height - above as i32;
    let below = extra * (1.0 - EXTRA_SKY);
    let mut floors = [0; 7];
    for (i, top) in BAND_TOPS.iter().enumerate() {
        floors[i] = sea_level + (*top as f64 * sy - EXTRA_BELOW[i] * below) as i32;
    }
    (sea_level, floors)
}
/// °C at sea level (before a biome's warmth).
const SURFACE_TEMP: i32 = 15;
/// Cells of climb per 1 °C colder (large world): 0 °C at +1 350 in a
/// temperate biome, so snow caps the mountains.
const CELLS_PER_DEGREE_UP: f64 = 90.0;
/// Above the peaks the air warms again, 1 °C per this many cells (large
/// world): the sky islands are mild while the summits are the coldest place.
const INVERSION: f64 = 27.0;
/// °C warmer at the bottom of the world than at sea level, and at the
/// caverns' floor (mild: their flooded basins never scald, under a desert
/// either, whose +18 comes on top; the deep heats the rest of the way).
const WARMER_AT_BOTTOM: i32 = 85;
const WARMER_AT_CAVERNS_FLOOR: i32 = 18;
/// Broadleaf trees grow where the ground is at least this warm (°C);
/// conifers down to `CONIFER_LINE`, snowy where it freezes.
const TREE_LINE: i32 = 4;
/// How wide a stand of one kind of tree runs (cells).
const STAND: i32 = 1_300;
const CONIFER_LINE: i32 = -18;

// Reference-world sizes (`Scale`: smaller worlds scale them down; bigger ones
// keep them, and have more of each).
/// The great ocean, at each end (one across the seam): this wide in the
/// reference world, and wider in a wider one (by its width's share to the
/// power `OCEAN_GROWS`: large ~10 000 a side, small ~1 200).
const OCEAN_WIDTH: f64 = 3_500.0;
const OCEAN_GROWS: f64 = 0.76;
/// Its bed, from the beach out (shares of its width): a shelf this wide and
/// this deep (a share of the bed's depth), a slope this wide down to the
/// bed, the bed (a share of the underground band's depth), and a trench
/// this wide at the seam (between the two ends) this deep.
const OCEAN_SHELF: (f64, f64) = (0.15, 0.06);
const OCEAN_SLOPE: f64 = 0.12;
const OCEAN_BED: f64 = 0.8;
const OCEAN_TRENCH: (f64, f64) = (0.12, 0.98);
/// The sunken city's site, kept flat on the left end's bed (from x, to x:
/// shares of the ocean's width from the world's edge).
const SUNKEN_CITY: (f64, f64) = (0.225, 0.625);
/// No cave or chasm opens within this of the ocean's water (cells): it
/// would drain into it.
pub(crate) const OCEAN_SEAL: i32 = 60;
const REGION_WIDTH: (f64, f64) = (5_000.0, 11_500.0);
/// Biome borders blend over this many cells each side.
const BLEND: f64 = 900.0;
/// Lone massifs outside the mountain ranges (large world).
const MOUNTAINS: f64 = 1.5;
/// A mountain range: a peak every so often across the region, each a massif.
const RANGE_STEP: (f64, f64) = (1_350.0, 2_100.0);
const RANGE_HALF_WIDTH: (f64, f64) = (1_275.0, 2_100.0);
const RANGE_PEAK: (f64, f64) = (1_600.0, 2_600.0);
/// The ridge a range's peaks stand on (large world).
const RANGE_BODY: (f64, f64) = (1_050.0, 1_500.0);
const MOUNTAIN_HALF_WIDTH: (f64, f64) = (2_100.0, 4_500.0);
const MOUNTAIN_PEAK: (f64, f64) = (800.0, 1_900.0);
/// No mountain within this of the spawn (the start valley's beyond it).
const SPAWN_CLEAR: f64 = 8_000.0;
/// The start valley (reference world, cells): the plain's half width, and
/// each wood's width beyond it.
const START_PLAIN: f64 = 4_200.0;
const START_WOOD: f64 = 3_000.0;
/// How far either side of the spawn trees are sure to grow (cells): a
/// new player's first logs.
const SPAWN_TREES: i32 = 450;
/// The groves either side of the spawn: from and to this far from it.
const SPAWN_GROVE: (i32, i32) = (70, 295);
/// The village (structures.rs): not in the world for now.
pub(crate) const VILLAGE: bool = false;
const LAKE_BOWLS: f64 = 3.0;
/// A lake's no wider than this many times its depth (a swamp's pools: this).
const LAKE_WIDE: i32 = 22;
const SWAMP_WIDE: i32 = 45;
const ISLANDS: f64 = 24.0;
/// The islands' half-widths (reference cells): most middling, a few great
/// enough for a castle, a wood and a lake (`islands::plan`).
const ISLAND_RX: (f64, f64) = (160.0, 1_000.0);
/// The sea of clouds drawn in the backdrop (far off: under you when you're
/// up among the high islands, over you lower down): this far up the sky
/// band (a share of it).
const CLOUD_SEA_AT: f64 = 0.38;
/// The islands' tops: from this far up the peaks band (a share of it: the
/// lowest just over the peaks, in reach of rocket boots) to this far up the
/// sky band (a share of it: the highest up in the jet stream, light, the
/// lightlands); none within `ISLAND_CLEAR` of the ground under it
/// (reference cells).
const ISLANDS_FROM: f64 = 0.55;
const ISLANDS_TO: f64 = 0.72;
/// The high air (shares of the sky band, up from its floor): the jet
/// stream (from, to: through the highest islands), the air thinning from
/// here (over them: breath runs down, faster the higher), gravity fading
/// from here to nothing here (the higher the island the lighter: about
/// half at 0.65, a third at the top; the void over it, where space is: no
/// gravity, no air).
const JET: (f64, f64) = (0.63, 0.76);
const THIN_FROM: f64 = 0.74;
const WEIGHTLESS: (f64, f64) = (0.45, 0.88);
const ISLAND_CLEAR: f64 = 300.0;
/// Drifters about each island (fewest, most, and one more for each this
/// much of its width), their half-width at most, and how far out from it
/// across and up or down they float (reference cells).
const DRIFTERS: (u32, u32) = (3, 6);
const DRIFTERS_EVERY: i32 = 220;
const DRIFTER_RX: f64 = 44.0;
const DRIFTER_REACH: (f64, f64) = (300.0, 240.0);
/// How far either side a lake's rims are looked for (large world): wider
/// valleys are dry land, not one giant lake.
const LAKE_REACH: f64 = 1_800.0;
const CHASMS: f64 = 0.0;
/// Crypts under ruins in the lowlands (large world), at least this far apart.
const CRYPTS: f64 = 10.0;
const CRYPT_SPACING: f64 = 2_100.0;
/// Castles on the summits (large world).
const CASTLES: f64 = 3.0;
const CHASM_WIDTH: (f64, f64) = (165.0, 360.0);
/// Columns sharing one cavern water table, about (wide enough for a great
/// hall): the stretches between the seas' own are cut about this wide.
pub(crate) const WATER_TABLE_SPAN: i32 = 6_144;
/// Underground seas: this many times the square root of the world's width
/// against the reference's, and one more half the time (large 4-5, the
/// reference 2-3, small 1-2). This big (half-width, half-height: shares of
/// the caverns' height; the first the greatest; never shorter than this
/// many cells), three quarters water; room left round each in its stretch
/// (cells, sized with the world: for what branches off it).
const SEAS: f64 = 2.0;
const SEA_RX: (f64, f64) = (0.33, 0.62);
const SEA_GIANT_RX: (f64, f64) = (0.58, 0.7);
const SEA_RY: (f64, f64) = (0.1, 0.16);
const SEA_RY_LEAST: f64 = 230.0;
const SEA_WATER: f64 = 0.75;
const SEA_ROOM: f64 = 1_500.0;
/// Between two stretches of the water table, a dam of rock from the
/// caverns' floor to over the higher table (and this far over it): this
/// thick either side of the line at least, and up to this much more, its
/// faces wandering (going up, over this many cells).
const DAM: (i32, i32, i32) = (40, 520, 40);
const DAM_WANDER: f64 = 700.0;
/// The caverns' floor (the line between them and the deep) rises and
/// falls this share of the caverns' height, over this many columns.
const FLOOR_WAVE: (f64, f64) = (0.06, 5_200.0);
/// Height of a mountain's cliff bands (large world).
const TERRACE: f64 = 105.0;
/// The steepest the planned ground gets (cells up per cell across): no
/// wall a peak's tip, a terrace's riser or a cliff band made is steeper.
const TALUS: f64 = 2.5;

/// The start (DESIGN §3.1): a wide flat plain round the spawn, a light
/// forest of the start's trees one side of it, the dark wood the other: a
/// deep forest, dense and dim under its canopy even at noon (the dead walk
/// in it by day, spiders keep it), and shallow caverns under it all, each
/// something's (`Caves`' start chambers, `lairs`).
#[derive(Clone, Copy, Debug)]
pub struct StartValley {
    pub plain: (i32, i32),
    pub light: (i32, i32),
    pub dark: (i32, i32),
}

impl StartValley {
    /// Its whole width (from, to).
    pub fn span(&self) -> (i32, i32) {
        (self.light.0.min(self.dark.0), self.light.1.max(self.dark.1))
    }

    /// Which side of the spawn the dark wood is on (-1 left, 1 right).
    pub fn dark_side(&self) -> i32 {
        if self.dark.0 < self.plain.0 { -1 } else { 1 }
    }
}

pub struct WorldPlan {
    pub seed: u64,
    pub preset: Preset,
    /// Size in cells: across, and up to the sky's top (the land and the
    /// sky are laid out by it; space goes on over it, `space` more).
    pub width: i32,
    pub height: i32,
    pub space: i32,
    /// The asteroids in it.
    pub asteroids: crate::space::Space,
    pub sea_level: i32,
    /// The lowest y of each band, in `Band::ALL` order (the underworld's is 0).
    band_floors: [i32; 7],
    biomes: Vec<Biome>,
    /// First air cell above the ground, per world column.
    surface: Vec<i32>,
    /// The plain round the spawn (`start_plain`): from x, to x, its level.
    pub plain: (i32, i32, i32),
    /// The start valley: the plain, a light forest on one side, the dark
    /// wood on the other (which side, from the seed).
    pub start: StartValley,
    /// Water surface per column (first air above the water), or 0 for none.
    water: Vec<i32>,
    /// 0 … 1: how mountainous a column is (overhangs, bare rock).
    rugged: Vec<f32>,
    pub islands: Vec<Island>,
    /// Crystal spires standing on the land (by x).
    pub spires: Vec<Spire>,
    /// Vertical shafts from the surface down into the deep.
    pub chasms: Vec<Chasm>,
    /// Horizontal regions used to place sea branches and great halls.
    /// Only legacy worlds separate them with dams.
    stretches: Vec<Stretch>,
    /// Older saves keep the regional tables used for their stored chunks.
    pub shared_water: bool,
    pub climate: Climate,
    pub forest: Forest,
    /// Trees on the sky islands.
    pub island_forest: Forest,
    /// Crypts, castles, lake chests.
    pub structures: Structures,
    /// Dark-fantasy cell-accurate sites (sanctuary, undertower, mansions, ruins, vaults).
    pub sites: crate::sites::Sites,
    /// Chambers and tunnels underground.
    pub caves: Caves,
    /// The great ocean's width at each end.
    pub ocean: i32,
    /// Per column: the lowest the ocean's bed lies within `OCEAN_SEAL` of
    /// it (`i32::MAX`: no ocean near): nothing opens above that, under the
    /// sea (`by_the_sea`).
    ocean_floor: Vec<i32>,
    /// The sunken city's site on the left end's bed: from x, to x, the bed.
    pub sunken_city: (i32, i32, i32),
    /// The sea of clouds' height (drawn in the backdrop).
    pub cloud_sea: i32,
    /// Small rocks floating free about the islands (the game moves them),
    /// by x.
    pub drifters: Vec<Island>,
}

fn unit(rng: &mut Rng) -> f64 {
    rng.next_u32() as f64 / u32::MAX as f64
}

fn range(rng: &mut Rng, (lo, hi): (f64, f64)) -> f64 {
    lo + unit(rng) * (hi - lo)
}

/// Box blur of a per-column value (prefix sums; `r` cells each side).
fn blur(v: &[f64], r: i32) -> Vec<f64> {
    let n = v.len() as i32;
    let mut prefix = Vec::with_capacity(v.len() + 1);
    prefix.push(0.0);
    for &x in v {
        prefix.push(prefix.last().unwrap() + x);
    }
    (0..n)
        .map(|i| {
            let (a, b) = ((i - r).max(0), (i + r + 1).min(n));
            (prefix[b as usize] - prefix[a as usize]) / (b - a) as f64
        })
        .collect()
}

/// Coarse phases of planning, independent of the game's UI.
#[derive(Clone, Copy, Debug)]
pub enum Planning { Land, Water, Caves, Settlements, Ruins, Forest, Ocean }

impl WorldPlan {
    pub fn new(seed: u64, preset: Preset) -> WorldPlan {
        Self::with_shared_water(seed, preset, true)
    }

    pub fn with_shared_water(seed: u64, preset: Preset, shared_water: bool) -> WorldPlan {
        Self::with_progress(seed, preset, shared_water, |_| {})
    }

    pub fn with_progress(seed: u64, preset: Preset, shared_water: bool, report: impl Fn(Planning)) -> WorldPlan {
        let s = |salt: u64| (hash(&[seed, salt]) & 0xFFFF_FFFF) as u32;
        let mut rng = Rng::seeded(&[seed, 0x9A4B]);
        let (wc, hc) = preset.chunks();
        let (width, height, space) = (wc * CHUNK, hc * CHUNK, preset.space_chunks() * CHUNK);
        let scale = Scale::of(width, height);
        // (Sizes across and up, and counts across.)
        let ((sw, sh), cw) = (scale.size, scale.count);
        let (sea_level, band_floors) = bands(height, sh);
        let sea = sea_level as f64;
        let mid = width / 2;

        // Biome regions, laid out like Terraria's: a forest at the spawn, a
        // tundra towards one edge and a jungle towards the other, a desert
        // somewhere between, temperate land (forest, plains, swamp) around
        // them, oceans at both ends.
        let ocean_w = (OCEAN_WIDTH * cw.powf(OCEAN_GROWS)) as i32;
        // The start valley in the middle: the plain, a wood each side (the
        // dark one's side from the seed); regions out from it to the seas.
        let (ph, wood) = ((START_PLAIN * sw) as i32, (START_WOOD * sw) as i32);
        let dark_left = rng.coin();
        let (v0, v1) = ((mid - ph - wood).max(ocean_w + 1), (mid + ph + wood).min(width - ocean_w - 1));
        // (A small world's regions narrower for its width, so it has all
        // of them: a large world's are the widest.)
        let region_share = 0.55 + 0.45 * (cw.min(4.0) / 4.0);
        let mut left_cuts = vec![v0];
        while *left_cuts.last().unwrap() > ocean_w {
            let mut x0 = (left_cuts.last().unwrap() - (range(&mut rng, REGION_WIDTH) * sw * region_share) as i32).max(ocean_w);
            if x0 - ocean_w < (REGION_WIDTH.0 * sw * 0.5) as i32 {
                x0 = ocean_w;
            }
            left_cuts.push(x0);
        }
        left_cuts.reverse();
        let mut cuts = left_cuts;
        cuts.extend([mid - ph, mid + ph, v1]);
        while *cuts.last().unwrap() < width - ocean_w {
            let mut x1 = (cuts.last().unwrap() + (range(&mut rng, REGION_WIDTH) * sw * region_share) as i32).min(width - ocean_w);
            if width - ocean_w - x1 < (REGION_WIDTH.0 * sw * 0.5) as i32 {
                x1 = width - ocean_w;
            }
            cuts.push(x1);
        }
        let n = cuts.len() - 1;
        let spawn = (0..n).find(|&r| (cuts[r]..cuts[r + 1]).contains(&mid)).unwrap_or(n / 2);
        let mut kinds: Vec<Option<Biome>> = vec![None; n];
        kinds[spawn] = Some(Biome::Plains);
        let (dark_r, light_r) = if dark_left { (spawn - 1, spawn + 1) } else { (spawn + 1, spawn - 1) };
        kinds[dark_r] = Some(Biome::DeepForest);
        kinds[light_r] = Some(Biome::Forest);
        let start = StartValley { plain: (cuts[spawn], cuts[spawn + 1]), light: (cuts[light_r], cuts[light_r + 1]), dark: (cuts[dark_r], cuts[dark_r + 1]) };
        let cold_left = rng.coin();
        let pick = |rng: &mut Rng, lo: usize, hi: usize| if hi > lo { lo + (rng.next_u32() as usize) % (hi - lo) } else { lo };
        // The outer half of each side.
        let (left, right) = ((0, spawn.saturating_sub(1).max(1)), ((spawn + 2).min(n - 1), n));
        let (cold, warm) = if cold_left { (left, right) } else { (right, left) };
        let t = pick(&mut rng, cold.0, (cold.0 + cold.1).div_ceil(2));
        let j = pick(&mut rng, (warm.0 + warm.1) / 2, warm.1);
        for (r, b) in [(t, Biome::Tundra), (j, Biome::Jungle)] {
            if r < n && kinds[r].is_none() {
                kinds[r] = Some(b);
            }
        }
        // A world wider than the reference has one of each of the special
        // biomes per reference's width: more tundra and jungle on their
        // sides (and, below, more ranges, deep forests and deserts).
        // (No more than its regions have room for: one in nine or so each,
        // the rest temperate land.)
        let each = (cw.round().max(1.0) as usize).min((n / 9).max(1));
        for _ in 1..each {
            for ((lo, hi), b) in [((cold.0, (cold.0 + cold.1).div_ceil(2)), Biome::Tundra), (((warm.0 + warm.1) / 2, warm.1), Biome::Jungle)] {
                // (Apart from others of its kind: two side by side make one
                // wide one, and a tundra twice as wide is a treeless waste.)
                let near_kind = |r: usize| [r.wrapping_sub(1), r + 1].iter().any(|&q| q < n && kinds[q] == Some(b));
                let choices: Vec<usize> = (lo..hi.min(n)).filter(|&r| kinds[r].is_none() && r.abs_diff(spawn) >= 2 && !near_kind(r)).collect();
                if !choices.is_empty() {
                    kinds[choices[(rng.next_u32() as usize) % choices.len()]] = Some(b);
                }
            }
        }
        // A mountain range on the cold side, between the tundra and the
        // spawn; a deep forest anywhere else away from the spawn. Each takes a
        // free neighbour too, so they're wide.
        let away = |r: usize| r.abs_diff(spawn) >= 2;
        let free_in = |kinds: &[Option<Biome>], lo: usize, hi: usize| (lo..hi.min(n)).filter(|&r| kinds[r].is_none() && away(r)).collect::<Vec<_>>();
        let grow = |kinds: &mut Vec<Option<Biome>>, rng: &mut Rng, choices: Vec<usize>, b: Biome| {
            if choices.is_empty() {
                return;
            }
            let r = choices[(rng.next_u32() as usize) % choices.len()];
            kinds[r] = Some(b);
            let next: Vec<usize> = [r.wrapping_sub(1), r + 1].into_iter().filter(|&q| q < n && kinds[q].is_none() && q != spawn).collect();
            if !next.is_empty() && rng.coin() {
                kinds[next[(rng.next_u32() as usize) % next.len()]] = Some(b);
            }
        };
        for _ in 0..each {
            let range_choices = free_in(&kinds, cold.0, cold.1);
            grow(&mut kinds, &mut rng, range_choices, Biome::Mountains);
        }
        for _ in 0..each {
            let forest_choices = free_in(&kinds, 0, n);
            grow(&mut kinds, &mut rng, forest_choices, Biome::DeepForest);
        }
        // The desert: anywhere free, not next to the tundra or the range.
        for _ in 0..each {
            let cold_ones: Vec<usize> = (0..n).filter(|&r| matches!(kinds[r], Some(Biome::Tundra | Biome::Mountains))).collect();
            let free: Vec<usize> = (0..n).filter(|&r| kinds[r].is_none() && cold_ones.iter().all(|&c| r.abs_diff(c) > 1)).collect();
            if !free.is_empty() {
                kinds[free[(rng.next_u32() as usize) % free.len()]] = Some(Biome::Desert);
            }
        }
        let temperate = [Biome::Forest, Biome::Plains, Biome::Forest, Biome::Swamp, Biome::Plains];
        for r in 0..n {
            if kinds[r].is_none() {
                let mut b = temperate[(rng.next_u32() as usize) % temperate.len()];
                if r > 0 && kinds[r - 1] == Some(b) {
                    b = if b == Biome::Forest { Biome::Plains } else { Biome::Forest };
                }
                kinds[r] = Some(b);
            }
        }
        let mut regions: Vec<(i32, i32, Biome)> = vec![(0, ocean_w, Biome::Ocean)];
        for r in 0..n {
            regions.push((cuts[r], cuts[r + 1], kinds[r].unwrap_or(Biome::Forest)));
        }
        regions.push((width - ocean_w, width, Biome::Ocean));
        let biomes: Vec<Biome> = regions.iter().flat_map(|&(x0, x1, b)| std::iter::repeat_n(b, (x1 - x0) as usize)).collect();

        // How far into a deep forest (0 at its edge, 1 at its heart).
        let heart: Vec<f32> = {
            let mut h = vec![0.0f32; biomes.len()];
            for &(x0, x1, _) in regions.iter().filter(|r| r.2 == Biome::DeepForest) {
                // Neighbouring deep-forest regions are one forest.
                let (mut a, mut b) = (x0, x1);
                while a > 0 && biomes[a as usize - 1] == Biome::DeepForest {
                    a -= 1;
                }
                while (b as usize) < biomes.len() && biomes[b as usize] == Biome::DeepForest {
                    b += 1;
                }
                let half = (b - a) as f32 / 2.0;
                for x in x0..x1 {
                    h[x as usize] = (1.0 - ((x - a) as f32 - half).abs() / half).clamp(0.0, 1.0);
                }
            }
            h
        };
        let blend = (BLEND * sw).max(60.0) as i32;
        let per_column = |f: fn(Biome) -> f64| blur(&biomes.iter().map(|&b| f(b)).collect::<Vec<_>>(), blend);
        let warmth = per_column(Biome::warmth);

        // The climate: base by height, a biome's warmth across the world.
        let column_width = Climate::column_width_for(width);
        let mut columns = [0i8; CLIMATE_COLUMNS];
        for (i, c) in columns.iter_mut().enumerate() {
            let (a, b) = ((i * column_width as usize).min(width as usize - 1), ((i + 1) * column_width as usize).min(width as usize));
            *c = (warmth[a..b].iter().sum::<f64>() / (b - a) as f64).round() as i8;
        }
        // The land's wetness, left to itself (the world clock's baseline).
        let humid = per_column(Biome::humidity);
        let wet_bits = Climate::wet_bits_for(width);
        let mut wet = [platypus_sim::climate::WET_DEFAULT; platypus_sim::climate::WET_COLUMNS];
        for (i, w) in wet.iter_mut().enumerate() {
            let (a, b) = ((i << wet_bits).min(width as usize - 1), ((i + 1) << wet_bits).min(width as usize));
            if b > a {
                *w = (humid[a..b].iter().sum::<f64>() / (b - a) as f64 * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        let climate = Climate {
            sea_level,
            surface_temp: SURFACE_TEMP,
            cells_per_degree_up: (CELLS_PER_DEGREE_UP * sh).max(1.0) as i32,
            cells_per_degree_mild: ((sea_level - band_floors[4]) / WARMER_AT_CAVERNS_FLOOR).max(1),
            mild_to: band_floors[4],
            cells_per_degree_down: (band_floors[4] / (WARMER_AT_BOTTOM - WARMER_AT_CAVERNS_FLOOR)).max(1),
            columns,
            column_width,
            warm_above: band_floors[0],
            cells_per_degree_inversion: (INVERSION * sh).max(1.0) as i32,
            wet,
            wet_bits,
            weightless: sky_layers(band_floors[0], height, space).weightless,
            cold_from: sky_layers(band_floors[0], height, space).thin_from,
        };

        // The land: rolling hills and cliffs on each biome's lift; oceans
        // shelve down from the beach.
        // (`land`: landforms at their levels, not noise.)
        report(Planning::Land);
        let lie = crate::land::shape(seed, &regions, (v0, v1), sw, sh);
        let mut surface: Vec<f64> = (0..width)
            .map(|x| {
                let mut h = sea + lie[x as usize];
                let from_edge = x.min(width - 1 - x) as f64;
                if from_edge < ocean_w as f64 {
                    let t = 1.0 - from_edge / ocean_w as f64; // 0 at the shore, 1 at the edge
                    // (On the sunken city's site, flat.)
                    let site = smoothstep(-0.03, 0.0, (from_edge / ocean_w as f64 - SUNKEN_CITY.0).min(SUNKEN_CITY.1 - from_edge / ocean_w as f64)) * (x < width / 2) as i32 as f64;
                    h = sea + (h - sea) * (1.0 - site) - ocean_depth(t, sea_level - band_floors[3]);
                }
                h
            })
            .collect();

        // Big lake bowls in the gentler land (rain would fill them anyway).
        let land = |x: i32| matches!(biomes[x as usize], Biome::Plains | Biome::Forest | Biome::Swamp);
        let mut bowls: Vec<(i32, i32)> = Vec::new();
        let mut greats: Vec<(i32, i32)> = Vec::new();
        for _ in 0..(LAKE_BOWLS * cw).round().max(1.0) as usize {
            // (One in three a great lake's, wider and deeper: the first sure
            // to be.)
            let great = bowls.is_empty() || hash(&[seed, 0x6EA7, bowls.len() as u64]) % 3 == 0;
            let grand = scale.grand();
            for _try in 0..100 {
                let half = (range(&mut rng, (600.0, 1_200.0)) * sw.max(0.4) * if great { grand } else { 1.0 }) as i32;
                let cx = ocean_w + half + (unit(&mut rng) * (width - 2 * (ocean_w + half)) as f64) as i32;
                let clear = (cx - mid).abs() > half + (900.0 * sw) as i32 && bowls.iter().all(|&(bx, bh)| (cx - bx).abs() > half + bh + 300);
                if !clear || !land(cx - half) || !land(cx + half) {
                    continue;
                }
                let depth = range(&mut rng, (135.0, 270.0)) * sh.max(0.4) * if great { grand } else { 1.0 };
                for x in cx - half..=cx + half {
                    // (Its shores shelving in, its bed level across its middle.)
                    let k = 1.0 - ((x - cx) as f64 / half as f64).abs();
                    surface[x as usize] -= depth * smoothstep(0.0, 0.55, k);
                }
                bowls.push((cx, half));
                if great {
                    greats.push((cx, half));
                }
                break;
            }
        }

        // Mountain massifs: a few overlapping peaks each, jagged ridges.
        let ridge = Fbm::<Perlin>::new(s(12)).set_octaves(2).set_frequency(1.0 / 630.0);
        let mut mountains = vec![0.0f64; width as usize];
        let mut placed: Vec<(i32, i32)> = Vec::new();
        let terrace = TERRACE * sh;
        // The ranges first: peak after peak across each mountain region.
        let mut k = 0u64;
        for &(x0, x1, _) in regions.iter().filter(|r| r.2 == Biome::Mountains) {
            // The range's body: a long ridge, so the saddles between peaks
            // stay high and it reads as one chain.
            let body = range(&mut rng, RANGE_BODY) * sh;
            let ramp = (1_350.0 * sw).max(150.0) as i32;
            let rough = Perlin::new(s(59 + k));
            for x in x0..x1 {
                let edge = smoothstep(0.0, 1.0, ((x - x0).min(x1 - x) as f64 / ramp as f64).min(1.0));
                let m = body * edge * (0.85 + 0.15 * rough.get([x as f64 / 900.0, 0.4]));
                mountains[x as usize] = mountains[x as usize].max(m);
            }
            let mut cx = x0 + (range(&mut rng, (450.0, 1_050.0)) * sw) as i32;
            while cx < x1 - (450.0 * sw) as i32 {
                let half = (range(&mut rng, RANGE_HALF_WIDTH) * sw) as i32;
                let peak = range(&mut rng, RANGE_PEAK) * sh;
                k += 1;
                if (cx - mid).abs() > half + (SPAWN_CLEAR * sw) as i32 {
                    massif(&mut mountains, &mut rng, &ridge, &Perlin::new(s(60 + k)), (cx, half, peak), terrace, width);
                    placed.push((cx, half));
                }
                cx += (range(&mut rng, RANGE_STEP) * sw) as i32;
            }
        }
        for _ in 0..(MOUNTAINS * cw).round().max(1.0) as usize {
            for _try in 0..200 {
                let half = (range(&mut rng, MOUNTAIN_HALF_WIDTH) * sw) as i32;
                let peak = range(&mut rng, MOUNTAIN_PEAK) * sh;
                let lo = ocean_w + half + (300.0 * sw) as i32;
                let hi = width - ocean_w - half - (300.0 * sw) as i32;
                if hi <= lo {
                    break;
                }
                let cx = lo + (unit(&mut rng) * (hi - lo) as f64) as i32;
                // Not in the deep forest or on a range (they have their own),
                // nor on the tundra (lifted into the cold, its pine forest
                // was a treeless waste).
                let own = |x: i32| matches!(biomes[x.clamp(0, width - 1) as usize], Biome::DeepForest | Biome::Mountains | Biome::Tundra | Biome::Plains | Biome::Swamp);
                let clear = (cx - mid).abs() > half + (SPAWN_CLEAR * sw) as i32
                    && !own(cx - half) && !own(cx) && !own(cx + half)
                    // Ranges may run into each other (a joined range), but not stack.
                    && placed.iter().all(|&(px, ph)| (cx - px).abs() > (half + ph) * 3 / 5)
                    && bowls.iter().all(|&(bx, bh)| (cx - bx).abs() > half + bh);
                if !clear {
                    continue;
                }
                k += 1;
                massif(&mut mountains, &mut rng, &ridge, &Perlin::new(s(60 + k)), (cx, half, peak), terrace, width);
                placed.push((cx, half));
                break;
            }
        }
        let mut rugged: Vec<f32> = mountains.iter().map(|&m| (m / (525.0 * sh)).min(1.0) as f32).collect();
        // (Past the top of the peaks band the ground rises ever more slowly,
        // so no peak is sliced flat.)
        let top = band_floors[0] as f64 - 225.0 * sh;
        let soft = |h: f64| if h > top { top + (h - top) * 225.0 * sh / (h - top + 225.0 * sh) } else { h };
        let mut surface: Vec<f64> = surface.iter().zip(&mountains).map(|(&h, &m)| soft(h + m).max(band_floors[3] as f64)).collect();
        talus(&mut surface, TALUS);
        let mut surface: Vec<i32> = surface.iter().map(|&h| h as i32).collect();
        // The start: a wide plain round the spawn (a quarter of the land's
        // roll left, so it isn't a table), easing back into the land beyond.
        let plain = start_plain(&mut surface, mid, sw);

        report(Planning::Water);
        let mut water = water_levels(&surface, &biomes, &rugged, (&bowls, &greats, scale.grand()), sea_level, ocean_w, sh, sw, seed, (plain.0, plain.1));
        meadow_pond(&mut surface, &mut water, mid, sw, seed);
        let mut spires = plan_spires(seed, &surface, &biomes, &water, mid, ocean_w, sw, sh);
        for (r, &w) in rugged.iter_mut().zip(&water) {
            if w > 0 {
                *r = 0.0; // no overhangs over a lake
            }
        }

        // Sky islands, through the whole sky: the lowest just over the
        // peaks, none over ground within reach of it.
        let (sky_lo, sky_hi) = (band_floors[0], height - 1);
        let clear = (ISLAND_CLEAR * sh) as i32;
        let islands = islands::plan(
            seed,
            (ISLANDS * cw).round().max(2.0) as usize,
            (ocean_w, width - ocean_w),
            ((band_floors[1] as f64 + ISLANDS_FROM * (sky_lo - band_floors[1]) as f64) as i32, (sky_lo as f64 + ISLANDS_TO * (sky_hi - sky_lo) as f64) as i32),
            (ISLAND_RX.0 * sw.max(0.5), ISLAND_RX.1 * sw.max(0.5)),
            |x0, x1, bottom| (x0..=x1).step_by(8).all(|x| surface[x.clamp(0, width - 1) as usize] + clear < bottom),
        );
        // Drifters about them: small rocks with aerolite hearts, floating
        // free.
        let drifters = islands::drifters(seed, &islands, DRIFTERS, DRIFTERS_EVERY, (14.0, DRIFTER_RX * sw.max(0.5)), ((DRIFTER_REACH.0 * sw.max(0.5)) as i32, (DRIFTER_REACH.1 * sh.max(0.5)) as i32), |x0, x1, bottom| {
            (x0..=x1).step_by(4).all(|x| surface[x.clamp(0, width - 1) as usize] + clear < bottom)
        });

        // Chasms: shafts from the lowland surface straight down into the
        // deep. None now (`CHASMS`): a hole to the bottom of the world in
        // the middle of a meadow isn't how land lies; the way down is by
        // the caves in the hillsides (`caves`).
        let mut chasms: Vec<Chasm> = Vec::new();
        for k in 0..(CHASMS * cw).round() as usize {
            for _try in 0..200 {
                let x = ocean_w + 600 + (unit(&mut rng) * (width - 2 * ocean_w - 1_200) as f64) as i32;
                let w = range(&mut rng, CHASM_WIDTH) * sw.max(0.5);
                let dry = (x - 300..x + 300).all(|x| water[x.clamp(0, width - 1) as usize] == 0 && rugged[x.clamp(0, width - 1) as usize] < 0.15);
                let clear = (x - mid).abs() > (SPAWN_CLEAR * sw) as i32 && chasms.iter().all(|c| (c.x - x).abs() > (3_000.0 * sw) as i32);
                if !dry || !clear {
                    continue;
                }
                chasms.push(Chasm {
                    x,
                    top: surface[x as usize],
                    bottom: band_floors[5] + (600.0 * sh) as i32,
                    width: w,
                    wander: 375.0 * sw.max(0.5),
                    noise: Perlin::new(s(40 + k as u64)),
                });
                break;
            }
        }
        chasms.sort_by_key(|c| c.x);
        let mut seas = plan_seas(seed, (width, ocean_w), band_floors, scale);
        // Keep each sea's size, horizontal position and air gap. Lift the
        // common surface just enough for the deepest bed on small maps.
        let table = shared_water.then(|| {
            let height = (band_floors[3] - band_floors[4]) as f64;
            let deepest = seas.iter().map(|s| s.ry as f64).fold(0.0, f64::max);
            let clearance = FLOOR_WAVE.0 * height + 220.0 + (1.15 + 2.0 * SEA_WATER - 1.0) * deepest;
            band_floors[4] + (height * 0.375).max(clearance).ceil() as i32
        });
        if let Some(level) = table {
            for sea in &mut seas {
                sea.table = level;
                sea.y = level as f32 - (2.0 * SEA_WATER as f32 - 1.0) * sea.ry;
            }
        }
        // A chasm above a sea stops at the final waterline.
        for c in &mut chasms {
            let reach = c.wander + c.width * 3.0;
            for sea in &seas {
                if (c.x as f64 - sea.x as f64).abs() < 1.3 * sea.rx as f64 + reach {
                    c.bottom = c.bottom.max(sea.table);
                }
            }
        }
        let mut stretches = stretches(seed, width, band_floors, scale, &seas);
        if let Some(level) = table {
            for st in &mut stretches {
                st.table = level;
            }
        }

        report(Planning::Caves);
        let mut caves = Caves::plan(
            seed,
            &caves::Ground {
                width,
                span: (band_floors[5] + (150.0 * sh) as i32, *surface.iter().max().expect("a world has columns")),
                surface: &surface,
                rugged: &rugged,
                water: &water,
                caverns_top: band_floors[3],
                deep_top: band_floors[4],
                floor_wave: (FLOOR_WAVE.0 * (band_floors[3] - band_floors[4]) as f64) as i32,
                dam: DAM.0 + DAM.1,
                spawn_x: mid,
                start: start.span(),
                scale,
                stretches: &stretches,
                seas: &seas,
            },
        );
        // (No ruin in a cave's mouth: where the caves open in the hillsides.)
        let mouths: Vec<i32> = caves.tunnels.iter().filter(|t| t.joins.is_none() && t.points[0].1 > surface[(t.points[0].0 as i32).clamp(0, width - 1) as usize] as f32).map(|t| t.points[0].0 as i32).collect();
        // (Nor a crystal spire standing in one.)
        spires.retain(|s| mouths.iter().all(|&m| (s.x as i32 - m).abs() > 150));
        report(Planning::Settlements);
        let mut pre_structures = castles(seed, &surface, &biomes, width, scale);
        if VILLAGE {
            pre_structures.extend(structures::village(plain, mid, &|x| surface[x.clamp(0, width - 1) as usize]));
        }
        pre_structures.extend(sunken(&surface, &water, &biomes, sh));
        let pre = Structures::new(pre_structures.clone());
        let near_sea = |x: i32, y: i32, rx: i32, ry: i32| {
            caves.seas.iter().any(|s| (x as f32 - s.x).abs() < s.rx + rx as f32 + 120.0 && (y as f32 - s.y).abs() < s.ry + ry as f32 + 120.0)
                || caves.halls.iter().any(|h| (x as f32 - h.x).abs() < h.rx + rx as f32 + 80.0 && (y as f32 - h.y).abs() < h.ry + ry as f32 + 80.0)
        };
        let heroes = crate::sites::plan_heroes(&crate::sites::PlanCtx {
            seed,
            width,
            ocean_w,
            mid,
            plain: (plain.0, plain.1),
            start: start.dark,
            surface: &surface,
            water: &water,
            biomes: &biomes,
            band_floors,
            scale,
            taken_x: &|x, m| {
                pre.near_column(x, m)
                    || chasms.iter().any(|c| (x - c.x).abs() as f64 <= c.width + c.wander + m as f64 + 60.0)
                    || (scale.count >= 0.5 && mouths.iter().any(|&mx| (mx - x).abs() <= m + 24))
            },
            near_sea: &near_sea,
        });
        let hero_sites = crate::sites::Sites::new(heroes.clone());
        // Don't let tiny surface crystal spires poke through flagship sites' floors.
        spires.retain(|s| !hero_sites.near_column(s.x as i32, 32));
        let mut list = crypts(seed, &surface, &water, &biomes, &chasms, &mouths, &hero_sites, (width, ocean_w, mid), scale, band_floors);
        list.extend(pre_structures);
        let structures = Structures::new(list);
        report(Planning::Ruins);
        let sites = crate::sites::plan_ruins(
            &crate::sites::PlanCtx {
                seed,
                width,
                ocean_w,
                mid,
                plain: (plain.0, plain.1),
                start: start.dark,
                surface: &surface,
                water: &water,
                biomes: &biomes,
                band_floors,
                scale,
                taken_x: &|x, m| {
                    structures.near_column(x, m)
                        || chasms.iter().any(|c| (x - c.x).abs() as f64 <= c.width + c.wander + m as f64 + 60.0)
                        || mouths.iter().any(|&mx| (mx - x).abs() <= m + 24)
                        || spires.iter().any(|s| (s.x as i32 - x).abs() <= m + 24)
                },
                near_sea: &near_sea,
            },
            heroes,
        );
        // (Perched pockets sealed from the chasms, structures and sites too.)
        caves.keep_pockets(|p| {
            let (sx, sy) = (p.rx as i32 + 6, p.ry as i32 + 6);
            !structures.near_column(p.x as i32, sx + 30)
                && !sites.near_column(p.x as i32, sx + 30)
                && !(-sy..=sy).step_by(3).any(|dy| (-sx..=sx).step_by(3).any(|dx| chasms.iter().any(|c| c.open(p.x as i32 + dx, p.y as i32 + dy))))
        });

        report(Planning::Forest);
        let forest = {
            let at = |x: i32| surface[x.clamp(0, width - 1) as usize];
            let lush = blur(&biomes.iter().map(|&b| b.lushness()).collect::<Vec<_>>(), blend);
            let i = |x: i32| x.clamp(0, width - 1) as usize;
            // A wood round the spawn, whatever the land: a new player's first
            // logs (with none in reach, there was no first workbench).
            let home = |x: i32| (x - mid).abs() < SPAWN_TREES;
            // (A meadow, with a grove either side of where the player
            // wakes and a tree here and there between: open ground to
            // stand in, the first logs in sight.)
            let grove = |x: i32| (SPAWN_GROVE.0..SPAWN_GROVE.1).contains(&(x - mid).abs());
            Forest::plan(
                seed,
                width,
                at,
                // Denser toward a deep forest's heart, and round the spawn.
                // (Round the spawn, woods for sure: dense whatever the noise.)
                |x| if grove(x) { 2.0 } else if home(x) { 0.0 } else { lush[i(x)] + heart[i(x)] as f64 * 0.6 },
                |x| {
                    let b = biomes[i(x)];
                    let chance = if grove(x) { 256 } else if home(x) { b.trees().max(110) } else { b.trees() };
                    hash(&[seed, 0x72EE, x as u64]) % 256 < chance
                        // (From where the chasm is at the surface: it wanders.)
                        && chasms.iter().all(|c| (x as f64 - c.at(at(x)).0).abs() > c.width * 1.5 + 120.0)
                        && !structures.near_column(x, 60)
                        && !sites.surface_blocks(x, 24)
                        && water[i(x)] <= surface[i(x)]
                        && climate.ambient(x, surface[i(x)]) >= CONIFER_LINE
                        && (at(x - 5) - at(x + 5)).abs() < 12
                        && (at(x - 18) - at(x + 18)).abs() < 30
                        // (Not over a cave's mouth: its roots would hang in it.)
                        && [-6, 0, 6].iter().all(|dx| (1..=18).step_by(3).all(|d| caves.at(x + dx, at(x + dx) - d).is_none()))
                },
                |x| {
                    let t = climate.ambient(x, surface[i(x)]);
                    let deep = heart[i(x)];
                    // Woods are stands: a stretch mostly of one kind (a
                    // birch grove, an oak wood, pines among the spruce),
                    // then a mixed one; each tree its own draw in it.
                    let stand = hash(&[seed, 0x57A9E, x.div_euclid(STAND) as u64]) % 100;
                    let draw = hash(&[seed, 0x57A9D, x as u64]) % 100;
                    if t < TREE_LINE {
                        // Needles where it's cold: the taiga, the mountainsides.
                        let pine = if stand < 30 { 70 } else { 14 };
                        (if draw < pine { Species::Pine } else { Species::Conifer }, t <= 0, 1.0)
                    } else if deep > 0.3 {
                        // The heart of the deep forest: old giants.
                        (Species::Elder, false, 1.0 + deep * 0.45)
                    } else {
                        // Willows by water.
                        let wet = (-10..=10).any(|k| water[i(x + k * 20)] > surface[i(x + k * 20)]);
                        let species = if wet && draw < 55 {
                            Species::Willow
                        } else if stand < 18 {
                            if draw < 78 { Species::Birch } else { Species::Broadleaf }
                        } else if stand < 40 {
                            if draw < 66 { Species::Oak } else { Species::Broadleaf }
                        } else if draw < 12 {
                            Species::Birch
                        } else if draw < 32 {
                            Species::Oak
                        } else {
                            Species::Broadleaf
                        };
                        (species, false, 1.0 + deep * 0.6)
                    }
                },
            )
        };
        let island_forest = {
            let island = |x: i32| islands.iter().find(|i| x >= i.x0 && x < i.x0 + i.w);
            Forest::plan(
                seed ^ 0x15F0,
                width,
                |x| island(x).and_then(|i| i.top_at(x)).unwrap_or(0),
                |_| 0.45,
                |x| {
                    island(x).is_some_and(|i| {
                        (x - i.x0 - i.w / 2).abs() < i.w * 2 / 5 && i.top_at(x).is_some_and(|top| climate.ambient(x, top) >= TREE_LINE)
                    })
                },
                |_| (Species::Broadleaf, false, 1.0),
            )
        };

        report(Planning::Ocean);
        // Round the ocean, the lowest its bed lies near each column (round
        // the seam: the two ends are one ocean).
        let mut ocean_floor = vec![i32::MAX; width as usize];
        for x in (0..ocean_w).chain(width - ocean_w..width) {
            if water[x as usize] > 0 {
                for d in -OCEAN_SEAL..=OCEAN_SEAL {
                    let f = &mut ocean_floor[(x + d).rem_euclid(width) as usize];
                    *f = (*f).min(surface[x as usize]);
                }
            }
        }
        let sunken_city = {
            let (a, b) = ((SUNKEN_CITY.0 * ocean_w as f64) as i32, (SUNKEN_CITY.1 * ocean_w as f64) as i32);
            (a, b, surface[a as usize..b as usize].iter().copied().max().unwrap_or(sea_level))
        };
        let asteroids = crate::space::Space::plan(seed, width, sky_layers(band_floors[0], height, space).weightless.1, height + space - 1, (sw, sh), cw);
        WorldPlan { seed, preset, width, height, space, asteroids, sea_level, band_floors, biomes, surface, plain, start, water, rugged, islands, chasms, stretches, shared_water, climate, forest, island_forest, structures, sites, caves, spires, ocean: ocean_w, ocean_floor, sunken_city, drifters, cloud_sea: (band_floors[0] as f64 + CLOUD_SEA_AT * (height - 1 - band_floors[0]) as f64) as i32 }
    }

    /// How high rain and snow come in from: the sky band's floor (the
    /// lowest islands catch it too).
    pub fn rain_from(&self) -> i32 {
        self.band_floors[0]
    }

    /// The high air's layers.
    pub fn sky_layers(&self) -> crate::SkyLayers {
        sky_layers(self.band_floors[0], self.height, self.space)
    }

    /// The world's top: over the sky, over space (cells up).
    pub fn top(&self) -> i32 {
        self.height + self.space
    }

    /// The world wraps: a column's x, around into 0 … width.
    pub fn wrap(&self, x: i32) -> i32 {
        x.rem_euclid(self.width)
    }

    /// Under the sea and near its water: nothing opens here (a cave, a
    /// chasm), or the ocean would drain into it.
    pub fn by_the_sea(&self, x: i32, y: i32) -> bool {
        y < self.sea_level && y >= self.ocean_floor[self.wrap(x) as usize].saturating_sub(OCEAN_SEAL)
    }

    /// First air cell above the ground at a world column.
    pub fn surface_at(&self, x: i32) -> i32 {
        self.surface[self.wrap(x) as usize]
    }

    pub fn biome_at(&self, x: i32) -> Biome {
        self.biomes[self.wrap(x) as usize]
    }

    /// The water surface over a column (first air above it), if any.
    pub fn water_at(&self, x: i32) -> Option<i32> {
        let w = self.water[self.wrap(x) as usize];
        (w > 0).then_some(w)
    }

    /// 0 … 1: how mountainous a column is.
    pub fn rugged_at(&self, x: i32) -> f32 {
        self.rugged[self.wrap(x) as usize]
    }

    /// Is a cell in an overworld crystal outcrop?
    pub fn spire_at(&self, x: i32, y: i32) -> bool {
        matches!(self.spire_cell_at(x, y), Some(crate::crystal::ClusterHit::Crystal(_)))
    }

    /// Foreground hit for an overworld crystal outcrop: either a faceted
    /// `Crystal(shade)` prism or its dark fractured mineral vent `Collar`.
    pub fn spire_cell_at(&self, x: i32, y: i32) -> Option<crate::crystal::ClusterHit> {
        let xf = self.wrap(x) as f32 + 0.5;
        let yf = y as f32 + 0.5;
        let from = self.spires.partition_point(|s| s.x < xf - SPIRE_REACH);
        let mut collar = false;
        for s in self.spires[from..].iter().take_while(|s| s.x <= xf + SPIRE_REACH) {
            match s.cluster.sample_fg(xf, yf) {
                Some(crate::crystal::ClusterHit::Crystal(shade)) => return Some(crate::crystal::ClusterHit::Crystal(shade)),
                Some(crate::crystal::ClusterHit::Collar) => collar = true,
                None => {}
            }
        }
        collar.then_some(crate::crystal::ClusterHit::Collar)
    }

    /// Recessed background crystal prisms behind an overworld crystal outcrop.
    pub fn spire_bg_at(&self, x: i32, y: i32) -> Option<u8> {
        let xf = self.wrap(x) as f32 + 0.5;
        let yf = y as f32 + 0.5;
        let from = self.spires.partition_point(|s| s.x < xf - SPIRE_REACH);
        for s in self.spires[from..].iter().take_while(|s| s.x <= xf + SPIRE_REACH) {
            if let Some(shade) = s.cluster.sample_bg(xf, yf) {
                return Some(shade);
            }
        }
        None
    }

    /// The sky island over a column, if any.
    /// What a drifter (as the seed made it) has at a cell, if one's there.
    pub fn drifter_at(&self, x: i32, y: i32) -> Option<IslandCell> {
        let x = self.wrap(x);
        let from = self.drifters.partition_point(|d| d.x0 + (2.0 * DRIFTER_RX) as i32 + 2 < x);
        self.drifters[from..].iter().take_while(|d| d.x0 <= x).map(|d| d.at(x, y)).find(|&c| c != IslandCell::None)
    }

    pub fn island_at(&self, x: i32) -> Option<&Island> {
        let x = self.wrap(x);
        let i = self.islands.partition_point(|i| i.x0 + i.w <= x);
        self.islands.get(i).filter(|i| x >= i.x0)
    }

    /// Is a cell inside a chasm?
    pub fn chasm_at(&self, x: i32, y: i32) -> bool {
        let x = self.wrap(x);
        self.chasms.iter().any(|c| c.open(x, y))
    }

    /// How far the caverns' floor wanders, at most (cells, up or down).
    pub fn floor_wave(&self) -> i32 {
        let (lo, hi) = self.band_span(Band::Caverns);
        (FLOOR_WAVE.0 * (hi - lo) as f64) as i32
    }

    /// The caverns' floor under a column: the line between them and the
    /// deep, rising and falling (so it's no ruler's line across the world):
    /// the rock changes there, the flooded basins have their bottom there.
    pub fn caverns_floor(&self, x: i32) -> i32 {
        let wave = seam(self.width as f64, self.wrap(x) as f64, |xf| {
            let t = xf / FLOOR_WAVE.1;
            0.7 * wave(self.seed ^ 0xF100, t) + 0.3 * wave(self.seed ^ 0xF101, t * 3.1)
        });
        self.band_floors[4] + (wave * self.floor_wave() as f64) as i32
    }

    /// Could the caverns' floor be within `margin` of this height?
    pub fn near_floor(&self, y: i32, margin: i32) -> bool {
        (y - self.band_floors[4]).abs() <= self.floor_wave() + margin
    }

    /// The band a cell's rock and caves are of: `band_at`, but with the
    /// caverns' wandering floor (`caverns_floor`) between them and the deep.
    /// (Spawns and loot go by `band_at`'s level lines.)
    pub fn rock_band(&self, x: i32, y: i32) -> Band {
        let band = self.band_at(y);
        if matches!(band, Band::Caverns | Band::Deep) && (y - self.band_floors[4]).abs() <= self.floor_wave() + 1 {
            return if y >= self.caverns_floor(x) { Band::Caverns } else { Band::Deep };
        }
        band
    }

    /// Flooded: a cave here in the caverns is under their water table.
    pub fn flooded(&self, x: i32, y: i32) -> bool {
        y < self.water_table(x) && self.rock_band(x, y) == Band::Caverns
    }

    /// In the dam of rock between two stretches of the water table (so
    /// neither's water stands beside the other's air, or above its level).
    pub fn dam_at(&self, x: i32, y: i32) -> bool {
        if self.shared_water {
            return false;
        }
        let x = self.wrap(x);
        let i = self.stretch_index(x);
        let st = self.stretches[i];
        let reach = DAM.0 + DAM.1;
        let n = self.stretches.len();
        // (The line it's nearest: its own stretch's left end or right; the
        // first's left and the last's right are one line, the seam, between
        // them: the world wraps.)
        let (line, other) = if x - st.x0 <= reach && n > 1 {
            (st.x0, self.stretches[(i + n - 1) % n])
        } else if st.x1 - x <= reach && n > 1 {
            (st.x1, self.stretches[(i + 1) % n])
        } else {
            return false;
        };
        if y >= st.table.max(other.table) + DAM.2 || y < self.band_floors[5] {
            return false;
        }
        // (Each face its own wander, both off the line: the line's always
        // inside it.)
        let d = x - line;
        let face = |salt: u64| DAM.0 + ((0.5 + 0.5 * wave(hash(&[self.seed, salt, line as u64]), y as f64 / DAM_WANDER)) * DAM.1 as f64) as i32;
        if d < 0 { -d <= face(0xDA0) } else { d <= face(0xDA1) }
    }

    /// The caverns' stretches under one water table each, left to right.
    pub fn stretches(&self) -> &[Stretch] {
        &self.stretches
    }

    fn stretch_index(&self, x: i32) -> usize {
        let x = self.wrap(x);
        self.stretches.partition_point(|s| s.x1 <= x).min(self.stretches.len() - 1)
    }

    /// Cavern chambers below this height are flooded.
    pub fn water_table(&self, x: i32) -> i32 {
        if self.shared_water { self.stretches[0].table } else { self.stretches[self.stretch_index(x)].table }
    }

    /// The band a height lies in.
    /// How deep `y` lies (cells below sea level, negative above it), as the
    /// reference world measures it, band by band: the top of the caverns is
    /// as deep as the reference's, however tall this world is. (Loot by
    /// depth, and anything else tuned for the reference world.)
    pub fn reference_depth(&self, y: i32) -> f32 {
        let sy = Scale::of(self.width, self.height).size.1 as f32;
        let f = &self.band_floors;
        if y >= f[2] {
            return (self.sea_level - y) as f32 / sy;
        }
        // (The floors of the surface, underground, caverns and deep bands,
        // and the bottom, here and in the reference world.)
        let here = [f[2], f[3], f[4], f[5], 0];
        let there = [-BAND_TOPS[2] as f32, -BAND_TOPS[3] as f32, -BAND_TOPS[4] as f32, -BAND_TOPS[5] as f32, REF_HEIGHT as f32 * SEA_LEVEL as f32];
        for i in 0..4 {
            if y >= here[i + 1] {
                let t = (here[i] - y) as f32 / (here[i] - here[i + 1]).max(1) as f32;
                return there[i] + (there[i + 1] - there[i]) * t;
            }
        }
        there[4]
    }

    pub fn band_at(&self, y: i32) -> Band {
        Band::ALL.into_iter().zip(self.band_floors).find(|&(_, floor)| y >= floor).map_or(Band::Underworld, |(b, _)| b)
    }

    /// The band's extent: (lowest y, highest y), inclusive.
    pub fn band_span(&self, band: Band) -> (i32, i32) {
        let i = Band::ALL.iter().position(|&b| b == band).expect("every band is listed");
        let top = if i == 0 { self.height - 1 } else { self.band_floors[i - 1] - 1 };
        (self.band_floors[i], top)
    }

    /// Biome regions as (x0, x1, biome), left to right.
    pub fn regions(&self) -> Vec<(i32, i32, Biome)> {
        let mut out: Vec<(i32, i32, Biome)> = Vec::new();
        for (x, &b) in self.biomes.iter().enumerate() {
            match out.last_mut() {
                Some(last) if last.2 == b => last.1 = x as i32 + 1,
                _ => out.push((x as i32, x as i32 + 1, b)),
            }
        }
        out
    }

    /// A fingerprint of everything planned: equal plans, equal worlds.
    pub fn checksum(&self) -> u64 {
        let mut h = hash(&[self.seed, self.width as u64, self.height as u64, self.sea_level as u64]);
        let fold = |v: &mut dyn Iterator<Item = u64>| v.fold(0u64, |a, x| a.wrapping_mul(31).wrapping_add(x));
        for f in self.band_floors {
            h = hash(&[h, f as u64]);
        }
        h = hash(&[h, fold(&mut self.surface.iter().map(|&v| v as u64))]);
        h = hash(&[h, fold(&mut self.water.iter().map(|&v| v as u64))]);
        h = hash(&[h, fold(&mut self.biomes.iter().map(|&b| b as u64))]);
        h = hash(&[h, fold(&mut self.climate.columns.iter().map(|&c| c as u64))]);
        for t in self.forest.near(0, self.width).into_iter().chain(self.island_forest.near(0, self.width)) {
            h = hash(&[h, t.x as u64, t.base as u64, t.height as u64]);
        }
        for i in &self.islands {
            h = hash(&[h, i.x0 as u64, i.y0 as u64, i.w as u64, i.h as u64]);
        }
        for c in &self.chasms {
            h = hash(&[h, c.x as u64, c.top as u64, c.bottom as u64, c.width.to_bits()]);
        }
        h = hash(&[h, fold(&mut self.stretches.iter().map(|s| hash(&[s.x0 as u64, s.table as u64])))]);
        h = hash(&[h, self.caves.chambers.len() as u64, self.caves.tunnels.len() as u64]);
        for c in &self.caves.chambers {
            h = hash(&[h, c.x.to_bits() as u64, c.y.to_bits() as u64, c.rx.to_bits() as u64]);
        }
        hash(&[h, self.structures.checksum(), self.sites.checksum()])
    }
}

/// A sea and its branches or a region between seas, from x0 up to x1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub x0: i32,
    pub x1: i32,
    pub table: i32,
    pub sea: bool,
}

/// The underground seas (`SEAS`): in the lower caverns, apart, each with
/// room round it in its stretch. Sample the original heights for legacy saves.
fn plan_seas(seed: u64, (width, ocean_w): (i32, i32), band_floors: [i32; 7], scale: Scale) -> Vec<caves::Sea> {
    let mut rng = Rng::seeded(&[seed, 0x5EA5]);
    let tall = (band_floors[3] - band_floors[4]) as f64;
    let wave = FLOOR_WAVE.0 * tall;
    let want = (SEAS * scale.count.sqrt()).round() as usize + (hash(&[seed, 0x5EA6]) % 2) as usize;
    let room = SEA_ROOM * scale.size.0.max(0.25) + (DAM.0 + DAM.1) as f64;
    let mut seas: Vec<caves::Sea> = Vec::new();
    for _ in 0..want * 60 {
        if seas.len() >= want {
            break;
        }
        let rx = tall * range(&mut rng, if seas.is_empty() { SEA_GIANT_RX } else { SEA_RX });
        let ry = (tall * range(&mut rng, SEA_RY)).max(SEA_RY_LEAST);
        let half = 1.3 * rx + room;
        let (x0, x1) = (ocean_w as f64 + half, (width - ocean_w) as f64 - half);
        if x1 <= x0 {
            continue;
        }
        let x = x0 + unit(&mut rng) * (x1 - x0);
        if seas.iter().any(|s| (s.x as f64 - x).abs() < 1.3 * s.rx as f64 + room + half) {
            continue;
        }
        // (Low in the caverns: its floor over theirs, however it wanders,
        // its roof well under their top.)
        let lo = band_floors[4] as f64 + wave + 220.0 + 1.15 * ry;
        let hi = band_floors[3] as f64 - 300.0 - 1.15 * ry;
        if hi <= lo {
            continue;
        }
        let y = lo + unit(&mut rng) * 0.45 * (hi - lo);
        let table = (y - ry + 2.0 * ry * SEA_WATER) as i32;
        seas.push(caves::Sea { x: x as f32, y: y as f32, rx: rx as f32, ry: ry as f32, table });
    }
    seas.sort_by(|a, b| a.x.total_cmp(&b.x));
    seas
}

/// Leave room for each sea. Split the rest into regions about
/// `WATER_TABLE_SPAN` wide. New worlds replace the legacy levels together
/// before planning any great halls or branches.
fn stretches(seed: u64, width: i32, band_floors: [i32; 7], scale: Scale, seas: &[caves::Sea]) -> Vec<Stretch> {
    let room = SEA_ROOM * scale.size.0.max(0.25) + (DAM.0 + DAM.1) as f64;
    let mut out: Vec<Stretch> = Vec::new();
    let plain = |x0: i32, x1: i32, out: &mut Vec<Stretch>| {
        let n = ((x1 - x0) as f64 / WATER_TABLE_SPAN as f64).round().max(1.0) as i32;
        for k in 0..n {
            let i = out.len() as u64;
            let (lo, hi) = (band_floors[4], band_floors[3]);
            let table = lo + ((hi - lo) as f64 * (0.1 + 0.35 * (hash(&[seed, 0x7AB1E, i]) % 1000) as f64 / 1000.0)) as i32;
            out.push(Stretch { x0: x0 + (x1 - x0) * k / n, x1: x0 + (x1 - x0) * (k + 1) / n, table, sea: false });
        }
    };
    let mut at = 0;
    for sea in seas {
        let half = (1.3 * sea.rx as f64 + room) as i32;
        let (s0, s1) = (sea.x as i32 - half, sea.x as i32 + half);
        // (A gap too narrow for a stretch of its own goes to the sea's.)
        let s0 = if s0 - at < WATER_TABLE_SPAN / 3 { at } else { plain(at, s0, &mut out); s0 };
        out.push(Stretch { x0: s0, x1: s1, table: sea.table, sea: true });
        at = s1;
    }
    if width - at < WATER_TABLE_SPAN / 3 && let Some(last) = out.last_mut() {
        last.x1 = width;
    } else {
        plain(at, width, &mut out);
    }
    out
}

/// A shaft that opens at the surface and wanders sideways into the deep.
pub struct Chasm {
    pub x: i32,
    pub top: i32,
    pub bottom: i32,
    /// Typical width (cells).
    pub width: f64,
    /// How far it wanders from `x` (cells).
    pub wander: f64,
    noise: Perlin,
}

impl Chasm {
    /// Centre and width at a height.
    pub fn at(&self, y: i32) -> (f64, f64) {
        let yf = y as f64;
        let centre = self.x as f64 + self.noise.get([yf / 1_050.0, 0.5]) * self.wander;
        let mut w = self.width * (0.55 + 0.9 * (self.noise.get([yf / 390.0, 7.3]) * 0.5 + 0.5));
        // A funnel at the top, a tapering end at the bottom.
        w *= 1.0 + 1.5 * smoothstep(self.top as f64 - 330.0, self.top as f64, yf);
        w *= smoothstep(self.bottom as f64, self.bottom as f64 + 450.0, yf).max(0.15);
        (centre, w)
    }

    pub fn open(&self, x: i32, y: i32) -> bool {
        if y > self.top + 60 || y < self.bottom || (x - self.x).abs() as f64 > self.wander + self.width * 3.0 {
            return false;
        }
        let (c, w) = self.at(y);
        (x as f64 - c).abs() < w / 2.0
    }
}

/// Crypt sites: flat, dry lowland (not the mountains, not the sea), away
/// from the spawn, the chasms and each other; a ruin on the surface over a
/// shaft down to a grid of rooms in the underground.
#[allow(clippy::too_many_arguments)]
fn crypts(seed: u64, surface: &[i32], water: &[i32], biomes: &[Biome], chasms: &[Chasm], mouths: &[i32], sites: &crate::sites::Sites, (width, ocean_w, mid): (i32, i32, i32), scale: Scale, band_floors: [i32; 7]) -> Vec<Structure> {
    let ((sw, sh), cw) = (scale.size, scale.count);
    let mut rng = Rng::seeded(&[seed, 0xC7497]);
    let at = |x: i32| surface[x.clamp(0, width - 1) as usize];
    let wanted = (CRYPTS * cw).round().max(2.0) as usize;
    let spacing = (CRYPT_SPACING * sw.max(0.25)) as i32;
    let (surface_lo, surface_hi) = (band_floors[2], band_floors[1]);
    let mut out: Vec<Structure> = Vec::new();
    for _try in 0..wanted * 200 {
        if out.len() == wanted {
            break;
        }
        let x = ocean_w + 450 + (unit(&mut rng) * (width - 2 * ocean_w - 900) as f64) as i32;
        let y = at(x);
        // (The ruin is a slot wide; its ground must be level with it, to
        // two blocks.)
        let half = structures::SLOT_W * structures::BLOCK / 2;
        let flat = (x - half..=x + half).step_by(structures::BLOCK as usize).all(|x| (at(x) - y).abs() <= 2 * structures::BLOCK);
        let dry = (x - 225..=x + 225).step_by(15).all(|x| water[x.clamp(0, width - 1) as usize] == 0);
        let lowland = !matches!(biomes[x as usize], Biome::Ocean | Biome::Mountains) && (surface_lo..surface_hi).contains(&y);
        // (None in the meadow round the spawn.)
        let clear = (x - mid).abs() > (2_600.0 * sw.max(0.4)) as i32
            && !sites.surface_blocks(x, 380)
            && chasms.iter().all(|c| (x - c.x).abs() as f64 > c.width + c.wander + 630.0)
            && mouths.iter().all(|&m| (x - m).abs() > (700.0 * sw.max(0.45)) as i32)
            && out.iter().all(|s| (s.site.0 - x).abs() > spacing);
        if !(flat && dry && lowland && clear) {
            continue;
        }
        let grid = if sh < 0.5 { (3 + (rng.next_u32() % 2) as i32, 3) } else { (4 + (rng.next_u32() % 3) as i32, 3 + (rng.next_u32() % 3) as i32) };
        let depth = ((30 + (rng.next_u32() % 40) as i32) as f64 * sh.max(0.4)) as i32;
        out.push(structures::crypt(structures::crypt_rooms(), &mut rng, (x, y), grid, depth));
    }
    // On compact worlds where hero mega-sites claim most of the lowlands, relax
    // non-overlapping margins slightly so classic crypts still spawn cleanly.
    if out.len() < wanted {
        let half = structures::SLOT_W * structures::BLOCK / 2;
        let min_gap = spacing.min(620);
        for x in (ocean_w + 350..width - ocean_w - 350).step_by(32) {
            if out.len() >= wanted {
                break;
            }
            let y = at(x);
            let flat = (x - half..=x + half).step_by(structures::BLOCK as usize).all(|cx| (at(cx) - y).abs() <= 3 * structures::BLOCK);
            let dry = (x - 140..=x + 140).step_by(16).all(|cx| water[cx.clamp(0, width - 1) as usize] == 0);
            let lowland = !matches!(biomes[x as usize], Biome::Ocean | Biome::Mountains) && (surface_lo..surface_hi).contains(&y);
            let clear = (x - mid).abs() > 320
                && !sites.surface_blocks(x, 330)
                && chasms.iter().all(|c| (x - c.x).abs() as f64 > c.width + c.wander + 320.0)
                && out.iter().all(|s| (s.site.0 - x).abs() > min_gap);
            if flat && dry && lowland && clear {
                let grid = if sh < 0.5 { (3, 3) } else { (4, 3) };
                let depth = (35.0 * sh.max(0.4)) as i32;
                out.push(structures::crypt(structures::crypt_rooms(), &mut rng, (x, y), grid, depth));
            }
        }
    }
    out.sort_by_key(|s| s.site.0);
    out
}

/// Castles high in the mountains, where it's high but not too steep (the
/// best height less three times the ground's fall under it, at most 450
/// cells): a keep between two
/// towers, a gate and a stair down the mountainside, foundations to the
/// rock where the ground falls away.
fn castles(seed: u64, surface: &[i32], biomes: &[Biome], width: i32, scale: Scale) -> Vec<Structure> {
    let ((sw, sh), cw) = (scale.size, scale.count);
    let mut rng = Rng::seeded(&[seed, 0xCA57]);
    let at = |x: i32| surface[x.clamp(0, width - 1) as usize];
    let small = sh < 0.5;
    let keep_w = if small { 2 } else { 3 };
    let half = (keep_w + 2) * structures::SLOT_W * structures::BLOCK / 2;
    let spacing = (3_000.0 * sw.max(0.25)) as i32;
    // (x, the ground's highest and lowest under the castle there).
    let mut sites: Vec<(i32, i32, i32)> = (0..width)
        .step_by(24)
        .filter(|&x| biomes[x as usize] == Biome::Mountains)
        .map(|x| {
            let ys = (x - half..=x + half).step_by(12).map(at);
            let (hi, lo) = ys.fold((i32::MIN, i32::MAX), |(h, l), y| (h.max(y), l.min(y)));
            (x, hi, lo)
        })
        .filter(|&(_, hi, lo)| hi - lo <= 450)
        .collect();
    sites.sort_by_key(|&(_, hi, lo)| -(hi - 3 * (hi - lo)));
    let wanted = (CASTLES * cw).round().max(1.0) as usize;
    let mut out: Vec<Structure> = Vec::new();
    for (x, hi, lo) in sites {
        if out.len() == wanted {
            break;
        }
        if out.iter().any(|s| (s.site.0 - x).abs() < spacing) {
            continue;
        }
        let keep = (keep_w, if small { 2 } else { 2 + (rng.next_u32() % 2) as i32 });
        let tower = keep.1 + 1 + (rng.next_u32() % 2) as i32;
        // The floor between the ground's highest and lowest: the rooms cut
        // into the high side, foundations hold up the low side.
        let site = (x, (hi + lo) / 2);
        out.push(structures::castle(structures::castle_rooms(), &mut rng, site, keep, tower, &at));
    }
    out
}

/// Treasure at the bottom of every deep lake (60+ cells in a large world):
/// a chest at its deepest.
fn sunken(surface: &[i32], water: &[i32], biomes: &[Biome], sh: f64) -> Vec<Structure> {
    let mut out = Vec::new();
    let mut x = 0;
    while x < surface.len() {
        if water[x] <= surface[x] {
            x += 1;
            continue;
        }
        let start = x;
        while x < surface.len() && water[x] > surface[x] && water[x] == water[start] {
            x += 1;
        }
        let deepest = (start..x).min_by_key(|&i| surface[i]).expect("a lake has columns");
        let lake = !matches!(biomes[start], Biome::Ocean) && !matches!(biomes[x - 1], Biome::Ocean);
        if lake && (water[deepest] - surface[deepest]) as f64 >= 60.0 * sh.max(0.3) {
            out.push(structures::sunken(deepest as i32, surface[deepest]));
        }
    }
    out
}

/// A smooth wave through -1..1 along `t` (one bump a unit or so): value
/// noise, eased between hashed knots.
fn wave(seed: u64, t: f64) -> f64 {
    let k = t.floor();
    let knot = |i: f64| (hash(&[seed, i as i64 as u64]) % 20_001) as f64 / 10_000.0 - 1.0;
    let f = t - k;
    let f = f * f * (3.0 - 2.0 * f);
    knot(k) + (knot(k + 1.0) - knot(k)) * f
}

/// How deep the ocean's bed lies at `t` (0 at the beach, 1 at the seam),
/// in a world whose underground band reaches `under` cells below sea level:
/// the shelf, the slope, the bed, the trench.
fn ocean_depth(t: f64, under: i32) -> f64 {
    let bed = OCEAN_BED * under as f64;
    let (shelf, trench) = (OCEAN_SHELF.1 * bed, OCEAN_TRENCH.1 * under as f64);
    shelf * smoothstep(0.0, OCEAN_SHELF.0, t)
        + (bed - shelf) * smoothstep(OCEAN_SHELF.0, OCEAN_SHELF.0 + OCEAN_SLOPE, t)
        + (trench - bed) * smoothstep(1.0 - OCEAN_TRENCH.0, 1.0, t)
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The band before the seam (cells) where the world's noise meets itself.
pub(crate) const SEAM_BAND: f64 = 1_024.0;

/// Noise along x that meets itself at the seam: the world wraps, so the
/// last `SEAM_BAND` cells ease from `f(x)` into `f(x - width)`, what lies
/// just before x = 0 (rescaled so the blend keeps the noise's roll and
/// doesn't flatten it midway).
pub(crate) fn seam(width: f64, x: f64, f: impl Fn(f64) -> f64) -> f64 {
    if x < width - SEAM_BAND {
        return f(x);
    }
    let s = smoothstep(width - SEAM_BAND, width, x);
    let (a, b) = (f(x), f(x - width));
    (a * (1.0 - s) + b * s) / ((1.0 - s).powi(2) + s * s).sqrt()
}

/// Water over each column: oceans up to sea level from the edges inward;
/// inland, local basins (rims within `LAKE_REACH` either side) filled to the
/// lower rim, levelled flat per lake and capped at the biome's lake depth;
/// no lakes in rugged notches; puddles dropped.
/// Half the plain's width round the spawn (the start valley's), and how far
/// it eases back into the land beyond (cells, in the reference world:
/// sized with it).
const PLAIN: f64 = START_PLAIN;
const PLAIN_EASE: f64 = 450.0;
/// How much of the land's roll the plain keeps (a tenth: all but level),
/// and the meadow's own swells over it (cells high, cells from crest to
/// crest: a long low rise and a shorter one on it; easy walking, not a
/// table).
const PLAIN_ROLL: f64 = 0.1;
const MEADOW_SWELLS: [(f64, f64); 2] = [(7.0, 1_300.0), (3.0, 420.0)];

/// Flatten the ground round `mid` into a plain at its median height (a
/// tenth of the roll kept, and the meadow's swells), easing back into the land over `PLAIN_EASE`.
/// Returns (from x, to x, level) of the plain proper.
fn start_plain(surface: &mut [i32], mid: i32, sw: f64) -> (i32, i32, i32) {
    let (half, ease) = ((PLAIN * sw) as i32, (PLAIN_EASE * sw).max(12.0) as i32);
    let n = surface.len() as i32;
    let (x0, x1) = ((mid - half).max(0), (mid + half).min(n - 1));
    let mut heights: Vec<i32> = surface[x0 as usize..=x1 as usize].to_vec();
    heights.sort_unstable();
    let level = heights[heights.len() / 2];
    for x in (x0 - ease).max(0)..=(x1 + ease).min(n - 1) {
        let out = (x0 - x).max(x - x1).max(0) as f64 / ease as f64;
        let s = out * out * (3.0 - 2.0 * out);
        let h = surface[x as usize] as f64;
        let swell: f64 = MEADOW_SWELLS.iter().enumerate().map(|(i, &(high, long))| high * sw.sqrt() * ((x - mid) as f64 / (long * sw) * std::f64::consts::TAU + 1.7 * i as f64 + 0.6).sin()).sum();
        let flat = level as f64 + (h - level as f64) * PLAIN_ROLL + swell;
        surface[x as usize] = (flat + (h - flat) * s).round() as i32;
    }
    (x0, x1, level)
}

/// The meadow's pond: a shallow bowl of water a walk from the spawn (650
/// to 1 000 cells off, on the side the seed says), 140 to 220 across and
/// 8 to 12 deep in the middle (the large world's), its banks easy to walk
/// down. The only
/// water on the start's plain.
fn meadow_pond(surface: &mut [i32], water: &mut [i32], mid: i32, sw: f64, seed: u64) {
    let h = hash(&[seed, 0x90ED]);
    let side = if h & 1 == 0 { 1.0 } else { -1.0 };
    let cx = mid + (side * (650.0 + ((h >> 8) % 350) as f64) * sw) as i32;
    let half = ((70.0 + ((h >> 20) % 40) as f64) * sw.max(0.5)) as i32;
    // (No deeper than its width lets its banks stay easy: a small world's
    // is a smaller pond.)
    let deep = (10.0 + ((h >> 32) % 7) as f64).min(half as f64 * 0.11);
    let n = surface.len() as i32;
    if cx - half - 2 < 0 || cx + half + 2 >= n {
        return;
    }
    // (Its water a cell under the lower bank.)
    let level = surface[(cx - half) as usize].min(surface[(cx + half) as usize]) - 1;
    for x in cx - half..=cx + half {
        let t = (x - cx) as f64 / half as f64;
        let bed = level - (deep * (1.0 - t * t)).round() as i32;
        let i = x as usize;
        surface[i] = surface[i].min(bed.max(level - deep as i32));
        if surface[i] < level && water[i] == 0 {
            water[i] = level;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn water_levels(surface: &[i32], biomes: &[Biome], rugged: &[f32], (bowls, greats, grand): (&[(i32, i32)], &[(i32, i32)], f64), sea_level: i32, ocean_w: i32, sh: f64, sw: f64, seed: u64, plain: (i32, i32)) -> Vec<i32> {
    let n = surface.len();
    let mut water = vec![0; n];
    // Oceans: from each edge until the beach.
    for x in (0..ocean_w as usize).chain((n - ocean_w as usize..n).rev()) {
        if surface[x] < sea_level {
            water[x] = sea_level;
        }
    }
    let (a, b) = (ocean_w as usize, n - ocean_w as usize);
    let reach = (LAKE_REACH * sw).max(225.0) as usize;
    let left = window_max(surface, reach, false);
    let right = window_max(surface, reach, true);
    let hold: Vec<i32> = (0..n).map(|x| left[x].min(right[x])).collect();
    // The great lakes first: each bowl filled to the lower of its rims
    // (looked for past its own banks, however wide it is: wider than the
    // reach), up to the land at its edges, deeper than the biome's lakes
    // by `grand`.
    for &(cx, half) in greats {
        let (cx, half) = (cx as usize, half as usize);
        let pad = half / 3;
        let (l0, r1) = (cx.saturating_sub(half + pad).max(a), (cx + half + pad).min(b - 1));
        let rim = surface[l0..=cx].iter().max().copied().unwrap_or(0).min(surface[cx..=r1].iter().max().copied().unwrap_or(0));
        let floor = surface[l0..=r1].iter().min().copied().unwrap_or(rim);
        let deepest = (l0..=r1).map(|i| biomes[i].lake_depth()).fold(0.0, f64::max) * sh.max(0.3) * grand;
        // (No higher than the land at the bowl's own edges: the lake fills
        // the bowl, not a film over the flats round it.)
        let edges = surface[cx.saturating_sub(half).max(a)].min(surface[(cx + half).min(b - 1)]);
        let lvl = rim.min(edges).min(floor + deepest as i32);
        if surface[cx] >= lvl {
            continue;
        }
        let (mut i, mut j) = (cx, cx);
        while i > a && surface[i - 1] < lvl {
            i -= 1;
        }
        while j + 1 < b && surface[j + 1] < lvl {
            j += 1;
        }
        if i <= plain.1 as usize && j >= plain.0 as usize {
            continue; // the start's plain is dry
        }
        for w in &mut water[i..=j] {
            *w = lvl;
        }
    }
    // Each run of columns under their rims is a lake: flat at the lowest rim
    // over it (so it's held everywhere), capped at the biome's depth.
    let mut x = a;
    while x < b {
        if hold[x] <= surface[x] {
            x += 1;
            continue;
        }
        let start = x;
        while x < b && hold[x] > surface[x] {
            x += 1;
        }
        let run = start..x;
        if run.clone().any(|i| rugged[i] > 0.2) {
            continue; // not in the notches between crags
        }
        if run.clone().any(|i| water[i] > 0) {
            continue; // a great lake's
        }
        if run.start <= plain.1 as usize && run.end >= plain.0 as usize {
            continue; // the start's plain is dry
        }
        // The big bowls always hold a lake; other hollows only sometimes
        // (a swamp is mostly pools, a forest has the odd pond).
        let bowl = bowls.iter().any(|&(bx, _)| run.contains(&(bx as usize)));
        let chance = run.clone().map(|i| biomes[i].lake_chance()).fold(0, u64::max);
        if !bowl && hash(&[seed, 0x1A4E, start as u64]) % 256 >= chance {
            continue;
        }
        // (No higher than the ground either side of it, either: the rims
        // the window saw can stand off from the run's ends, and a plain's
        // hollow came out a film a cell over its own banks.)
        let level = run.clone().map(|i| hold[i]).min().unwrap_or(0).min(surface[start - 1]).min(surface[x.min(n - 1)]);
        let floor = run.clone().map(|i| surface[i]).min().unwrap_or(level);
        let deepest = run.clone().map(|i| biomes[i].lake_depth()).fold(0.0, f64::max);
        // Deserts are dry, but for the odd oasis.
        let depth = if deepest == 0.0 && hash(&[seed, 0x0A515, start as u64]).is_multiple_of(8) { 45.0 } else { deepest * sh.max(0.3) };
        let mut lvl = level.min(floor + depth as i32);
        // A lake lies in a hollow: no wider than its depth can account for
        // (`LAKE_WIDE` times it; a swamp's pools, `SWAMP_WIDE`). Flat land
        // with a rise a long way off either side is a flat, not a film of
        // water from one to the other: its level comes down till it's a
        // pool in the lowest of it, or nothing.
        let wide = if run.clone().any(|i| biomes[i] == Biome::Swamp) { SWAMP_WIDE } else { LAKE_WIDE };
        while lvl > floor && run.clone().filter(|&i| surface[i] < lvl).count() as i32 > wide * (lvl - floor) {
            lvl -= 1;
        }
        for i in run {
            if surface[i] < lvl {
                water[i] = lvl;
            }
        }
    }
    // Drop puddles: pools shallower than 9 or narrower than 24.
    let mut x = a;
    while x < b {
        if water[x] <= surface[x] {
            x += 1;
            continue;
        }
        let start = x;
        let lvl = water[x];
        while x < b && water[x] == lvl && lvl > surface[x] {
            x += 1;
        }
        let deepest = (start..x).map(|i| lvl - surface[i]).max().unwrap_or(0);
        if deepest < 9 || x - start < 24 {
            for w in &mut water[start..x] {
                *w = 0;
            }
        }
    }
    water
}



/// Highest value within `r` columns to the left of each column (inclusive),
/// or to the right if `rightward`.
fn window_max(v: &[i32], r: usize, rightward: bool) -> Vec<i32> {
    let n = v.len();
    let mut out = vec![0; n];
    let mut dq: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    let order: Box<dyn Iterator<Item = usize>> = if rightward { Box::new((0..n).rev()) } else { Box::new(0..n) };
    for i in order {
        while dq.back().is_some_and(|&j| v[j] <= v[i]) {
            dq.pop_back();
        }
        dq.push_back(i);
        while dq.front().is_some_and(|&j| j.abs_diff(i) > r) {
            dq.pop_front();
        }
        out[i] = v[*dq.front().expect("just pushed")];
    }
    out
}

/// No ground steeper than `k` cells up per cell across: walls cut back to
/// that slope from the low side, both ways (only ever lowering).
fn talus(h: &mut [f64], k: f64) {
    for i in 1..h.len() {
        h[i] = h[i].min(h[i - 1] + k);
    }
    for i in (0..h.len().saturating_sub(1)).rev() {
        h[i] = h[i].min(h[i + 1] + k);
    }
}

/// An erupted overworld crystal outcrop (the optics arc): a fractured dark
/// mineral vent sprouting a radiating bouquet of faceted hexagonal quartz
/// prisms (plus recessed background depth prisms). In sunlight its angled
/// terminations bend light and split prismatic rainbows across the land.
#[derive(Clone, Debug)]
pub struct Spire {
    pub x: f32,
    pub base: f32,
    pub height: f32,
    pub half: f32,
    /// Cells across per cell up.
    pub lean: f32,
    pub cluster: crate::crystal::Cluster,
}

/// How far from an outcrop's center its splayed bouquet can reach across (cells).
const SPIRE_REACH: f32 = 105.0;
/// An outcrop every so often across the mountains, deserts and tundra
/// (cells, large world), this likely at each place, of 1–2 erupted tors.
const SPIRE_STEP: (f64, f64) = (700.0, 1_500.0);
const SPIRE_CHANCE: f64 = 0.55;
const SPIRE_HEIGHT: (f64, f64) = (48.0, 114.0);
const SPIRE_HALF: (f64, f64) = (5.5, 11.0);

/// Crystal outcrops on the mountains, deserts and tundra: erupted quartz
/// bouquets rooted in fractured dark-stone mineral vents on fairly level
/// ground (not over water, not near the start).
#[allow(clippy::too_many_arguments)]
fn plan_spires(seed: u64, surface: &[i32], biomes: &[Biome], water: &[i32], mid: i32, ocean_w: i32, sw: f64, sh: f64) -> Vec<Spire> {
    let mut rng = Rng::seeded(&[seed, 0x5917E]);
    let width = surface.len() as i32;
    let mut out = Vec::new();
    let mut x = ocean_w + (range(&mut rng, SPIRE_STEP) * sw) as i32;
    while x < width - ocean_w {
        let at = |x: i32| x.clamp(0, width - 1) as usize;
        let fits = matches!(biomes[at(x)], Biome::Mountains | Biome::Desert | Biome::Tundra)
            && water[at(x)] <= 0
            && (x - mid).abs() > (1_500.0 * sw) as i32
            && (surface[at(x + 20)] - surface[at(x - 20)]).abs() < 45;
        if fits && unit(&mut rng) < SPIRE_CHANCE {
            let tors = 1 + (rng.next_u32() % 2) as usize;
            for k in 0..tors {
                let off = if tors == 1 { 0.0 } else if k == 0 { -24.0 } else { 24.0 };
                let sx = x + ((off + range(&mut rng, (-12.0, 12.0))) * sw) as i32;
                let half = range(&mut rng, SPIRE_HALF) as f32;
                let height = (range(&mut rng, SPIRE_HEIGHT) * sh) as f32;
                let lean = range(&mut rng, (-0.28, 0.28)) as f32;
                let lo = (sx - half as i32 - 6..=sx + half as i32 + 6).map(|c| surface[at(c)]).min().unwrap_or(surface[at(sx)]);
                let base = lo as f32 - 3.0;
                let axis_len = lean.hypot(1.0);
                let axis = (lean / axis_len, 1.0 / axis_len);
                let collar_rx = (half * 2.1 + 6.0).clamp(15.0, 26.0);
                let collar_ry = (half * 0.95 + 3.5).clamp(7.5, 13.5);
                let secondary = 3 + (rng.next_u32() % 3) as usize;
                let back = 3 + (rng.next_u32() % 3) as usize;
                let cluster = crate::crystal::Cluster::build_bouquet(
                    &mut rng,
                    (sx as f32 + 0.5, base),
                    (sx, lo - 6),
                    axis,
                    height,
                    half,
                    collar_rx,
                    collar_ry,
                    secondary,
                    back,
                    true,
                );
                out.push(Spire { x: sx as f32 + 0.5, base, height, half, lean, cluster });
            }
        }
        x += (range(&mut rng, SPIRE_STEP) * sw) as i32;
    }
    out.sort_by(|a, b| a.x.total_cmp(&b.x));
    out
}

/// One massif into `mountains`: lopsided, a broad shoulder under a concave
/// peak plus sub-peaks, a wandering ridge line, terraced cliff bands.
fn massif(mountains: &mut [f64], rng: &mut Rng, ridge: &Fbm<Perlin>, warp: &Perlin, (cx, half, peak): (i32, i32, f64), terrace: f64, width: i32) {
    // Lopsided: one flank longer than the other.
    let skew = range(rng, (0.85, 1.2));
    let (hl, hr) = (half as f64 * skew.min(1.0), half as f64 / skew.max(1.0));
    // Sub-peaks along the range, each a concave cone.
    let mut bumps = vec![(cx as f64, 1.0, peak)];
    for _ in 0..3 + rng.next_u32() % 4 {
        let off = (unit(rng) * 2.0 - 1.0) * 0.75;
        bumps.push((cx as f64 + off * if off < 0.0 { hl } else { hr }, range(rng, (0.5, 0.9)), peak * range(rng, (0.3, 0.55))));
    }
    for x in cx - hl as i32..=cx + hr as i32 {
        // A wandering ridge line, not a ruler-straight flank.
        let xf = x as f64 + warp.get([x as f64 / half as f64 * 2.0, 0.7]) * half as f64 * 0.12;
        let flank = |bx: f64| if xf < bx { hl } else { hr };
        let massif = {
            let u = ((xf - cx as f64) / flank(cx as f64)).abs().min(1.0);
            // A broad shoulder under a concave peak.
            peak * (0.45 * (1.0 - u).powf(2.4) + 0.55 * (1.0 - u * u).max(0.0).powf(2.0))
        };
        // (Rounded tops: a pointed cone's tip was near a wall.)
        let mut m = bumps.iter().skip(1).map(|&(bx, bw, bp)| bp * (1.0 - ((xf - bx) / (bw * flank(bx))).powi(2)).max(0.0).powi(2)).fold(massif, f64::max);
        // Crests: a ridged profile, stronger the higher it is.
        m += m * 0.03 * (1.0 - 2.0 * ridge.get([xf, 0.3]).abs());
        // Terraces: bands with ledges between (gentle: steep risers were
        // walls every band).
        if m > terrace {
            let f = m / terrace;
            let stepped = (f.floor() + smoothstep(0.3, 1.0, f.fract())) * terrace;
            m += (stepped - m) * 0.2;
        }
        let i = x.clamp(0, width - 1) as usize;
        mountains[i] = mountains[i].max(m);
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;
    use crate::structures::StructureKind;

    /// What a world has, per reference width (or, the caves, per reference
    /// area underground).
    fn census(p: &WorldPlan) -> Vec<(&'static str, f64)> {
        let per_width = REF_WIDTH / p.width as f64;
        let runs = |b: Biome| {
            let mut n = 0;
            for x in 1..p.width {
                if p.biome_at(x) == b && p.biome_at(x - 1) != b {
                    n += 1;
                }
            }
            n as f64
        };
        let (lo, hi) = (p.band_span(Band::Deep).0, p.band_span(Band::Underground).1);
        // (The reference world's underground, caverns and deep, top to bottom.)
        let ref_under = (BAND_TOPS[2] - BAND_TOPS[5]) as f64;
        let kinds = |k: StructureKind| p.structures.list.iter().filter(|s| s.kind == k).count() as f64;
        let mut regions = 0;
        for x in 1..p.width {
            if p.biome_at(x) != p.biome_at(x - 1) {
                regions += 1;
            }
        }
        vec![
            ("biome regions", regions as f64 * per_width),
            ("tundras", runs(Biome::Tundra) * per_width),
            ("jungles", runs(Biome::Jungle) * per_width),
            ("deserts", runs(Biome::Desert) * per_width),
            ("mountain ranges", runs(Biome::Mountains) * per_width),
            ("sky islands", p.islands.len() as f64 * per_width),
            ("crypts", kinds(StructureKind::Crypt) * per_width),
            ("castles", kinds(StructureKind::Castle) * per_width),
            ("cave chambers", p.caves.chambers.len() as f64 * (REF_WIDTH * ref_under) / (p.width as f64 * (hi - lo) as f64)),
        ]
    }

    #[test]
    fn a_bigger_world_has_more_of_everything_not_bigger_things() {
        let (medium, large) = (WorldPlan::new(3, Preset::Medium), WorldPlan::new(3, Preset::Large));
        let (m, l) = (census(&medium), census(&large));
        for ((name, a), (_, b)) in m.iter().zip(&l) {
            eprintln!("{name}: medium {a:.1}, large {b:.1} (per reference width)");
            assert!(*a > 0.0, "the medium world has {name}");
            let ratio = b / a;
            assert!((0.5..=2.0).contains(&ratio), "{name}: as dense in the large world as the medium ({a:.1} vs {b:.1})");
        }
        // The same sizes: its highest peak and deepest lake like the medium's.
        let top = |p: &WorldPlan| (0..p.width).map(|x| p.surface_at(x)).max().unwrap() - p.sea_level;
        let (tm, tl) = (top(&medium), top(&large));
        assert!((tl as f64) < tm as f64 * 1.4 && (tl as f64) > tm as f64 * 0.6, "peaks as high: {tm} vs {tl}");
        // Taller: most of the extra depth under the surface, some over it.
        let span = |p: &WorldPlan, b: Band| {
            let (lo, hi) = p.band_span(b);
            hi - lo
        };
        assert!(span(&large, Band::Caverns) > span(&medium, Band::Caverns) * 3 / 2, "taller caverns");
        assert!(span(&large, Band::Deep) > span(&medium, Band::Deep) * 3 / 2, "a taller deep");
        assert!(span(&large, Band::Sky) > span(&medium, Band::Sky), "more sky");
        assert_eq!(span(&large, Band::Peaks), span(&medium, Band::Peaks), "the mountains' band as it was");
    }

    #[test]
    fn depths_are_measured_as_the_reference_world_would() {
        for preset in Preset::ALL {
            let p = WorldPlan::new(3, preset);
            // The top of each band below the surface is as deep as the
            // reference's, whatever the size.
            for (band, depth) in [(Band::Caverns, 3_750.0), (Band::Deep, 10_500.0), (Band::Underworld, 16_500.0)] {
                let top = p.band_span(band).1;
                let d = p.reference_depth(top);
                assert!((d - depth).abs() < 20.0, "{}: the top of the {} at {d}, not {depth}", preset.name(), band.name());
            }
        }
        // The reference world: its own depth.
        let m = WorldPlan::new(3, Preset::Medium);
        for d in [-450, 0, 225, 1_500, 6_000, 13_500, 18_000] {
            assert!((m.reference_depth(m.sea_level - d) - d as f32).abs() < 1.0, "{d}");
        }
    }

    #[test]
    fn a_small_world_is_the_reference_scaled_down_with_all_of_it() {
        let small = WorldPlan::new(3, Preset::Small);
        for (name, n) in census(&small) {
            assert!(n > 0.0, "the small world has {name}");
        }
        assert_eq!(Scale::of(small.width, small.height), Scale { size: (0.25, 0.25), count: 0.25 });
    }
}
