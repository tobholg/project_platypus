//! Seeded world generation. A chunk is a pure function of `(seed, ChunkPos)`,
//! so any chunk can be generated at any time, on any thread, by any co-op peer,
//! and come out identical.
//!
//! Two levels (SPEC §3.5): a small global `WorldPlan` computed once (surface
//! heights, later biomes and cave paths), and per-chunk rasterisation from it.

use noise::{Fbm, MultiFractal, NoiseFn, Perlin};
use platypus_sim::rng::{Rng, hash};
use platypus_sim::{BLOCK, CHUNK, CHUNK_AREA, Cell, CellPos, Chunk, ChunkPos, Climate, MaterialId, MaterialTable};

pub mod arena;
pub mod biome;
pub mod caves;
pub mod crystal;
pub mod flora;
pub(crate) mod hollows;
pub mod islands;
pub mod space;
pub mod lairs;
pub mod land;
pub mod minerals;
pub mod plan;
pub mod sites;
pub mod structures;

use std::sync::{Arc, OnceLock};

use flora::{Foliage, TreePart};
pub use arena::ArenaGen;
pub use biome::Biome;
pub use caves::Basin;
use islands::IslandCell;
use structures::{Glyph, StructureKind};
pub use plan::{Band, Preset, WorldPlan};

/// Anything that can fill a chunk. The game streams through this trait, so
/// a test world, a flat sandbox or the real generator are interchangeable.
pub trait ChunkGenerator: Send + Sync {
    /// World size in chunks; chunks outside are never generated (the edge is
    /// a wall, unless the world wraps).
    fn bounds(&self) -> (ChunkPos, ChunkPos);

    /// The world's width in cells if it wraps: walk off its right edge and
    /// you're back at its left (x and x + width the same column; chunks
    /// are only ever generated at x in 0 … width). None: its edges are walls.
    fn wraps(&self) -> Option<i32> {
        None
    }
    fn generate(&self, pos: ChunkPos) -> Chunk;

    /// Where players start: standing on the ground in the middle of the world.
    fn spawn_point(&self) -> CellPos;

    /// Ambient temperature by height.
    fn climate(&self) -> Climate {
        Climate::default()
    }

    /// The band of sky clouds live in, as (bottom y, height) in cells; the
    /// weather spans the whole world width. `None`: no weather.
    fn cloud_band(&self) -> Option<(i32, i32)> {
        None
    }

    /// How high rain and snow come in from, at most (above the weather's
    /// band: the sky's cloud deck's underside). None: the band's top.
    fn rain_from(&self) -> Option<i32> {
        None
    }

    /// Foreground cover in structures above ground, before streaming.
    /// One bit per local x in each chunk. Live and stored edits supersede it.
    fn rain_roofs(&self) -> Vec<(ChunkPos, u64)> {
        Vec::new()
    }

    /// How high the sea of clouds drawn in the backdrop lies, if the world
    /// has one.
    fn cloud_sea(&self) -> Option<i32> {
        None
    }

    /// The sky islands as the seed made them (bottom-left and top-right
    /// cells of each).
    fn sky_islands(&self) -> Vec<(CellPos, CellPos)> {
        Vec::new()
    }

    /// The asteroids in space as the seed made them: middle, radius, kind.
    fn asteroids(&self) -> Vec<(CellPos, f32, space::Kind)> {
        Vec::new()
    }

    /// The high air's layers, if the world has a sky.
    fn sky_layers(&self) -> Option<SkyLayers> {
        None
    }

    /// The ground height at x as generated (before anything was dug), for
    /// telling whether unloaded air above a column is open sky.
    fn surface_hint(&self, _x: i32) -> Option<i32> {
        None
    }

    /// What the seed puts at a cell, as its ground's made (rock, ore, a
    /// cave's air, water; not what a lair or a structure lays over it, nor
    /// what's been dug since): for drawing the world never seen (the
    /// world map's dev view). None: no such hint.
    fn material_hint(&self, _x: i32, _y: i32) -> Option<MaterialId> {
        None
    }

    /// The water surface over column x of the lakes and oceans the seed
    /// made (not puddles, ponds the rain filled, nor water underground),
    /// if there's one there: where water life lives.
    fn water_hint(&self, _x: i32) -> Option<i32> {
        None
    }

    /// The biome at column x, by name (plains, forest, deep forest,
    /// desert, tundra, jungle, swamp, mountains, ocean), if the world has
    /// biomes (the backdrops paint it).
    fn biome_hint(&self, _x: i32) -> Option<&'static str> {
        None
    }

    /// Great hall or underground sea, including the air above the water.
    /// The level is the first dry cell in the undisturbed basin.
    fn basin_at(&self, _x: i32, _y: i32) -> Option<(Basin, i32)> {
        None
    }

    /// Height for the underwater view, including the passages between
    /// large basins. Keep the precise basin outline for terrain generation.
    fn cavern_waterline(&self, x: i32, y: i32) -> Option<i32> {
        self.basin_at(x, y).map(|(_, level)| level)
    }

    fn shared_water(&self) -> bool {
        true
    }

    /// The depth band a height lies in, by name (sky, peaks, surface,
    /// underground, caverns, deep, underworld), if the world has bands.
    fn band_hint(&self, _y: i32) -> Option<&'static str> {
        None
    }

    /// How deep a height is as the reference world measures it (see
    /// `WorldPlan::reference_depth`), if the world has bands.
    fn reference_depth(&self, _y: i32) -> Option<f32> {
        None
    }

    /// Nature healing a chunk toward what the seed made (the world clock,
    /// DESIGN §13): see `Healing`, `Healed`. None: a world that doesn't heal
    /// (the sandboxes).
    fn heal(&self, _chunk: &Chunk, _how: &Healing) -> Option<Healed> {
        None
    }

    /// The trees standing (as the seed made them) between two x, by x.
    fn trees_between(&self, _x0: i32, _x1: i32) -> Vec<i32> {
        Vec::new()
    }

    /// What the other trees have where one left the background
    /// (`platypus_sim::Behind`): `gone`, the cells it left and whose have left
    /// them (a bit a tag). `lost`: the trees (by x) not as the seed made
    /// them (nothing is said for those).
    fn behind(&self, _gone: &[(CellPos, u16)], _lost: &dyn Fn(i32) -> bool) -> Vec<(CellPos, Cell)> {
        Vec::new()
    }

    /// A chunk and what it starts with besides cells (see `Spawn`), each
    /// reported by exactly one chunk; the game makes each once (an
    /// unmodified chunk is generated again when it comes back into view).
    fn generate_with_spawns(&self, pos: ChunkPos) -> (Chunk, Vec<(CellPos, Spawn)>) {
        (self.generate(pos), Vec::new())
    }

    /// The underground biome at a cell (`fungal`, `crystal`, `toxic`), if
    /// any: ambient life keyed to it.
    fn zone_at(&self, _x: i32, _y: i32) -> Option<&'static str> {
        None
    }

    /// True if `(x, y)` lies inside a constructed site/dungeon footprint
    /// (manor, courtyard, crypt, deep mine, ruins, etc.), so wild ambient
    /// critters like rabbits and fireflies stay out of them.
    fn in_site(&self, _x: i32, _y: i32) -> bool {
        false
    }

    /// Named places (a spider nest's middle), for tools and tests.
    fn landmarks(&self) -> Vec<(CellPos, String)> {
        Vec::new()
    }

    /// What a built place is marked with, by name (`page:invitation`,
    /// `place:glimpse:nursery`): what the game finds there.
    fn marks(&self) -> Vec<(CellPos, String)> {
        Vec::new()
    }

    /// The village's bounds (bottom-left and top-right cells, its
    /// foundations to its roofs), if the world has one.
    fn village(&self) -> Option<(CellPos, CellPos)> {
        None
    }

    /// Whether the world has life of its own: enemies about the start,
    /// critters coming and going. (Not the arena: only what's put there.)
    fn wild(&self) -> bool {
        true
    }

    /// A sealed room for the bestiary's live preview (the arena's): its
    /// inside, from the floor's top-left corner (lo) to the ceiling's
    /// right (hi). None: no preview stage in this world.
    fn stage(&self) -> Option<(CellPos, CellPos)> {
        None
    }

    /// Is a chunk in the world? (Round a wrapping world, any x is.)
    fn in_bounds(&self, pos: ChunkPos) -> bool {
        let (lo, hi) = self.bounds();
        (self.wraps().is_some() || (pos.x >= lo.x && pos.x <= hi.x)) && pos.y >= lo.y && pos.y <= hi.y
    }
}

/// Physical ceiling-anchored hanging props powered by Verlet chains (`hanging.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HangingKind {
    /// Loose dangling iron dungeon chain (brush past -> sways & clinks).
    Chain,
    /// Heavy thick iron anchor chain (brush past -> sways; hold W to climb & swing).
    ClimbChain,
    /// Heavy wrought-iron hanging prison cage (sways sluggishly, cuttable to drop onto foes!).
    Cage,
    /// Grand flaming wrought-iron wheel chandelier (swaying LightSource, cuttable blunt+fire drop!).
    Chandelier,
    /// Wrought-iron hanging lantern (swaying LightSource, cuttable!).
    Lantern,
}

/// What the world puts somewhere that isn't cells, at a place (the feet:
/// bottom middle).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spawn {
    /// A creature, by id: a crypt's guard.
    Creature(&'static str),
    /// A lair's keeper, by id: it comes back (the world clock refills a
    /// lair left empty).
    Keeper(&'static str),
    /// A chest, its loot rolled from where it was put.
    Chest,
    /// A thing left in the caves, by creature id (it's a creature with no
    /// mind: a TNT barrel, a mine cart, a lantern): miners' leavings.
    Prop(&'static str),
    /// A crafting station, by id (crafting.ron): the village smithy's anvil.
    Station(&'static str),
    /// A ceiling-anchored interactive Verlet chain, hanging cage, or swaying
    /// chandelier/lantern (`length` in world cells).
    Hanging(HangingKind, u16),
    /// A drifter (a rock floating free about a sky island, held up by its
    /// aerolite): the box it's in (from here, its bottom-left: width,
    /// height); the game takes its cells over and moves them.
    Drifter(u16, u16),
}

/// The high air over the sky islands (heights, cells): the jet stream's
/// band, where the air starts to thin (breath runs down, faster the
/// higher), where gravity starts to fade and where it's gone (the void:
/// no gravity, no air, from there to the world's top, where space is;
/// the world's climate has it: `Climate::gravity`), and the world's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyLayers {
    pub jet: (i32, i32),
    pub thin_from: i32,
    pub weightless: (i32, i32),
    pub top: i32,
}

impl SkyLayers {
    // (Gravity at a height: the world's climate's, `Climate::gravity`.)

    /// How thin the air is at `y` (0: breathable … 1: none, in the void).
    pub fn thin(&self, y: f32) -> f32 {
        let (a, b) = (self.thin_from as f32, self.weightless.1 as f32);
        smooth(((y - a) / (b - a)).clamp(0.0, 1.0))
    }

    /// How hard the jet stream blows at `y` (0 … 1 in its middle).
    pub fn jet(&self, y: f32) -> f32 {
        let (a, b) = (self.jet.0 as f32, self.jet.1 as f32);
        if y <= a || y >= b { 0.0 } else { (std::f32::consts::PI * (y - a) / (b - a)).sin() }
    }
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// How far a chunk has healed (the world clock, DESIGN §13).
pub struct Healing<'a> {
    /// Days since its land was hurt (grass burnt to soil, ash and charcoal
    /// left lying): grass comes back over about a day, the ash is gone in
    /// two.
    pub days: f32,
    /// A tree regrowing (by its x): how far (0 not yet … 1 grown) and which
    /// time (each time, a new tree of its kind); none: as the seed made it.
    pub tree: &'a dyn Fn(i32) -> Option<(f32, u32)>,
    /// Judge the trees (find the hurt ones): only when the chunk shows them
    /// as they stood a moment ago (time ran on steadily since it was last
    /// healed), else a tree that grew meanwhile looks hurt.
    pub judge: bool,
    /// Away long enough (unloaded an hour or more) that its fires have
    /// burnt out: put out what burns, cool what's hot.
    pub cooled: bool,
    /// Days since a wildfire swept over it (the world clock's, where no one
    /// was): its grass burnt to soil and ash lying, healing as any burn.
    pub scorched: Option<f32>,
    /// Days of drying due (since it last dried, where no one was looking):
    /// what liquid lies where the seed put none (rain, spills, a flood),
    /// unless put there on purpose (`marks::KEPT`), goes from the top down,
    /// sooner on earth (`DRY_ON_EARTH`) than on stone (`DRY_ON_STONE`).
    pub dry: f32,
}

/// Liquid where the seed put none dries this many cells a day down each
/// column: lying on earth (it soaks in too), on stone or anything else.
/// (A puddle's gone in a day; a flood twenty deep in two or three.)
pub const DRY_ON_EARTH: f32 = 14.0;
pub const DRY_ON_STONE: f32 = 7.0;

/// What healing a chunk does and finds.
#[derive(Default, Debug)]
pub struct Healed {
    /// Cells to set, a few at a time (growing back): where, the
    /// background or not, what.
    pub edits: Vec<(CellPos, bool, Cell)>,
    /// Background cells to set at once (best where no one sees): what's
    /// left of a lost tree cleared, its charred snag.
    pub sudden: Vec<(CellPos, Cell)>,
    /// Trees found mostly gone here (burnt, felled), by x: they regrow
    /// whole (what's left of them is cleared).
    pub hurt_trees: Vec<i32>,
    /// Land still to heal here (cells): 0, and it's whole.
    pub unhealed: u32,
    /// Liquid that dried away (cells to clear, where no one is looking).
    pub dried: Vec<CellPos>,
    /// Liquid left lying where the seed put none (cells): it dries on.
    pub stray: u32,
}

/// Regrowth: a tree reappears (a sapling) once it's this far grown.
pub const SAPLING: f32 = 0.08;
/// A lost tree's trunk stands charred (a snag, a third to two thirds of its
/// height) until the one growing in its place is this far grown.
pub const SNAG_UNTIL: f32 = 0.3;

/// Boulder traps (`TerrainGen::trap_at`): a spot of this grid (cells)
/// each, a few in `TRAP_CHANCE`/256 of them; the boulder's radius, the room
/// under it (the tunnel's height at least) and the stretch it's in.
/// Tall grass: never this tall or taller (a lush meadow's tall stand comes
/// near it); clumps this many columns across, and this share of them stands
/// far above the rest.
/// A flooded bed: one cell of it in so many stands a strand of glowkelp
/// this tall (cells, from, to); one in so many (of the rest) a cluster of
/// bladder pods.
const KELP_ONE_IN: u64 = 9;
const KELP_TALL: (i32, i32) = (6, 30);
const POD_ONE_IN: u64 = 60;
/// A great hall's roof: one cell of it open to the hall in so many holds a
/// glowworm; one in so many hangs a thread of silk.
const GLOWWORM_ONE_IN: u64 = 3;
const SILK_ONE_IN: u64 = 9;
/// The rock between the caverns and the deep: no cave crosses within this
/// far of the caverns' floor (cells), and their huge chambers close over
/// this share of the caverns' height more above it (and open over as much
/// under it).
const SEAL: i32 = 12;
const SEAL_FADE: f64 = 0.08;
/// Great flooded chambers: the huge chambers' noise this many times as big
/// (times the world's `grand`), only where it's this much over their
/// threshold (rarer), fading out over this far either side of the water
/// table (cells).
const GREAT_CHAMBER: (f64, f64, f64) = (1.2, 0.12, 300.0);
/// The foreground contour of the great noise-carved chambers.
const CAVERN_EDGE: f64 = 0.22;
/// Flooded caves keep this much rock (cells) between them and a chasm.
const CHASM_LINING: i32 = 8;

const GRASS_MOST: i32 = 40;
const GRASS_CLUMP: i32 = 9;
const GRASS_TALL: f64 = 0.08;
/// The start meadow's bushes: a stretch this long (columns) has one this
/// often (in a hundred).
const BUSH_EVERY: i32 = 40;
/// The meadow's boulders and fallen logs: at most one to a stretch this
/// long (columns).
const THING_EVERY: i32 = 300;
const BUSH_CHANCE: f64 = 20.0;
/// Healroot (`TerrainGen::herbs`): a sprig on one in this many cells of
/// bare cave floor, this deep under the surface or more; picked, it's back over this many days (some by the first, all by the
/// second).
const HERB_ONE_IN: u64 = 90;
const HERB_DEPTH: i32 = 40;
/// A sprig's column reaches down this far to the ground where the floor
/// dips under it.
const HERB_DIP: i32 = 3;
/// ... and keeps this far (cells across, up or down) from what stands on
/// the floor (a chest, a cart).
const HERB_CLEAR: (i32, i32) = (24, 24);
const HERB_REGROWS: (f32, f32) = (0.6, 1.3);
/// A healroot sprig, top row first: columns of leaves (l, L darker) round
/// its stem (s), berries (r, R darker) on top; every column unbroken down
/// to the ground (a plant stands on what's under it).
const HERB: [&str; 13] = [
    "...r...", //
    "...R...",
    "..rsr..",
    "..RsR..",
    ".rLsLr.",
    ".LlsLL.",
    ".lLslL.",
    ".LlsLl.",
    "lLlsLlL",
    "LlLslLl",
    "lLlsLlL",
    "LlLsLlL",
    "lLlslLl",
];const TRAP_GRID: i32 = 60;
const TRAP_CHANCE: u32 = 60;
const TRAP_R: i32 = 6;
const TRAP_UNDER: i32 = 35;
const TRAP_WIDE: i32 = 42;

/// A boulder trap: its middle, the floor's first open row, the boulder's
/// middle (in its niche over the ceiling); sprung by a plate (or a wire).
struct Trap {
    cx: i32,
    ly: i32,
    by: i32,
    plate: bool,
}

/// A chest's size in cells (the game draws it this size; the world makes
/// room for it).
pub const CHEST_SIZE: (i32, i32) = (18, 15);
/// How far under a lair's chamber its chest may find a floor (cells).
const CHEST_DROP: i32 = 180;

/// How far mountain ground wanders from the planned surface (overhangs,
/// arches, ledges), at full ruggedness.
const OVERHANG: f64 = 51.0;
/// The most it shifts the ground up or down (cells).
const OVERHANG_RISE: f64 = 36.0;
/// Specks (`sweep_specks`): floating pieces this big at most, followed this
/// far into the chunks round.
const SPECK_MOST: usize = 600;
const SPECK_MARGIN: i32 = 32;

struct Ids {
    air: MaterialId,
    bedrock: MaterialId,
    stone: MaterialId,
    dirt: MaterialId,
    grass: MaterialId,
    snow: MaterialId,
    sand: MaterialId,
    gravel: MaterialId,
    loose_sand: MaterialId,
    loose_gravel: MaterialId,
    copper_ore: MaterialId,
    iron_ore: MaterialId,
    amethyst: MaterialId,
    firedamp: MaterialId,
    coal_seam: MaterialId,
    water: MaterialId,
    lava: MaterialId,
    oil: MaterialId,
    obsidian: MaterialId,
    methane: MaterialId,
    wood: MaterialId,
    leaves: MaterialId,
    needles: MaterialId,
    dark_leaves: MaterialId,
    /// Wood hidden in leaves, by the leaves (`Foliage`'s order).
    hidden_wood: [MaterialId; 4],
    birch_wood: MaterialId,
    birch_leaves: MaterialId,
    aerolite: MaterialId,
    fulgurite: MaterialId,
    spring: MaterialId,
    regolith: MaterialId,
    starmetal: MaterialId,
    solarite: MaterialId,
    tall_grass: MaterialId,
    flowers: [MaterialId; 4],
    bush: MaterialId,
    ice: MaterialId,
    sandstone: MaterialId,
    slate: MaterialId,
    basalt: MaterialId,
    crypt_stone: MaterialId,
    cracked_stone: MaterialId,
    false_wall: MaterialId,
    candle: MaterialId,
    spikes: MaterialId,
    planks: MaterialId,
    brick: MaterialId,
    ashlar: MaterialId,
    cracked_ashlar: MaterialId,
    false_ashlar: MaterialId,
    moss: MaterialId,
    soil: MaterialId,
    ash: MaterialId,
    charcoal: MaterialId,
    fire: MaterialId,
    boulder: MaterialId,
    rope: MaterialId,
    tripwire: MaterialId,
    pressure_plate: MaterialId,
    smoke: MaterialId,
    cobweb: MaterialId,
    acid: MaterialId,
    fungal_soil: MaterialId,
    glowcap: MaterialId,
    mushroom_stem: MaterialId,
    mushroom_cap: MaterialId,
    mushroom_gills: MaterialId,
    mushroom_glow: MaterialId,
    fungus_shelf: MaterialId,
    glow_vine: MaterialId,
    glowworm: MaterialId,
    glowworm_silk: MaterialId,
    glowkelp: MaterialId,
    bladder_pod: MaterialId,
    crystal: MaterialId,
    toxic_crust: MaterialId,
    platform: MaterialId,
    healroot: MaterialId,
    cobblestone: MaterialId,
    timber: MaterialId,
    roof_tiles: MaterialId,
    stone_wall: MaterialId,
    wood_wall: MaterialId,
    dusk_plaster: MaterialId,
    keep_wall: MaterialId,
    fluted_wall: MaterialId,
    oak_panel: MaterialId,
    moon_glass: MaterialId,
    diamond_pane: MaterialId,
    plaster: MaterialId,
    leaded_glass: MaterialId,
    stained_glass: MaterialId,
    rose_glass: MaterialId,
    glass: MaterialId,
    door: MaterialId,
    vault_stone: MaterialId,
    vault_door: MaterialId,
    barred_door: MaterialId,
}

impl Ids {
    /// Map a compact `sites::SiteMat` to its live `MaterialId`.
    fn site_mat(&self, m: sites::SiteMat) -> MaterialId {
        use sites::SiteMat as S;
        match m {
            S::Keep | S::Air => self.air,
            S::Stone => self.stone,
            S::Sandstone => self.sandstone,
            S::CarvedStone | S::FlutedColumn => self.ashlar,
            S::SculptedStone => self.crypt_stone,
            S::Ashlar => self.ashlar,
            S::CryptStone => self.crypt_stone,
            S::Cobblestone => self.cobblestone,
            S::StoneWall => self.stone_wall,
            S::Brick => self.brick,
            S::CrackedStone => self.cracked_stone,
            S::CrackedAshlar => self.cracked_ashlar,
            S::FalseWall => self.false_wall,
            S::FalseAshlar => self.false_ashlar,
            S::Slate => self.slate,
            S::Basalt => self.basalt,
            S::Obsidian => self.obsidian,
            S::Planks => self.planks,
            S::WoodWall => self.wood_wall,
            S::Timber => self.timber,
            S::RoofTiles => self.roof_tiles,
            S::DuskPlaster => self.dusk_plaster,
            S::KeepWall => self.keep_wall,
            S::FlutedWall => self.fluted_wall,
            S::OakPanel => self.oak_panel,
            S::MoonGlass => self.moon_glass,
            S::DiamondPane => self.diamond_pane,
            S::Plaster => self.plaster,
            S::Platform => self.platform,
            S::Door => self.door,
            S::LeadedGlass => self.leaded_glass,
            S::StainedGlass => self.stained_glass,
            S::RoseGlass => self.rose_glass,
            S::Glass => self.glass,
            S::Crystal => self.crystal,
            S::Water => self.water,
            S::Oil => self.oil,
            S::Spikes => self.spikes,
            S::Gravel => self.gravel,
            S::Dirt => self.dirt,
            S::Grass => self.grass,
            S::Moss => self.moss,
            S::Cobweb => self.cobweb,
            S::GlowVine => self.glow_vine,
            S::TallGrass => self.tall_grass,
            S::Charcoal => self.charcoal,
            S::VaultStone => self.vault_stone,
            S::VaultDoor => self.vault_door,
            S::BarredDoor => self.barred_door,
            S::Ice => self.ice,
            S::Snow => self.snow,
        }
    }
    /// A structure's (wall, weak wall, illusory wall).
    fn style(&self, kind: StructureKind) -> (MaterialId, MaterialId, MaterialId) {
        match kind {
            StructureKind::Crypt => (self.crypt_stone, self.cracked_stone, self.false_wall),
            StructureKind::Castle => (self.ashlar, self.cracked_ashlar, self.false_ashlar),
            StructureKind::Sunken => (self.sand, self.sand, self.sand),
            // Timber walls; brick where it's weak ('%': foundations, a
            // chimney, the well).
            StructureKind::Village => (self.planks, self.brick, self.planks),
        }
    }
}

/// Terrain rasterised from a `WorldPlan`: hills with cliffs, dirt over
/// stone, noise caves, pockets of sand, gravel, water, oil, and lava in the
/// underworld. The plan grows stage by stage (DESIGN §3.2).
pub struct TerrainGen {
    plan: Arc<WorldPlan>,
    ids: Ids,
    pockets: Perlin,
    strata: Perlin,
    fissures: Perlin,
    /// Planned rooms that open onto the far cavern, by chamber index.
    open_rooms: Vec<bool>,
    /// Starting heat per material id (lava is born hot).
    heat: Vec<i16>,
    /// Ragged edges of tree crowns; tall grass height.
    leaf_edge: Perlin,
    meadow: Perlin,
    overhang: Fbm<Perlin>,
    /// Cavern chambers; stalactites and pillars; the underworld's vault.
    caverns: Fbm<Perlin>,
    /// The world's `Scale::grand` (the great flooded chambers' size), and
    /// their noise (the chambers', an octave less: cheaper, as smooth).
    grand: f64,
    great: Fbm<Perlin>,
    drips: Perlin,
    vault: Fbm<Perlin>,
    /// Ores and gems, and the noise they lie in.
    ores: Vec<minerals::Ore>,
    gems: Vec<minerals::Gem>,
    minerals: Perlin,
    /// Materials laid in a pattern (crypt stone, planks): their shades over
    /// a chunk-sized tile, by material id.
    patterns: Vec<Option<Vec<u8>>>,
    /// By material id: laid in nuggets (ore), how.
    nuggets: Vec<Option<platypus_sim::Nuggets>>,
    /// By material id: a building material, drawn by what's round each
    /// block (`platypus_sim::look`): structures are drawn as built blocks are.
    tiles: Vec<Option<platypus_sim::look::Tile>>,
    /// By material id: solid (static or powder), a plant.
    solid: Vec<bool>,
    /// By material id: a powder (it falls if what holds it is cut away).
    powder: Vec<bool>,
    plant: Vec<bool>,
    /// By material id: a liquid; earth that water soaks into (`soaks`).
    liquid: Vec<bool>,
    soaks: Vec<bool>,
    /// Lairs (`with_lairs`), and which each chamber is, if any.
    lairs: Vec<lairs::Lair>,
    lair_of: Vec<Option<u16>>,
    /// Of each chamber: where its keepers stand (`spread`), its webs, found
    /// as the first chunk of it is made.
    laid: Vec<Laid>,
    /// Where the player starts, found once: systems ask every tick, and a
    /// deep start (`PLATYPUS_SPAWN_Y`) is a search of thousands of columns.
    spawn: OnceLock<CellPos>,
}

/// What's laid out in a lair, once it's looked at.
#[derive(Default)]
struct Laid {
    posts: OnceLock<Vec<(CellPos, &'static str)>>,
    webs: OnceLock<(Vec<lairs::Spire>, Vec<lairs::Thread>)>,
    chest: OnceLock<Option<CellPos>>,
}

impl TerrainGen {
    /// Noise along x that meets itself at the seam (`plan::seam`).
    fn seam(&self, x: f64, f: impl Fn(f64) -> f64) -> f64 {
        plan::seam(self.plan.width as f64, x, f)
    }

    pub fn new(seed: u64, preset: Preset, mats: &MaterialTable) -> Self {
        Self::from_plan(Arc::new(WorldPlan::new(seed, preset)), mats)
    }

    pub fn from_plan(plan: Arc<WorldPlan>, mats: &MaterialTable) -> Self {
        let seed = plan.seed;
        let grand = plan::Scale::of(plan.width, plan.height).grand();
        let s = |salt: u64| (hash(&[seed, salt]) & 0xFFFF_FFFF) as u32;
        let ids = Ids {
            air: MaterialId::AIR,
            bedrock: mats.expect_id("bedrock"),
            stone: mats.expect_id("stone"),
            dirt: mats.expect_id("dirt"),
            grass: mats.expect_id("grass"),
            snow: mats.expect_id("snow"),
            sand: mats.expect_id("sand"),
            gravel: mats.expect_id("gravel"),
            loose_sand: mats.expect_id("loose_sand"),
            loose_gravel: mats.expect_id("loose_gravel"),
            copper_ore: mats.expect_id("copper_ore"),
            iron_ore: mats.expect_id("iron_ore"),
            amethyst: mats.expect_id("amethyst"),
            firedamp: mats.expect_id("firedamp"),
            coal_seam: mats.expect_id("coal_seam"),
            water: mats.expect_id("water"),
            lava: mats.expect_id("lava"),
            oil: mats.expect_id("oil"),
            obsidian: mats.expect_id("obsidian"),
            methane: mats.expect_id("methane"),
            wood: mats.expect_id("wood"),
            leaves: mats.expect_id("leaves"),
            needles: mats.expect_id("needles"),
            dark_leaves: mats.expect_id("dark_leaves"),
            hidden_wood: ["leafy_wood", "needle_wood", "dark_leafy_wood", "birch_leafy_wood"].map(|n| mats.expect_id(n)),
            birch_wood: mats.expect_id("birch_wood"),
            birch_leaves: mats.expect_id("birch_leaves"),
            aerolite: mats.expect_id("aerolite_ore"),
            fulgurite: mats.expect_id("fulgurite"),
            spring: mats.expect_id("spring"),
            regolith: mats.expect_id("regolith"),
            starmetal: mats.expect_id("starmetal_ore"),
            solarite: mats.expect_id("solarite_ore"),
            tall_grass: mats.expect_id("tall_grass"),
            flowers: ["flower_white", "flower_yellow", "flower_red", "flower_violet"].map(|n| mats.expect_id(n)),
            bush: mats.expect_id("bush"),
            ice: mats.expect_id("ice"),
            sandstone: mats.expect_id("sandstone"),
            slate: mats.expect_id("slate"),
            basalt: mats.expect_id("basalt"),
            crypt_stone: mats.expect_id("crypt_stone"),
            cracked_stone: mats.expect_id("cracked_stone"),
            false_wall: mats.expect_id("false_wall"),
            candle: mats.expect_id("candle"),
            spikes: mats.expect_id("spikes"),
            planks: mats.expect_id("planks"),
            brick: mats.expect_id("brick"),
            ashlar: mats.expect_id("ashlar"),
            cracked_ashlar: mats.expect_id("cracked_ashlar"),
            false_ashlar: mats.expect_id("false_ashlar"),
            moss: mats.expect_id("moss"),
            soil: mats.expect_id("soil"),
            ash: mats.expect_id("ash"),
            charcoal: mats.expect_id("charcoal"),
            fire: mats.expect_id("fire"),
            boulder: mats.expect_id("boulder"),
            rope: mats.expect_id("rope"),
            tripwire: mats.expect_id("tripwire"),
            pressure_plate: mats.expect_id("pressure_plate"),
            smoke: mats.expect_id("smoke"),
            cobweb: mats.expect_id("cobweb"),
            acid: mats.expect_id("acid"),
            fungal_soil: mats.expect_id("fungal_soil"),
            glowcap: mats.expect_id("glowcap"),
            mushroom_stem: mats.expect_id("mushroom_stem"),
            mushroom_cap: mats.expect_id("mushroom_cap"),
            mushroom_gills: mats.expect_id("mushroom_gills"),
            mushroom_glow: mats.expect_id("mushroom_glow"),
            fungus_shelf: mats.expect_id("fungus_shelf"),
            glow_vine: mats.expect_id("glow_vine"),
            glowworm: mats.expect_id("glowworm"),
            glowworm_silk: mats.expect_id("glowworm_silk"),
            glowkelp: mats.expect_id("glowkelp"),
            bladder_pod: mats.expect_id("bladder_pod"),
            healroot: mats.expect_id("healroot"),
            crystal: mats.expect_id("crystal"),
            toxic_crust: mats.expect_id("toxic_crust"),
            platform: mats.expect_id("platform"),
            cobblestone: mats.expect_id("cobblestone"),
            timber: mats.expect_id("timber"),
            roof_tiles: mats.expect_id("roof_tiles"),
            stone_wall: mats.expect_id("stone_wall"),
            wood_wall: mats.expect_id("wood_wall"),
            dusk_plaster: mats.expect_id("dusk_plaster"),
            keep_wall: mats.expect_id("keep_wall"),
            fluted_wall: mats.expect_id("fluted_wall"),
            oak_panel: mats.expect_id("oak_panel"),
            moon_glass: mats.expect_id("moon_glass"),
            diamond_pane: mats.expect_id("diamond_pane"),
            plaster: mats.expect_id("plaster"),
            leaded_glass: mats.expect_id("leaded_glass"),
            stained_glass: mats.expect_id("stained_glass"),
            rose_glass: mats.expect_id("rose_glass"),
            glass: mats.expect_id("glass"),
            door: mats.expect_id("door"),
            vault_stone: mats.expect_id("vault_stone"),
            vault_door: mats.expect_id("vault_door"),
            barred_door: mats.expect_id("barred_door"),
        };

        let (ores, gems) = minerals::rules(&plan, mats);
        let mut terrain = TerrainGen {
            plan,
            ids,
            open_rooms: Vec::new(),
            ores,
            gems,
            minerals: Perlin::new(s(18)),
            nuggets: mats.iter().map(|(id, _)| mats.def(id).nuggets).collect(),
            solid: mats.iter().map(|(id, _)| matches!(mats.phys(id).kind, platypus_sim::Kind::Static | platypus_sim::Kind::Powder)).collect(),
            powder: mats.iter().map(|(id, _)| mats.phys(id).kind == platypus_sim::Kind::Powder).collect(),
            plant: mats.iter().map(|(id, _)| mats.phys(id).kind == platypus_sim::Kind::Plant).collect(),
            liquid: mats.iter().map(|(id, _)| mats.phys(id).kind == platypus_sim::Kind::Liquid).collect(),
            soaks: mats.iter().map(|(id, _)| mats.phys(id).soaks > 0).collect(),
            tiles: mats.iter().map(|(id, _)| mats.tile(id).cloned()).collect(),
            patterns: mats
                .iter()
                .map(|(id, _)| mats.pattern_shade(id, 0, 0).map(|_| (0..CHUNK * CHUNK).map(|i| mats.pattern_shade(id, i % CHUNK, i / CHUNK).unwrap_or(136)).collect()))
                .collect(),
            leaf_edge: Perlin::new(s(7)),
            meadow: Perlin::new(s(8)),
            overhang: Fbm::<Perlin>::new(s(9)).set_octaves(2).set_frequency(1.0 / 90.0),
            caverns: Fbm::<Perlin>::new(s(15)).set_octaves(3).set_frequency(1.0 / 900.0),
            grand,
            great: Fbm::<Perlin>::new(s(15)).set_octaves(2).set_frequency(1.0 / 900.0),
            drips: Perlin::new(s(16)),
            vault: Fbm::<Perlin>::new(s(17)).set_octaves(3).set_frequency(1.0 / 600.0),
            pockets: Perlin::new(s(5)),
            strata: Perlin::new(s(6)),
            fissures: Perlin::new(s(0xF155)),
            heat: mats.iter().map(|(id, _)| mats.phys(id).heat).collect(),
            lairs: Vec::new(),
            lair_of: Vec::new(),
            laid: Vec::new(),
            spawn: OnceLock::new(),
        };
        // Decide once per room. Smaller chambers intersecting a great
        // cavern belong to the same space. A wall across the junction
        // looks like a floating shelf even when the main floor is clear.
        terrain.open_rooms = terrain.plan.caves.chambers.iter().map(|room| {
            if room.start { return false; }
            if room.rx * room.ry >= 94.0 * 94.0 { return true; }
            // Probe the centre and eight points just inside the rim.
            const REACH: [(f32, f32); 9] = [
                (0.0, 0.0), (-0.86, 0.0), (0.86, 0.0), (0.0, -0.86), (0.0, 0.86),
                (-0.61, -0.61), (-0.61, 0.61), (0.61, -0.61), (0.61, 0.61),
            ];
            REACH.iter().any(|&(dx, dy)| {
                let x = (room.x + room.rx * dx) as i32;
                let y = (room.y + room.ry * dy) as i32;
                let band = terrain.plan.rock_band(x, y);
                terrain.cavern_field(x, y, terrain.surface_at(x) - y, band) > CAVERN_EDGE
            })
        }).collect();
        terrain
    }

    /// Lairs in its caves (`lairs.rs`): which chambers they take is from the
    /// seed.
    pub fn with_lairs(mut self, defs: &[lairs::LairDef], mats: &MaterialTable) -> Self {
        self.lair_of = lairs::place(&self.plan, &self.plan.caves, defs);
        self.lairs = lairs::ready(defs, mats);
        self.laid = self.lair_of.iter().map(|_| Laid::default()).collect();
        self
    }

    /// Lairs dress their chambers: the lining on the walls (where rock is
    /// within three cells), threads of it from the roof, the litter heaped
    /// on the floor (a roost's guano: in heaps, a few cells high, where its
    /// colony hangs over).
    fn dress_lairs(&self, pos: ChunkPos, cells: &mut [Cell]) {
        let o = pos.origin();
        for &ci in self.plan.caves.chambers_in(pos.x, pos.y) {
            let Some(Some(k)) = self.lair_of.get(ci as usize) else { continue };
            let (c, lair) = (&self.plan.caves.chambers[ci as usize], &self.lairs[*k as usize]);
            let at = |lx: i32, ly: i32| (0..CHUNK).contains(&lx) && (0..CHUNK).contains(&ly);
            let solid = |cells: &[Cell], lx: i32, ly: i32| at(lx, ly) && self.solid[cells[(ly * CHUNK + lx) as usize].material.0 as usize];
            let mut lining = Vec::new();
            let mut slung = Vec::new();
            let (spires, threads) = self.webs(ci as usize, lair.webs);
            for sp in spires {
                let near = (sp.foot.0 - (o.x + CHUNK / 2) as f32).abs() < CHUNK as f32 / 2.0 + 60.0 && sp.foot.1 - 30.0 < (o.y + CHUNK) as f32 && sp.foot.1 + sp.tall > o.y as f32;
                if !near {
                    continue;
                }
                // (Of the rock it stands on.)
                let rock = self.material_at(sp.foot.0 as i32, sp.foot.1 as i32 - 6);
                let rock = if self.solid[rock.0 as usize] { rock } else { self.ids.stone };
                for (lx, ly) in (0..CHUNK).flat_map(|ly| (0..CHUNK).map(move |lx| (lx, ly))) {
                    let i = (ly * CHUNK + lx) as usize;
                    if cells[i].is_air() && sp.at(o.x + lx, o.y + ly) {
                        cells[i] = Cell::new(rock, (hash(&[(o.x + lx) as u64, (o.y + ly) as u64, 0x5B20]) & 255) as u8);
                    }
                }
            }
            let mut heaped = Vec::new();
            for ly in 0..CHUNK {
                for lx in 0..CHUNK {
                    let (x, y) = (o.x + lx, o.y + ly);
                    let (dx, dy) = ((x as f32 - c.x) / c.rx, (y as f32 - c.y) / c.ry);
                    // (A big open one's floor can be further out than its edge.)
                    if dx * dx + dy * dy > if lair.spread { 2.0 } else { 1.6 } || !cells[(ly * CHUNK + lx) as usize].is_air() {
                        continue;
                    }
                    let h = hash(&[self.plan.seed, 0x3EB, x as u64, y as u64]);
                    let wall = (-3..=3).any(|oy| (-3..=3).any(|ox| solid(cells, lx + ox, ly + oy)));
                    let clumps = hash(&[self.plan.seed, 0x3EC, x.div_euclid(6) as u64, y.div_euclid(6) as u64]) % 1000;
                    if wall && (clumps as f32) < lair.density * 1000.0 && !h.is_multiple_of(3) {
                        lining.push((lx, ly));
                    }
                    // Litter heaped on the floor: heaps a few columns
                    // wide, rounded, up to four cells high.
                    if let Some((litter, much)) = lair.litter
                        && solid(cells, lx, ly - 1)
                        && dx * dx < 0.8
                    {
                        let heap = hash(&[self.plan.seed, 0x3EE, x.div_euclid(7) as u64]) % 1000;
                        if (heap as f32) < much * 1000.0 {
                            let across = (x.rem_euclid(7) as f32 - 3.0).abs() / 3.5;
                            let tall = ((1.0 - across * across) * (2.0 + (heap % 3) as f32)).round() as i32;
                            for d in 0..tall.max(1) {
                                if at(lx, ly + d) && cells[((ly + d) * CHUNK + lx) as usize].is_air() {
                                    heaped.push((lx, ly + d, litter));
                                }
                            }
                        }
                    }
                    // A thread from the roof.
                    if solid(cells, lx, ly + 1) && h.is_multiple_of(17) {
                        let long = 5 + (h >> 8) as i32 % 18;
                        for d in 0..long {
                            if !at(lx, ly - d) || !cells[((ly - d) * CHUNK + lx) as usize].is_air() {
                                break;
                            }
                            lining.push((lx, ly - d));
                        }
                    }
                }
            }
            for th in threads {
                // (Only what of it's in this chunk.)
                let low = th.a.1.min(th.b.1) - th.sag.abs() - 3.0;
                if th.a.0.max(th.b.0) < o.x as f32 - 3.0 || th.a.0.min(th.b.0) > (o.x + CHUNK) as f32 + 3.0 || th.a.1.max(th.b.1) < o.y as f32 - 3.0 || low > (o.y + CHUNK) as f32 {
                    continue;
                }
                let n = ((th.a.0 - th.b.0).hypot(th.a.1 - th.b.1) * 1.6).ceil().max(1.0) as i32;
                for s in 0..=n {
                    let (x, y) = th.at(s as f32 / n as f32);
                    for d in 0..th.thick {
                        let (lx, ly) = (x.floor() as i32 - o.x, y.floor() as i32 + d - o.y);
                        if at(lx, ly) && cells[(ly * CHUNK + lx) as usize].is_air() {
                            slung.push((lx, ly));
                        }
                    }
                }
            }
            for (lx, ly) in lining {
                cells[(ly * CHUNK + lx) as usize] = Cell::new(lair.lining, (hash(&[lx as u64, ly as u64, 0x3ED]) & 255) as u8);
            }
            // (Over the lining: a thread's whole, end to end.)
            for (lx, ly) in slung {
                cells[(ly * CHUNK + lx) as usize] = Cell::new(lair.silk, (hash(&[lx as u64, ly as u64, 0x3F0]) & 255) as u8);
            }
            for (lx, ly, m) in heaped {
                cells[(ly * CHUNK + lx) as usize] = Cell::new(m, (hash(&[lx as u64, ly as u64, 0x3EF]) & 255) as u8);
            }
        }
    }

    /// Lairs' keepers, from the chunk its chamber's middle is in: across the
    /// middle (they fall to the floor).
    fn lair_spawns(&self, pos: ChunkPos) -> Vec<(CellPos, Spawn)> {
        let mut out = Vec::new();
        for &ci in self.plan.caves.chambers_in(pos.x, pos.y) {
            let Some(Some(k)) = self.lair_of.get(ci as usize) else { continue };
            let c = &self.plan.caves.chambers[ci as usize];
            let mid = CellPos::new(c.x as i32, c.y as i32);
            let spread = c.great || self.lairs[*k as usize].spread;
            if spread {
                out.extend(self.posts(ci as usize, *k as usize).iter().filter(|(at, _)| at.chunk() == pos).map(|&(at, kind)| (at, Spawn::Keeper(kind))));
            }
            // Its chest, on its floor off to a side (from the chunk the
            // floor's in).
            if self.lairs[*k as usize].chest
                && let Some(at) = *self.laid[ci as usize].chest.get_or_init(|| self.lair_chest(ci as usize))
                && at.chunk() == pos
            {
                out.push((at, Spawn::Chest));
            }
            if mid.chunk() != pos || spread {
                continue;
            }
            let keepers = &self.lairs[*k as usize].keepers;
            let gap = (c.rx * 1.2 / keepers.len().max(1) as f32).min(15.0);
            for (n, kind) in keepers.iter().enumerate() {
                let dx = (n as f32 - (keepers.len() as f32 - 1.0) / 2.0) * gap;
                out.push((CellPos::new(mid.x + dx as i32, mid.y), Spawn::Keeper(kind)));
            }
        }
        out
    }

    /// A great hollow's keepers, or a big nest's: spread across it, each on
    /// what's under it there, a ledge or the floor (from the middle it's a
    /// long fall), or as near there as there's room.
    fn posts(&self, ci: usize, k: usize) -> &[(CellPos, &'static str)] {
        self.laid[ci].posts.get_or_init(|| {
            let c = &self.plan.caves.chambers[ci];
            let keepers = &self.lairs[k].keepers;
            let n = keepers.len().max(1) as f32;
            let post = |x: i32| {
                let open = |y: i32| self.material_at(x, y) == self.ids.air;
                let solid = |y: i32| self.solid[self.material_at(x, y).0 as usize];
                let y = (((c.y - c.ry * 1.4) as i32)..(c.y + c.ry * 0.3) as i32).rev().find(|&y| open(y) && !open(y - 1))?;
                (solid(y - 1) && (0..20).all(|d| open(y + d))).then_some(CellPos::new(x, y + 12))
            };
            let mut out: Vec<(CellPos, &'static str)> = Vec::new();
            for (j, kind) in keepers.iter().enumerate() {
                // (Out from the middle, one side then the other.)
                let side = if j % 2 == 0 { 1.0 } else { -1.0 };
                let x = (c.x + side * c.rx * 0.75 * (j as f32 + 0.5) / n) as i32;
                let free = |p: &CellPos| out.iter().all(|(o, _)| *o != *p);
                if let Some(at) = [0, 13, -13, 26, -26, 39, -39, 60, -60].iter().find_map(|d| post(x + d).filter(free)) {
                    out.push((at, *kind));
                }
            }
            out
        })
    }

    /// What's built in a lair: the webs slung in it, to the rock they hang
    /// from; out in the open, where there's hardly any to hang one from,
    /// spires of rock on its floor for them first.
    fn webs(&self, ci: usize, many: u32) -> &(Vec<lairs::Spire>, Vec<lairs::Thread>) {
        self.laid[ci].webs.get_or_init(|| {
            if many == 0 {
                return Default::default();
            }
            let c = &self.plan.caves.chambers[ci];
            let seed = self.plan.seed;
            let solid = |x: i32, y: i32| self.solid[self.material_at(x, y).0 as usize];
            let room = (c.x, c.y, c.rx, c.ry);
            let (threads, hung) = lairs::orbs(seed, ci, many, room, solid);
            if hung * 2 >= many || c.great {
                return (Vec::new(), threads);
            }
            let roll = |n: i32, salt: u64| (hash(&[seed, 0x5B1E, ci as u64, n as u64, salt]) % 1000) as f32 / 1000.0;
            let n = (c.rx / 62.0).round().clamp(2.0, 4.0) as i32;
            let mut spires = Vec::new();
            for k in 0..n {
                let x = c.x + c.rx * 1.5 * ((k as f32 + 0.5 + 0.3 * (roll(k, 0) - 0.5)) / n as f32 - 0.5);
                // (On the floor there, dry, open well over it.)
                let Some(y) = ((c.y - c.ry * 1.4) as i32..(c.y + c.ry * 0.4) as i32).rev().find(|&y| !solid(x as i32, y) && solid(x as i32, y - 1)) else { continue };
                let open = (0..200).take_while(|d| self.material_at(x as i32, y + d) == self.ids.air).count() as f32;
                let tall = (105.0 + 60.0 * roll(k, 1)).min(open - 45.0);
                if tall > 70.0 {
                    spires.push(lairs::Spire { foot: (x, y as f32), tall, lean: 24.0 * (roll(k, 2) - 0.5), wide: 11.0 + 5.0 * roll(k, 3), seed: hash(&[seed, 0x5B1F, ci as u64, k as u64]) });
                }
            }
            let (threads, _) = lairs::orbs(seed, ci, many, room, |x, y| solid(x, y) || spires.iter().any(|s| s.at(x, y)));
            (spires, threads)
        })
    }

    /// Where a lair's chest stands: on its chamber's floor, part way to a
    /// side, where there's room for it (the first air over solid ground,
    /// as the world's made there).
    fn lair_chest(&self, ci: usize) -> Option<CellPos> {
        let c = &self.plan.caves.chambers[ci];
        let side = if hash(&[self.plan.seed, 0xC4E5, ci as u64]).is_multiple_of(2) { 1.0 } else { -1.0 };
        let solid = |x: i32, y: i32| {
            let m = self.material_at(x, y);
            m != self.ids.air && m != self.ids.water && m != self.ids.lava && m != self.ids.oil && m != self.ids.acid
        };
        // (A little bump of floor under its corners is fine; a chamber a
        // tunnel's cut through, its floor's further down. Out toward its
        // walls last: one where wide tunnels meet keeps its floor there.)
        [0.45, 0.3, 0.15, 0.0, -0.15, -0.3, -0.45, 0.6, -0.6, 0.75, -0.75, 0.9, -0.9].iter().find_map(|f| {
            let x = (c.x + side * c.rx * f) as i32;
            (((c.y - c.ry) as i32 - CHEST_DROP)..c.y as i32).find(|&y| solid(x, y - 1) && (0..CHEST_SIZE.1).all(|dy| !solid(x, y + dy)) && (3..CHEST_SIZE.1).all(|dy| !solid(x - CHEST_SIZE.0 / 2, y + dy) && !solid(x + CHEST_SIZE.0 / 2, y + dy))).map(|y| CellPos::new(x, y))
        })
    }

    pub fn plan(&self) -> &WorldPlan {
        &self.plan
    }

    /// Surface height (first air cell above ground) at a world column.
    pub fn surface_at(&self, x: i32) -> i32 {
        self.plan.surface_at(x)
    }

    pub fn size_cells(&self) -> (i32, i32) {
        (self.plan.width, self.plan.top())
    }

    /// What generation puts at a cell, front and back, without shades: for
    /// looking at the world from far away (`platypus-worldview`).
    pub fn sample(&self, x: i32, y: i32) -> (MaterialId, MaterialId) {
        let x = self.plan.wrap(x);
        let mut front = self.material_at(x, y);
        if front == self.ids.air {
            front = self.growth_at(x, y).unwrap_or(front);
        }
        (front, self.background_at(x, y, &self.trees_near(x, x)).0)
    }

    /// Drying (`Healing::dry`): down each column, the liquid lying where the
    /// seed put none (and not put there on purpose, nor held by something
    /// living) from each surface open to the air, the top so many cells of
    /// it gone (a share of a cell by chance), how many by what it lies on.
    fn dry(&self, chunk: &Chunk, pristine: &Chunk, how: &Healing, out: &mut Healed) {
        let o = chunk.pos.origin();
        let at = |c: &Chunk, lx: i32, ly: i32| c.get(lx as usize, ly as usize);
        let stray = |lx: i32, ly: i32| {
            let c = at(chunk, lx, ly);
            self.liquid[c.material.0 as usize] && c.marks & platypus_sim::cell::marks::KEPT == 0 && c.flags & platypus_sim::cell::flags::HELD == 0 && !self.liquid[at(pristine, lx, ly).material.0 as usize]
        };
        for lx in 0..CHUNK {
            let mut ly = CHUNK - 1;
            while ly >= 0 {
                let open = ly == CHUNK - 1 || at(chunk, lx, ly + 1).is_air();
                if !(open && stray(lx, ly)) {
                    ly -= 1;
                    continue;
                }
                let top = ly;
                while ly >= 0 && stray(lx, ly) {
                    ly -= 1;
                }
                let deep = top - ly;
                // (What it lies on: through grass and the like, the ground.)
                let mut under = ly;
                while under >= 0 && self.plant[at(chunk, lx, under).material.0 as usize] {
                    under -= 1;
                }
                let earth = under >= 0 && self.soaks[at(chunk, lx, under).material.0 as usize];
                let rate = if earth { DRY_ON_EARTH } else { DRY_ON_STONE };
                let due = how.dry * rate;
                let frac = (hash(&[self.plan.seed, 0xD7, (o.x + lx) as u64, (o.y + top) as u64, (how.dry * 1e4) as u64]) & 0xFFFF) as f32 / 65_536.0;
                let gone = ((due + frac).floor() as i32).clamp(0, deep);
                for k in 0..gone {
                    out.dried.push(CellPos::new(o.x + lx, o.y + top - k));
                }
                out.stray += (deep - gone) as u32;
            }
        }
    }

    /// Trees (ground and sky islands) overlapping `x0..=x1`.
    fn trees_near(&self, x0: i32, x1: i32) -> Vec<&flora::Tree> {
        let mut t = self.plan.forest.near(x0, x1);
        t.extend(self.plan.island_forest.near(x0, x1));
        t
    }

    /// Nature healing `chunk` toward what the seed made (`Healing`): the
    /// land (grass on burnt soil and tall grass on bare ground over about a
    /// day, ash and charcoal lying about gone in two), and the trees: each
    /// as the world clock says it stands (as made, regrowing at its stage,
    /// or not yet), found mostly gone, reported. Only nature's cells are
    /// touched: never what was built.
    fn heal_chunk(&self, chunk: &Chunk, how: &Healing) -> Healed {
        let i = &self.ids;
        let o = chunk.pos.origin();
        let pristine = self.generate(chunk.pos);
        let mut out = Healed::default();
        if how.cooled {
            self.cool(chunk, &mut out);
        }
        let smooth = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        // (Each cell heals at its own moment: a share of them by now.)
        // (A wildfire's scar heals as any burn, from the fire; the land's own
        // hurt from when it was seen.)
        let days = how.days.max(how.scorched.unwrap_or(0.0));
        let due_by = |d: f32, x: i32, y: i32, salt: u64, (a, b): (f32, f32)| (hash(&[self.plan.seed, salt, x as u64, y as u64]) & 0xFFFF) as f32 / 65_536.0 < smooth(a, b, d);
        let due = |x: i32, y: i32, salt: u64, span: (f32, f32)| due_by(days, x, y, salt, span);
        for ly in 0..CHUNK {
            for lx in 0..CHUNK {
                let (x, y) = (o.x + lx, o.y + ly);
                let (p, c) = (pristine.get(lx as usize, ly as usize), chunk.get(lx as usize, ly as usize));
                // (A wildfire's scar, as it would be by now: each cell burnt
                // until its moment to heal. As made, it's burnt.)
                if let Some(s) = how.scorched
                    && c.material == p.material
                {
                    let under_grass = ly > 0 && pristine.get(lx as usize, ly as usize - 1).material == i.grass;
                    let ashen = (p.is_air() || p.material == i.tall_grass) && under_grass && hash(&[self.plan.seed, 0xA16, x as u64, y as u64]) & 1 == 0 && !due_by(s, x, y, 0xA13, (0.3, 2.0));
                    let burnt = if p.material == i.grass && !due_by(s, x, y, 0xA11, (0.1, 1.0)) {
                        Some(Cell::new(i.soil, p.shade))
                    } else if ashen {
                        Some(Cell::new(i.ash, p.shade))
                    } else if p.material == i.tall_grass && !due_by(s, x, y, 0xA12, (0.6, 1.6)) {
                        Some(Cell::AIR)
                    } else {
                        None
                    };
                    if let Some(b) = burnt {
                        out.edits.push((CellPos::new(x, y), false, b));
                        out.unhealed += 1;
                        continue;
                    }
                }
                // (Each step back one at a time: ash where grass stood goes to
                // soil, where tall grass stood to bare air; they come back on
                // their own time.)
                let heal = if (p.material == i.grass || p.material == i.moss) && c.material == i.soil {
                    Some((0xA11, (0.1, 1.0), p))
                } else if p.material == i.tall_grass && c.is_air() && ly > 0 && [i.grass, i.tall_grass].contains(&chunk.get(lx as usize, ly as usize - 1).material) {
                    Some((0xA12, (0.6, 1.6), p))
                } else if p.material == i.healroot && c.is_air() && ly > 0 && (pristine.get(lx as usize, ly as usize - 1).is_air() || !chunk.get(lx as usize, ly as usize - 1).is_air()) {
                    // (A picked herb grows back in about a day, from the
                    // ground up: each cell once what held it is back.)
                    Some((0xA14, HERB_REGROWS, p))
                } else if (c.material == i.ash || c.material == i.charcoal) && (p.is_air() || p.material == i.tall_grass || p.material == i.grass || p.material == i.moss) {
                    let to = if p.material == i.grass || p.material == i.moss { Cell::new(i.soil, p.shade) } else { Cell::AIR };
                    Some((0xA13, (0.3, 2.0), to))
                } else {
                    None
                };
                if let Some((salt, span, to)) = heal {
                    if due(x, y, salt, span) {
                        out.edits.push((CellPos::new(x, y), false, to));
                    } else {
                        out.unhealed += 1;
                    }
                }
            }
        }
        self.dry(chunk, &pristine, how, &mut out);
        // The trees over it, as they stand now.
        let trees = self.trees_near(o.x, o.x + CHUNK - 1);
        if trees.is_empty() {
            return out;
        }
        let regrown: Vec<Option<(f32, u32)>> = trees.iter().map(|t| (how.tree)(t.x)).collect();
        let again: Vec<Option<flora::Tree>> = trees
            .iter()
            .zip(&regrown)
            .map(|(t, r)| {
                let &(grown, time) = r.as_ref()?;
                (grown >= SAPLING).then(|| flora::Tree::plan(t.x, t.base, &mut Rng::seeded(&[self.plan.seed, 0x7EE6, t.x as u64, time as u64]), t.species, t.snowy, t.grow * grown).tagged(t.tag))
            })
            .collect();
        let is_tree = |m: MaterialId| m == i.wood || m == i.leaves || m == i.needles || m == i.dark_leaves || i.hidden_wood.contains(&m) || m == i.birch_wood || m == i.birch_leaves;
        let inside = |t: &flora::Tree| t.bbox.2 >= o.x && t.bbox.0 < o.x + CHUNK && t.bbox.3 >= o.y && t.bbox.1 < o.y + CHUNK;
        // Mostly gone, as it should stand: hurt (it regrows whole). (One
        // still growing is only drawn as it grows.)
        let growing = |k: usize| regrown[k].is_some_and(|(g, _)| g < 1.0);
        for (k, t) in trees.iter().enumerate() {
            if !how.judge || growing(k) {
                continue;
            }
            let expected: Option<&flora::Tree> = if regrown[k].is_some() { again[k].as_ref() } else { Some(t) };
            let Some(e) = expected.filter(|e| inside(e)) else { continue };
            let (mut all, mut standing) = (0, 0);
            for ly in 0..CHUNK {
                for lx in 0..CHUNK {
                    if e.part_at(o.x + lx, o.y + ly, &self.leaf_edge).is_some() {
                        // (Not where another tree's stands: in front of
                        // it, or shown behind it once it's gone.)
                        let c = chunk.get_bg(lx as usize, ly as usize);
                        let of = platypus_sim::cell::marks::tree(c);
                        if is_tree(c.material) && of != 0 && of != e.tag {
                            continue;
                        }
                        all += 1;
                        standing += is_tree(c.material) as u32;
                    }
                }
            }
            if all >= 27 && standing * 10 < all * 6 {
                out.hurt_trees.push(t.x);
            }
        }
        // Drawn as they stand: the hurt ones gone (they regrow whole), the
        // regrown ones as big as they are now, the rest (as the seed made
        // them) mending where they were hurt (over a few days).
        let standing: Vec<&flora::Tree> = trees
            .iter()
            .enumerate()
            .filter(|(_, t)| !out.hurt_trees.contains(&t.x))
            .filter_map(|(k, t)| if regrown[k].is_some() { again[k].as_ref() } else { Some(*t) })
            .collect();
        let sprouting: Vec<&flora::Tree> = (0..trees.len()).filter(|&k| !out.hurt_trees.contains(&trees[k].x)).filter_map(|k| again[k].as_ref()).collect();
        // The dead: each lost tree (as it stood: as made, or its last
        // regrown self) while the new one is small, its trunk to a height.
        let dead: Vec<(flora::Tree, i32)> = trees
            .iter()
            .zip(&regrown)
            .filter_map(|(t, r)| {
                let &(grown, time) = r.as_ref()?;
                if grown >= SNAG_UNTIL || out.hurt_trees.contains(&t.x) {
                    return None;
                }
                let was = if time <= 1 { (*t).clone() } else { flora::Tree::plan(t.x, t.base, &mut Rng::seeded(&[self.plan.seed, 0x7EE6, t.x as u64, time as u64 - 1]), t.species, t.snowy, t.grow) };
                let share = 0.35 + 0.3 * (hash(&[self.plan.seed, 0x5A6, t.x as u64, time as u64]) & 0xFF) as f32 / 255.0;
                let top = was.base + (was.height as f32 * share) as i32;
                Some((was, top))
            })
            .collect();
        let snag = |x: i32, y: i32| {
            dead.iter().find_map(|(t, top)| {
                let mid = t.x as f32 + t.lean * ((y - t.base) as f32 / (t.height as f32 * t.stem).max(1.0)).clamp(0.0, 1.0).powi(2);
                match t.part_at(x, y, &self.leaf_edge) {
                    Some(TreePart::Wood(shade)) if y < *top && (x as f32 - mid).abs() <= t.girth + 2.25 => Some(shade / 2),
                    _ => None,
                }
            })
        };
        let natural = |m: MaterialId| m == i.air || is_tree(m) || m == i.charcoal || m == i.ash;
        for ly in 0..CHUNK {
            for lx in 0..CHUNK {
                let (x, y) = (o.x + lx, o.y + ly);
                let c = chunk.get_bg(lx as usize, ly as usize);
                if !natural(c.material) {
                    continue;
                }
                let mut tag = 0;
                let (want, shade) = self.background_of(x, y, &standing, &mut tag);
                // (Wood from before trees were told apart: told now.)
                if tag != 0 && c.material == want && platypus_sim::cell::marks::tree(c) == 0 {
                    out.sudden.push((CellPos::new(x, y), Cell { marks: platypus_sim::cell::marks::with_tree(c.marks, tag), ..c }));
                }
                let charred = if is_tree(want) || dead.is_empty() { None } else { snag(x, y) };
                let fix = if is_tree(want) {
                    c.material != want
                        && (sprouting.iter().any(|t| t.part_at(x, y, &self.leaf_edge).is_some()) || {
                            let due = due(x, y, 0xA14, (1.0, 3.0));
                            out.unhealed += !due as u32;
                            due
                        })
                } else if let Some(shade) = charred {
                    if c.material != i.charcoal {
                        out.sudden.push((CellPos::new(x, y), Cell { heat: self.heat[i.charcoal.0 as usize], ..Cell::new(i.charcoal, shade) }));
                    }
                    false
                } else if c.material == i.charcoal || c.material == i.ash {
                    let due = due(x, y, 0xA15, (0.5, 3.0));
                    out.unhealed += !due as u32;
                    due
                } else {
                    if is_tree(c.material) {
                        out.sudden.push((CellPos::new(x, y), Cell::AIR));
                    }
                    false
                };
                if fix {
                    let cell = if want == i.air { Cell::AIR } else { Cell { heat: self.heat[want.0 as usize], marks: platypus_sim::cell::marks::with_tree(0, tag), ..Cell::new(want, shade.unwrap_or(128)) } };
                    out.edits.push((CellPos::new(x, y), true, cell));
                }
            }
        }
        out
    }

    /// What the trees behind have in the cells one left (`gone`, with a bit
    /// for each tag that has left it): the background there as it would be without that tree. Only
    /// trees as the seed made them (not `lost`: one grown back is another
    /// shape, and mends in its own time).
    fn behind_trees(&self, gone: &[(CellPos, u16)], lost: &dyn Fn(i32) -> bool) -> Vec<(CellPos, Cell)> {
        let Some(x0) = gone.iter().map(|(p, _)| p.x).min() else { return Vec::new() };
        let x1 = gone.iter().map(|(p, _)| p.x).max().unwrap_or(x0);
        let near: Vec<&flora::Tree> = self.trees_near(x0, x1).into_iter().filter(|t| !lost(t.x)).collect();
        if near.is_empty() {
            return Vec::new();
        }
        // (A big tree is tens of thousands of cells, each asked of every
        // tree over it: shared out, it's in the tick it falls in.)
        use rayon::prelude::*;
        gone.par_chunks(1024)
            .flat_map_iter(|part| {
                let mut others: Vec<&flora::Tree> = Vec::with_capacity(near.len());
                let mut out = Vec::new();
                for &(p, of) in part {
                    others.clear();
                    others.extend(near.iter().copied().filter(|t| of >> t.tag & 1 == 0 && t.bbox.0 <= p.x && p.x <= t.bbox.2 && t.bbox.1 <= p.y && p.y <= t.bbox.3));
                    if others.is_empty() {
                        continue;
                    }
                    let mut tag = 0;
                    let (want, shade) = self.background_of(p.x, p.y, &others, &mut tag);
                    if tag != 0 {
                        out.push((p, Cell { heat: self.heat[want.0 as usize], marks: platypus_sim::cell::marks::with_tree(0, tag), ..Cell::new(want, shade.unwrap_or(128)) }));
                    }
                }
                out
            })
            .collect()
    }

    /// A chunk's fires burnt out (its cells into `out`): flames and smoke
    /// gone, what burnt no longer burning, the heat back to what it was
    /// made with.
    fn cool(&self, chunk: &Chunk, out: &mut Healed) {
        let i = &self.ids;
        let o = chunk.pos.origin();
        for ly in 0..CHUNK {
            for lx in 0..CHUNK {
                let p = CellPos::new(o.x + lx, o.y + ly);
                for back in [false, true] {
                    let c = if back { chunk.get_bg(lx as usize, ly as usize) } else { chunk.get(lx as usize, ly as usize) };
                    let rest = self.heat[c.material.0 as usize];
                    if c.material == i.fire || c.material == i.smoke {
                        out.edits.push((p, back, Cell::AIR));
                    } else if c.flags & platypus_sim::cell::flags::BURNING != 0 || (c.heat - rest).abs() > 60 {
                        out.edits.push((p, back, Cell { heat: rest, flags: c.flags & !platypus_sim::cell::flags::BURNING, ..c }));
                    }
                }
            }
        }
    }

    /// The background layer: walls underground (what you see in caves), trees
    /// above ground. Trees come with a shade (bark lit from one side, crowns
    /// lighter on top).
    /// A structure's material as itself: a weak or an illusory wall is its
    /// wall (no seam between them gives it away).
    fn canon(&self, m: MaterialId) -> MaterialId {
        let i = &self.ids;
        if m == i.cracked_stone || m == i.false_wall {
            i.crypt_stone
        } else if m == i.cracked_ashlar || m == i.false_ashlar {
            i.ashlar
        } else {
            m
        }
    }

    /// What's round a structure's block of `m` (`look::Around`): its eight
    /// neighbours, by what's at their middles (structure or not).
    fn around_block(&self, (bx, by): (i32, i32), m: MaterialId, back: bool, trees: &[&flora::Tree]) -> platypus_sim::look::Around {
        let at = |dx: i32, dy: i32| -> Option<MaterialId> {
            let (x, y) = ((bx + dx) * BLOCK + BLOCK / 2, (by + dy) * BLOCK + BLOCK / 2);
            if back {
                let (b, _) = self.background_at(x, y, trees);
                (b != self.ids.air).then_some(b)
            } else {
                let n = self.material_at(x, y);
                (self.solid[n.0 as usize] || self.plant[n.0 as usize] && self.tiles[n.0 as usize].is_some()).then_some(n)
            }
        };
        let open = |dx: i32, dy: i32| at(dx, dy).is_none();
        let me = self.canon(m);
        let other = |dx: i32, dy: i32| at(dx, dy).is_some_and(|n| self.canon(n) != me);
        platypus_sim::look::Around {
            n: open(0, 1),
            s: open(0, -1),
            w: open(-1, 0),
            e: open(1, 0),
            nw: open(-1, 1),
            ne: open(1, 1),
            sw: open(-1, -1),
            se: open(1, -1),
            other: [other(0, 1), other(0, -1), other(-1, 0), other(1, 0)],
            below: 0,
            above: 0,
        }
    }

    /// A structure's cell drawn as a built block would be (`look`), then aged
    /// by what it is: a crypt's edges chipped and its stone grimed, a
    /// castle's a little; a village kept. `None`: nothing there (rounded off,
    /// or chipped away).
    fn structure_cell(&self, mut c: Cell, x: i32, y: i32, kind: StructureKind, back: bool, a: platypus_sim::look::Around) -> Option<Cell> {
        let Some(tile) = &self.tiles[c.material.0 as usize] else { return Some(c) };
        let shade = if back {
            // (A wall behind: square, only darkened where it's open.)
            let wall = platypus_sim::look::Tile { round: 0.0, outline: false, ..tile.clone() };
            platypus_sim::look::shade(&wall, x, y, a)?
        } else {
            platypus_sim::look::shade(tile, x, y, a)?
        };
        c.shade = shade;
        let (chip, grime) = match kind {
            StructureKind::Crypt => (0.22, 0.25),
            StructureKind::Castle => (0.1, 0.12),
            _ => (0.0, 0.0),
        };
        let roll = |salt: u64| (hash(&[self.plan.seed, salt, x as u64, y as u64]) % 10_000) as f64 / 10_000.0;
        let (cx, cy) = (x.rem_euclid(BLOCK), y.rem_euclid(BLOCK));
        let edge = (a.n && cy == BLOCK - 1) || (a.s && cy == 0) || (a.w && cx == 0) || (a.e && cx == BLOCK - 1);
        if !back && edge && roll(0xC41) < chip {
            return None;
        }
        // Grime in blotches (three cells across), darker low down a room.
        let blotch = (hash(&[self.plan.seed, 0xC42, x.div_euclid(3) as u64, y.div_euclid(3) as u64]) % 10_000) as f64 / 10_000.0;
        if blotch < grime {
            c.shade = c.shade.saturating_sub(16).max(8);
        }
        Some(c)
    }

    /// Shade a cell belonging to a `sites::Site` with weathered, painterly
    /// dark-fantasy stonework:
    /// - Classical `FlutedColumn` gets smooth vertical Greek/Númenórean fluting
    ///   grooves without brick lines.
    /// - `CarvedStone` renders as pale ancient monolithic dressed stone with
    ///   subtle large-slab joints (20×12 cells) rather than sharp 8×8 bricks.
    /// - Tiled masonry softens harsh mortar contrast, drops sharp 1px bevels,
    ///   and layers organic multi-scale patina, vertical damp rain-streaks,
    ///   and soft ambient occlusion near crevices and undersides.
    fn site_cell(&self, mut c: Cell, x: i32, y: i32, sm: sites::SiteMat, site: &sites::Site, back: bool) -> Cell {
        use sites::SiteMat as S;
        let open_at = |dx: i32, dy: i32| -> bool {
            match site.cell_at(x + dx, y + dy) {
                Some((fg, bg)) => {
                    if back {
                        bg == S::Keep || bg == S::Air
                    } else {
                        !fg.is_solid()
                    }
                }
                None => true,
            }
        };

        // 1. Base material shading.
        match sm {
            S::SculptedStone => {
                // Dark weathered gothic sculpted stonework (statues, arch voussoirs,
                // gravestones): rich 3D directional rim highlight from upper-left,
                // deep shadow along right/underside silhouettes, organic chisel
                // grain, vertical drapery/rain streaks, and mossy cracks — ZERO flat gray!
                let open_l = open_at(-1, 0) || open_at(-2, 0);
                let open_r = open_at(1, 0) || open_at(2, 0);
                let open_u = open_at(0, 1) || open_at(0, 2);
                let open_d = open_at(0, -1) || open_at(0, -2);
                let deep_l = open_at(-1, 0);
                let deep_r = open_at(1, 0);
                let deep_u = open_at(0, 1);
                let deep_d = open_at(0, -1);

                // Soft 3D sculpted shading: highlight upper-left edges, carve shadow on right/under.
                let mut relief: i32 = 0;
                if deep_u { relief += 36; } else if open_u { relief += 18; }
                if deep_l { relief += 28; } else if open_l { relief += 14; }
                if deep_r { relief -= 38; } else if open_r { relief -= 18; }
                if deep_d { relief -= 34; } else if open_d { relief -= 16; }

                // Subtle chiseled vertical drapery folds & weathered micro-fissures.
                let fold = match (x + (y / 14)) .rem_euclid(7) {
                    0 => -18,
                    1 => -8,
                    3 => 14,
                    4 => 18,
                    _ => 0,
                };
                let crack_h = hash(&[self.plan.seed, 0x5C1, (x / 5) as u64, (y / 9) as u64]) % 100;
                let crack = if crack_h < 7 && ((x + y * 2).rem_euclid(5) == 0) { -34 } else { 0 };
                let coarse = ((hash(&[self.plan.seed, 0x5C2, x.div_euclid(4) as u64, y.div_euclid(4) as u64]) % 29) as i32) - 14;
                let fine = ((hash(&[self.plan.seed, 0x5C3, x as u64, y as u64]) % 17) as i32) - 8;
                let base = if back { 132 } else { 156 };
                c.shade = (base + relief + fold + crack + coarse + fine).clamp(16, 238) as u8;
            }
            S::FlutedColumn => {
                // Classical vertical column flutes (5-cell period) + subtle horizontal
                // drum joints every 18 cells, softly weathered on rich 6-stop ashlar.
                let phase = x.rem_euclid(5);
                let flute: i32 = match phase {
                    0 => -28,
                    1 => 14,
                    2 => 30,
                    3 => 10,
                    _ => -18,
                };
                let drum_seam = if y.rem_euclid(18) == 0 { -28 } else if y.rem_euclid(18) == 1 { 10 } else { 0 };
                let grain = ((hash(&[self.plan.seed, 0xF10, x as u64, y as u64]) % 19) as i32) - 9;
                let base = if back { 134 } else { 166 };
                c.shade = (base + flute + drum_seam + grain).clamp(20, 240) as u8;
            }
            S::CarvedStone => {
                // Pale ancient Númenórean / classical dressed stone: large weathered
                // slabs (22×12) with 3D edge highlights & gentle worn seams on 6-stop ashlar.
                let row = y.div_euclid(12);
                let sx = (x + (row & 1) * 11).rem_euclid(22);
                let sy = y.rem_euclid(12);
                let seam = if sy == 0 || sx == 0 { -26 } else if sy == 1 || sx == 1 { 10 } else { 0 };
                let edge_lit: i32 = if open_at(0, 1) || open_at(-1, 0) { 18 } else if open_at(1, 0) || open_at(0, -1) { -22 } else { 0 };
                let slab_var = ((hash(&[self.plan.seed, 0xC49, (x + (row & 1) * 11).div_euclid(22) as u64, row as u64]) % 31) as i32) - 15;
                let grain = ((hash(&[self.plan.seed, 0xC4A, x as u64, y as u64]) % 17) as i32) - 8;
                let base = if back { 124 } else { 158 };
                c.shade = (base + seam + edge_lit + slab_var + grain).clamp(18, 238) as u8;
            }
            _ if self.tiles[c.material.0 as usize].is_some() => {
                let tile = self.tiles[c.material.0 as usize].as_ref().unwrap();
                let flat = platypus_sim::look::Tile { round: 0.0, outline: false, ..tile.clone() };
                let a = platypus_sim::look::Around {
                    n: open_at(0, 1),
                    s: open_at(0, -1),
                    w: open_at(-1, 0),
                    e: open_at(1, 0),
                    nw: open_at(-1, 1),
                    ne: open_at(1, 1),
                    sw: open_at(-1, -1),
                    se: open_at(1, -1),
                    other: [false; 4],
                    below: 0,
                    above: 0,
                };
                if let Some(shade) = platypus_sim::look::shade(&flat, x, y, a) {
                    // Soften overly sharp 8×8 brick mortar contrast on weathered stone
                    // while keeping glass/wood crisp.
                    let soften = matches!(sm, S::Ashlar | S::CryptStone | S::StoneWall | S::Cobblestone | S::Brick);
                    c.shade = if soften {
                        ((shade as u16 * 72 + 122 * 28) / 100) as u8
                    } else {
                        shade
                    };
                }
            }
            _ => {
                // Natural stone / slate / basalt / sandstone inside sites: fine organic grain.
                let block_var = ((hash(&[self.plan.seed, 0xC4B, x.div_euclid(5) as u64, y.div_euclid(4) as u64]) % 23) as i32) - 11;
                let fine = ((hash(&[self.plan.seed, 0xC4C, x as u64, y as u64]) % 13) as i32) - 6;
                c.shade = (c.shade as i32 + block_var + fine).clamp(20, 236) as u8;
            }
        }

        // Skip patina/streaks on doors, glowing glass, crystals, water, or plants.
        if matches!(sm, S::MoonGlass | S::DiamondPane | S::Door | S::LeadedGlass | S::StainedGlass | S::RoseGlass | S::Glass | S::Crystal | S::Water | S::Oil | S::Moss | S::GlowVine | S::Cobweb | S::TallGrass) {
            return c;
        }

        // 2. Soft underside shadow & gentle weathered edge falloff (no sharp bright rim!).
        if !back {
            if open_at(0, -1) {
                c.shade = c.shade.saturating_sub(18).max(16);
            } else if open_at(0, -2) {
                c.shade = c.shade.saturating_sub(8).max(18);
            }
        } else {
            // Subtle interior AO where background wall meets foreground walls/ceilings.
            let near_fg = |dx: i32, dy: i32| site.cell_at(x + dx, y + dy).is_some_and(|(fg, _)| fg.is_solid());
            let mut ao = 0u8;
            if near_fg(0, 1) || near_fg(0, 2) {
                ao += 16;
            }
            if near_fg(0, -1) || near_fg(0, -2) {
                ao += 12;
            }
            if near_fg(-1, 0) || near_fg(1, 0) || near_fg(-2, 0) || near_fg(2, 0) {
                ao += 10;
            }
            c.shade = c.shade.saturating_sub(ao).max(12);
        }

        // 3. Organic dampness: vertical rain-streaks (stretched in y) + broad mottled patina.
        let streak = (hash(&[self.plan.seed, 0xC44, x.div_euclid(3) as u64, y.div_euclid(18) as u64]) % 1000) as f32 / 1000.0;
        if streak < site.grime * 0.9 {
            c.shade = c.shade.saturating_sub(16).max(12);
        }
        let blotch = (hash(&[self.plan.seed, 0xC43, x.div_euclid(7) as u64, y.div_euclid(7) as u64]) % 1000) as f32 / 1000.0;
        if blotch < site.grime {
            c.shade = c.shade.saturating_sub(14).max(10);
        }
        c
    }

    fn background_at(&self, x: i32, y: i32, trees: &[&flora::Tree]) -> (MaterialId, Option<u8>) {
        self.background_of(x, y, trees, &mut 0)
    }

    /// The background at a cell: what, its shade if it has one of its own,
    /// and into `tag`, which tree's it is (`Tree::tag`; left alone if it's
    /// not a tree's wood or leaves).
    fn background_of(&self, x: i32, y: i32, trees: &[&flora::Tree], tag: &mut u8) -> (MaterialId, Option<u8>) {
        let mut cut = false;
        let base = self.wall_before_fissures(x, y, trees, tag, &mut cut);
        if cut { (self.ids.air, None) } else { base }
    }

    // Keep the underlying material so chunk generation consumes the same
    // shade rolls for the foreground on both sides of a new opening.
    fn wall_before_fissures(&self, x: i32, y: i32, trees: &[&flora::Tree], tag: &mut u8, cut: &mut bool) -> (MaterialId, Option<u8>) {
        let i = &self.ids;
        // Dark-fantasy cell-accurate sites take priority over natural trees/back walls.
        if let Some((_, bg, _)) = self.plan.sites.cell_at(x, y)
            && bg != sites::SiteMat::Keep
        {
            return (i.site_mat(bg), None);
        }
        // (Behind a chest, whatever would be there.)
        if let Some((g, kind)) = self.plan.structures.glyph_at(x, y).filter(|(g, _)| *g != Glyph::Chest) {
            return (if g == Glyph::Sky { i.air } else { i.style(kind).0 }, None);
        }
        // Wood before leaves, whichever tree they belong to: a neighbour's
        // crown must not hide a trunk (its own leaves would lose their wood).
        // (And wood hidden in leaves before leaves, the same: it's what
        // holds its tree together.)
        // Where two trees' wood crosses, the thicker's: a trunk is whole,
        // the limb that crosses it runs on behind it.
        let mut leaves = None;
        let mut hidden: Option<(Foliage, u8, u8)> = None;
        let mut wood: Option<(MaterialId, u8, u8, f32)> = None;
        for t in trees {
            match t.part_and_girth(x, y, &self.leaf_edge) {
                Some((TreePart::Wood(shade), girth)) if wood.is_none_or(|(.., g)| girth > g) => wood = Some((if t.species == flora::Species::Birch { i.birch_wood } else { i.wood }, shade, t.tag, girth)),
                Some((TreePart::Hidden(kind, shade), _)) if hidden.is_none() => hidden = Some((kind, shade, t.tag)),
                Some((TreePart::Leaves(kind, shade), _)) if leaves.is_none() => leaves = Some((kind, shade, t.tag)),
                _ => {}
            }
        }
        if let Some((m, shade, of, _)) = wood {
            *tag = of;
            return (m, Some(shade));
        }
        if let Some((kind, shade, of)) = hidden {
            *tag = of;
            return (i.hidden_wood[kind as usize], Some(shade));
        }
        if let Some((kind, shade, of)) = leaves {
            *tag = of;
            let m = match kind {
                Foliage::Leaves => i.leaves,
                Foliage::Needles => i.needles,
                Foliage::Dark => i.dark_leaves,
                Foliage::Birch => i.birch_leaves,
            };
            return (m, Some(shade));
        }
        if let Some(isl) = self.plan.island_at(x)
            && !matches!(isl.at(x, y), IslandCell::None | IslandCell::Water)
        {
            return (i.stone, None);
        }
        // (Nothing behind an asteroid: what's blasted or mined out of it is
        // gone, open to the stars.)
        if y >= self.plan.asteroids.floor {
            return (i.air, None);
        }
        let depth = self.surface_at(x) - y;
        if depth <= 14
            && let Some(shade) = self.plan.spire_bg_at(x, y)
        {
            return (i.crystal, Some(shade));
        }
        if depth > 24
            && let Some((shade, root)) = self.plan.caves.crystal_bg_at(x, y)
            && self.rooted(root)
        {
            return (i.crystal, Some(shade));
        }
        if depth > 24
            && let Some((m, foot)) = self.plan.caves.mushroom_at(x, y)
            && self.rooted(foot)
        {
            return match m {
                caves::Shroom::Stem => (i.mushroom_stem, None),
                caves::Shroom::Cap(shade) => (i.mushroom_cap, Some(shade)),
                caves::Shroom::Gills => (i.mushroom_gills, None),
                caves::Shroom::Glow => (i.mushroom_glow, None),
            };
        }
        let wall = if depth > 24 {
            let band = self.plan.rock_band(x, y);
            let field = self.cavern_field(x, y, depth, band);
            // Preserve the original no-shade-roll path for old cavern cores.
            if field > 0.33 {
                return (i.air, None);
            }
            // Take the cut a little behind the foreground silhouette. A
            // smaller opening leaves a stripe above the floor of the vault.
            *cut = field > CAVERN_EDGE - 0.018
                || (depth > 200 && matches!(band, Band::Caverns | Band::Deep) && self.plan.caves.rear_opening(x, y, &self.open_rooms))
                // (A great hollow's back wall is whole.)
                || (field < 0.18 && self.rear_fissure(x, y, depth, band) && !self.plan.caves.in_hollow(x, y));
            self.rock(x, y, band)
        } else if depth > 9 { i.dirt } else { i.air };
        (wall, None)
    }

    /// How tall the grass stands at column `x` (cells; 0: none), its
    /// ground's top at `surface`. Tall grass grows out of grassy ground: in meadows with bare patches
    /// between them (natural firebreaks), each blade its own height, rising
    /// and falling in clumps (`GRASS_CLUMP` columns), and now and then a
    /// stand far above the rest.
    fn grass_height(&self, x: i32, surface: i32) -> i32 {
        let ground = self.material_at(x, surface - 1);
        if ground != self.ids.grass {
            return 0;
        }
        let m = self.seam(x as f64, |xf| self.meadow.get([xf / 105.0, 3.3]));
        // (The start's plain is a meadow: grass all over it, deep in
        // places and short in others, hardly a bare patch; easing into
        // the land's own over its last few hundred cells.)
        let inside = self.in_meadow(x);
        let m = m + (m * 0.45 + 0.4 - m) * inside;
        let blade = (hash(&[self.plan.seed, 0x6A55, x as u64]) % 100) as f64 / 100.0;
        // (A clump's height, eased into the next one's across it: most
        // between 0.65 and 1.25 of the meadow's, one in twelve a tall stand
        // at 1.6–2.1.)
        let clump = |i: i32| {
            let c = (hash(&[self.plan.seed, 0x6A56, i as u64]) % 1000) as f64 / 1000.0;
            if c < GRASS_TALL { 1.6 + c / GRASS_TALL * 0.5 } else { 0.65 + (c - GRASS_TALL) / (1.0 - GRASS_TALL) * 0.6 }
        };
        let (i, f) = (x.div_euclid(GRASS_CLUMP), x.rem_euclid(GRASS_CLUMP) as f64 / GRASS_CLUMP as f64);
        let f = f * f * (3.0 - 2.0 * f);
        let tuft = clump(i) * (1.0 - f) + clump(i + 1) * f;
        (((m + 0.2) * 19.5 * (0.3 + 0.7 * blade) * tuft) as i32).clamp(0, GRASS_MOST)
    }

    /// How far into the start's meadow column `x` is: 0 outside it, 1 a
    /// few hundred cells in.
    fn in_meadow(&self, x: i32) -> f64 {
        let (p0, p1, _) = self.plan.plain;
        ((x - p0).min(p1 - x) as f64 / 300.0).clamp(0.0, 1.0)
    }

    /// Trees stand within 110 columns of `x` (none with its trunk within
    /// `clear` of it).
    fn wooded(&self, x: i32, clear: i32) -> bool {
        let near = self.plan.forest.near(x - 110, x + 110);
        near.iter().any(|t| (t.x - x).abs() < 110) && near.iter().all(|t| (t.x - x).abs() > clear)
    }

    /// What grows out of grassy ground into the open air at a cell: tall
    /// grass anywhere; in the start's meadow, flowers too (a head two
    /// cells high on a stalk of the grass, in drifts of a colour) and
    /// bushes (low domes of leaves, standing on the ground).
    fn growth_at(&self, x: i32, y: i32) -> Option<MaterialId> {
        let surface = self.surface_at(x);
        let above = y - surface;
        if !(0..GRASS_MOST + 2).contains(&above) {
            return None;
        }
        let meadow = self.in_meadow(x);
        // A boulder or a fallen log lying in the meadow: one stretch of
        // 300 columns in three has a boulder (half sunk, 9 to 17 across),
        // one in seven a log (26 to 44 long, 4 or 5 thick): things to
        // climb on, kick, break up or chop for a first few logs.
        if meadow >= 1.0 {
            let seed = self.plan.seed;
            let slot = x.div_euclid(THING_EVERY);
            let h = hash(&[seed, 0x7417, slot as u64]);
            let cx = slot * THING_EVERY + 60 + ((h >> 8) % (THING_EVERY as u64 - 120)) as i32;
            let what = h % 100;
            if what < 48 && (x - cx).abs() <= 24 && (cx - self.plan.width / 2).abs() > 90 && self.plan.water_at(cx).is_none() {
                let s0 = self.surface_at(cx);
                if what < 33 {
                    let r = 4.5 + ((h >> 24) % 5) as f64;
                    let (dx, dy) = ((x - cx) as f64, (y - s0) as f64 - r * 0.45);
                    // (Not a ball: a little flat, its edge a little rough.)
                    let rough = (hash(&[seed, 0x7418, x as u64, y as u64]) % 100) as f64 / 100.0 * 0.9;
                    if dx * dx + dy * dy * 1.5 <= (r - rough) * (r - rough) {
                        return Some(self.ids.boulder);
                    }
                } else {
                    let (half, thick) = (13 + ((h >> 24) % 10) as i32, 4 + ((h >> 32) % 2) as i32);
                    if (x - cx).abs() <= half && (0..thick).contains(&(y - s0)) {
                        return Some(self.ids.wood);
                    }
                }
            }
        }
        // In the woods, what's left of trees: a stump (7 to 11 across, 4
        // to 7 high) in one stretch of 300 columns in five, a fallen log
        // in one in seven, where trees stand near.
        if meadow < 1.0 {
            let seed = self.plan.seed;
            let slot = x.div_euclid(THING_EVERY);
            let h = hash(&[seed, 0x7419, slot as u64]);
            let cx = slot * THING_EVERY + 60 + ((h >> 8) % (THING_EVERY as u64 - 120)) as i32;
            let what = h % 100;
            if what < 34 && (x - cx).abs() <= 22 {
                let s0 = self.surface_at(cx);
                let (half, thick) = if what < 14 { (13 + ((h >> 24) % 10) as i32, 4 + ((h >> 32) % 2) as i32) } else { (3 + ((h >> 24) % 3) as i32, 4 + ((h >> 32) % 4) as i32) };
                // (A stump's top is broken: a column lower, the next not.)
                let broken = if what < 14 { 0 } else { (hash(&[seed, 0x741A, x as u64]) % 3) as i32 };
                if (x - cx).abs() <= half && (0..thick - broken).contains(&(y - s0)) && self.wooded(cx, 16) && self.plan.water_at(cx).is_none() && self.material_at(cx, s0 - 1) == self.ids.grass {
                    return Some(self.ids.wood);
                }
            }
        }
        let grass = self.grass_height(x, surface);
        // (Bushes under the trees too, fewer than in the meadow.)
        // (Asked cheapest first: this is every cell over the ground.)
        let bushy = {
            let slot = x.div_euclid(BUSH_EVERY);
            if meadow > 0.0 {
                meadow
            } else if above < 14 && ((hash(&[self.plan.seed, 0xB054, slot as u64]) % 100) as f64) < BUSH_CHANCE * 0.7 && self.wooded(slot * BUSH_EVERY + BUSH_EVERY / 2, 0) {
                0.7
            } else {
                0.0
            }
        };
        if (meadow > 0.0 || bushy > 0.0) && self.material_at(x, surface - 1) == self.ids.grass {
            let seed = self.plan.seed;
            // A bush: one in five of the 40-column stretches has one,
            // 13 to 23 across and 8 to 13 high (over the grass).
            let slot = x.div_euclid(BUSH_EVERY);
            let h = hash(&[seed, 0xB054, slot as u64]);
            if ((h % 100) as f64) < BUSH_CHANCE * bushy {
                let half = 6 + ((h >> 8) % 6) as i32;
                let mid = slot * BUSH_EVERY + half + ((h >> 16) % (BUSH_EVERY - 2 * half) as u64) as i32;
                let high = 8.0 + ((h >> 24) % 6) as f64;
                let off = (x - mid) as f64 / (half as f64 + 0.5);
                // (Its top a little ragged, column by column.)
                let ragged = (hash(&[seed, 0xB055, x as u64]) % 2) as f64;
                if off.abs() < 1.0 && (above as f64) < (high * (1.0 - off * off).sqrt() - ragged).round() {
                    // (Berries on some: a red one here and there in it.)
                    let berry = (h >> 32) % 3 == 0 && above > 2 && hash(&[seed, 0xB056, x as u64, y as u64]) % 14 == 0;
                    return Some(if berry { self.ids.flowers[2] } else { self.ids.bush });
                }
            }
            // A flower: where they drift (a patch of them, then none), on
            // grass that stands at least 2 high, one column in a few.
            let drift = self.meadow.get([x as f64 / 70.0, 9.1]);
            let chance = ((drift + 0.15) * 90.0).clamp(0.0, 34.0) * meadow;
            // (Some two columns wide: the one beside a broad one flowers too.)
            let flowers = |x: i32| {
                let h = hash(&[seed, 0xF10E, x as u64]);
                (((h % 100) as f64) < chance, (h >> 8) % 3 == 0)
            };
            if grass >= 2 && (above == grass || above == grass + 1) && (flowers(x).0 || flowers(x - 1) == (true, true)) {
                // (A drift is mostly one colour, a few of the others in it.)
                let patch = hash(&[seed, 0xF10F, x.div_euclid(90) as u64]);
                let own = hash(&[seed, 0xF110, if flowers(x).0 { x } else { x - 1 } as u64]);
                let kind = if own % 5 == 0 { own >> 8 } else { patch } % 4;
                return Some(self.ids.flowers[kind as usize]);
            }
        }
        (above < grass).then_some(self.ids.tall_grass)
    }

    fn methane_at(&self, x: i32, y: i32) -> bool {
        const PATCH: i32 = 192;
        let h = hash(&[self.plan.seed, 0x6A57, x.div_euclid(PATCH) as u64, y.div_euclid(PATCH) as u64]);
        if h % 100 >= 54 {
            return false;
        }
        // Margins keep the entire lens inside its patch, even across chunks.
        let dx = x.rem_euclid(PATCH) - 24 - ((h >> 8) % 144) as i32;
        let dy = y.rem_euclid(PATCH) - 18 - ((h >> 24) % 156) as i32;
        if dx.abs() > 22 || dy.abs() > 16 {
            return false;
        }
        let rx = 12.0 + ((h >> 44) & 7) as f64;
        let ry = 8.0 + ((h >> 48) % 6) as f64;
        let edge = self.pockets.get([x as f64 / 9.0, y as f64 / 7.0, 23.3]);
        (dx as f64 / rx).powi(2) + (dy as f64 / ry).powi(2) < 1.0 + 0.23 * edge
    }

    fn material_at(&self, x: i32, y: i32) -> MaterialId {
        let i = &self.ids;
        let plan = &*self.plan;
        // Up in space: an asteroid, or nothing.
        if y >= plan.asteroids.floor {
            return match plan.asteroids.at(plan.wrap(x), y) {
                space::Cell::None | space::Cell::Hollow => i.air,
                space::Cell::Stone => i.stone,
                space::Cell::Basalt => i.basalt,
                space::Cell::Regolith => i.regolith,
                space::Cell::Ice => i.ice,
                space::Cell::Grit => i.gravel,
                space::Cell::Starmetal => i.starmetal,
                space::Cell::Solarite => i.solarite,
            };
        }
        if y < 9 + (hash(&[plan.seed, 77, x as u64]) % 6) as i32 {
            return i.bedrock;
        }
        if let Some((fg, _, _)) = plan.sites.cell_at(x, y)
            && fg != sites::SiteMat::Keep
        {
            return i.site_mat(fg);
        }
        if let Some((g, kind)) = plan.structures.glyph_at(x, y) {
            return self.built(g, kind, x, y);
        }
        let surface = plan.surface_at(x);
        let (xf, yf) = (x as f64, y as f64);
        // Steep mountain faces wander sideways: the ground here is the
        // planned surface a little way off, so they get overhangs and ledges
        // while crests and gentle slopes (where trees stand) stay put.
        let rugged = plan.rugged_at(x) as f64;
        let slope = (plan.surface_at(x + 6) - plan.surface_at(x - 6)).abs() as f64 / 12.0;
        // (Never more than `OVERHANG_RISE` up or down, so a column goes from
        // rock to air once or twice, not over and over: on a steep face the
        // full wander shifted the ground hundreds of cells and left shreds
        // and floating blobs.)
        let wander = (OVERHANG * rugged * ((slope - 0.8) / 0.8).clamp(0.0, 1.0)).min(OVERHANG_RISE / slope.max(1.0));
        let ground = if wander > 0.5 { plan.surface_at(x + (self.seam(xf, |xf| self.overhang.get([xf, yf * 0.8])) * wander) as i32) } else { surface };
        let depth = ground - y;
        // The ground's own temperature: snow and ice where it's freezing.
        let cold = plan.climate.ambient(x, surface) <= 0;
        if depth <= 0 {
            // An erupted crystal outcrop (faceted hexagonal prisms + fractured
            // dark mineral collar mound: the optics arc).
            if let Some(hit) = plan.spire_cell_at(x, y) {
                return match hit {
                    crystal::ClusterHit::Crystal(_) => i.crystal,
                    crystal::ClusterHit::Collar => {
                        if hash(&[plan.seed, 0xC011, (x >> 1) as u64, (y >> 1) as u64]).is_multiple_of(4) {
                            i.slate
                        } else {
                            i.basalt
                        }
                    }
                };
            }
            if let Some(w) = plan.water_at(x)
                && y < w
                && y >= surface
            {
                return if plan.climate.ambient(x, y) <= 0 { i.ice } else { i.water };
            }
            if let Some(isl) = plan.island_at(x) {
                match isl.at(x, y) {
                    IslandCell::Grass => return if plan.climate.ambient(x, y) <= 0 { i.snow } else { i.grass },
                    IslandCell::Dirt => return i.dirt,
                    IslandCell::Stone => return i.stone,
                    IslandCell::Aerolite => return i.aerolite,
                    IslandCell::Fulgurite => return i.fulgurite,
                    IslandCell::Water => return if plan.climate.ambient(x, y) <= 0 { i.ice } else { i.water },
                    IslandCell::Spring => return i.spring,
                    IslandCell::Cave => return i.air,
                    IslandCell::None => {}
                }
            }
            // A drifter, as the seed made it (the game moves it after).
            match plan.drifter_at(x, y) {
                Some(IslandCell::Grass) => return if plan.climate.ambient(x, y) <= 0 { i.snow } else { i.grass },
                Some(IslandCell::Dirt) => return i.dirt,
                Some(IslandCell::Stone) => return i.stone,
                Some(IslandCell::Aerolite) => return i.aerolite,
                Some(IslandCell::Fulgurite) => return i.fulgurite,
                _ => {}
            }
            return i.air;
        }

        let band = plan.rock_band(x, y);
        if band == Band::Underworld {
            return self.underworld(x, y);
        }
        // (Nothing opens by the sea's water, or it would drain.)
        if !plan.by_the_sea(x, y) {
            if plan.chasm_at(x, y) {
                return i.air;
            }
            if let Some(open) = self.cavity(x, y, depth, band) {
                return open;
            }
        }
        let under_water = plan.water_at(x).is_some();

        let biome = plan.biome_at(x);
        let soil = 12 + (self.seam(xf, |xf| self.strata.get([xf / 60.0, 0.5])) * 7.5) as i32;
        if under_water {
            // Lake and sea beds: sand over the usual ground.
            if depth <= 8 + soil / 2 {
                return i.sand;
            }
        } else if matches!(biome, Biome::Ocean | Biome::Desert) && slope < 1.2 {
            let sand = if biome == Biome::Desert { 45 + (self.seam(xf, |xf| self.strata.get([xf / 135.0, 2.5])) * 21.0) as i32 } else { 18 };
            if depth <= sand {
                return i.sand;
            }
            if biome == Biome::Desert && depth <= sand + 90 {
                return i.sandstone;
            }
        } else {
            // Snow where the ground freezes (deeper the colder), bare rock
            // on rugged slopes, grass and dirt elsewhere.
            // (Not on steep faces: snow slides off, so ledges hold it.)
            // (Very cold, it clings to steeper faces too: snow-filled peaks.)
            let t = plan.climate.ambient(x, surface);
            if cold && slope < if t <= -15 { 5.0 } else if t <= -8 { 3.0 } else { 1.6 } {
                // As thick across a steep face as on the flat (depth here is
                // measured straight down): a cell and a half a degree of
                // frost, 36 at most.
                if depth as f64 <= ((2 - t) as f64 * 1.5).min(36.0) * (1.0 + slope) {
                    return i.snow;
                }
            }
            // Soil thins on steep ground; bare rock on cliffs.
            let soil = (soil as f64 * (1.0 - (slope - 0.6) / 0.8).clamp(0.0, 1.0)) as i32;
            if depth == 1 && soil > 0 && !cold {
                return i.grass;
            }
            if depth <= soil {
                return i.dirt;
            }
            if rugged > 0.3 && depth <= 5 && self.seam(xf, |xf| self.pockets.get([xf / 18.0, yf / 18.0, 5.5])) > 0.3 {
                return i.gravel;
            }
        }
        // One broad reservoir per occupied patch. A high noise threshold
        // alone used to leave single-cell pinpricks all through the rock.
        if depth > 270 && self.methane_at(plan.wrap(x), y) {
            return i.methane;
        }
        let shallow = matches!(band, Band::Sky | Band::Peaks | Band::Surface | Band::Underground);
        // Pockets inside rock: sand and gravel up high, rarer below.
        let p = self.seam(xf, |xf| self.pockets.get([xf / 67.5, yf / 67.5, 7.1]));
        if p > if shallow { 0.55 } else { 0.7 } && depth > 18 {
            return i.sand;
        }
        if p < if shallow { -0.6 } else { -0.7 } && depth > 18 {
            return i.gravel;
        }
        if let Some(m) = self.mineral(x, y, band) {
            return m;
        }
        self.rock(x, y, band)
    }

    /// A dry cave floor with room to stand (12 × 30 cells), searching out from
    /// `x` and down from `y`.
    fn cave_floor_near(&self, x: i32, y: i32) -> Option<CellPos> {
        let air = |x: i32, y: i32| self.material_at(x, y) == self.ids.air;
        let solid = |x: i32, y: i32| {
            let m = self.material_at(x, y);
            m != self.ids.air && m != self.ids.water && m != self.ids.lava && m != self.ids.oil && m != self.ids.acid
        };
        (0..4_500).step_by(12).flat_map(|d| [x + d, x - d]).find_map(|x| {
            (y - 1_200..=y).rev().find(|&y| solid(x, y - 1) && (0..30).all(|dy| air(x, y + dy) && air(x + 11, y + dy)) && solid(x + 11, y - 1)).map(|y| CellPos::new(x + 6, y + 3))
        })
    }

    /// What a structure's glyph makes at a cell. Candles, spikes,
    /// platforms, moss and cobwebs are shapes inside their block (drawn for
    /// an 8-cell block); chests aren't cells (see `structure_spawns`).
    fn built(&self, g: Glyph, kind: StructureKind, x: i32, y: i32) -> MaterialId {
        const _: () = assert!(BLOCK == 8, "the shapes inside a block below are drawn for 8 × 8 cells: redraw them");
        let i = &self.ids;
        let (bx, by) = (x.rem_euclid(BLOCK), y.rem_euclid(BLOCK));
        let (wall, weak, illusory) = i.style(kind);
        let s = &self.plan.structures;
        let glyph = |dx: i32, dy: i32| s.glyph_at(x + dx * BLOCK, y + dy * BLOCK).map(|(g, _)| g);
        // Age, from the place alone: a block's roll, and a cell's.
        let block = hash(&[self.plan.seed, 0xA6E, x.div_euclid(BLOCK) as u64, y.div_euclid(BLOCK) as u64]);
        let cell = hash(&[self.plan.seed, 0xA6F, x as u64, y as u64]);
        let crypt = kind == StructureKind::Crypt;
        match g {
            // A crypt's ceiling has fallen in here and there.
            Glyph::Wall if crypt && block % 100 < 4 && glyph(0, -1) == Some(Glyph::Open) && glyph(0, 1) == Some(Glyph::Wall) => i.gravel,
            Glyph::Wall => wall,
            Glyph::Open => {
                // Moss on a crypt's floors, in patches: a cell thick, tufts
                // of two.
                if crypt && (by == 0 || by == 1 && (cell >> 8).is_multiple_of(3)) && glyph(0, -1) == Some(Glyph::Wall) && block.is_multiple_of(3) && !cell.is_multiple_of(4) {
                    return i.moss;
                }
                // Cobwebs in the top corners of rooms: a triangle up to
                // fifteen cells from the corner, ragged.
                let up = if glyph(0, 1) == Some(Glyph::Wall) {
                    BLOCK - 1 - by
                } else if glyph(0, 2) == Some(Glyph::Wall) && glyph(0, 1) == Some(Glyph::Open) {
                    2 * BLOCK - 1 - by
                } else {
                    return i.air;
                };
                let side = [(-1, bx), (1, BLOCK - 1 - bx)].into_iter().filter_map(|(d, near)| {
                    if glyph(d, 0) == Some(Glyph::Wall) {
                        Some(near)
                    } else if glyph(d * 2, 0) == Some(Glyph::Wall) && glyph(d, 0) == Some(Glyph::Open) {
                        Some(near + BLOCK)
                    } else {
                        None
                    }
                });
                // (Some corners: by the two-block tile.)
                // (Not where people live.)
                let webbed = kind != StructureKind::Village && hash(&[self.plan.seed, 0xA70, x.div_euclid(2 * BLOCK) as u64, y.div_euclid(2 * BLOCK) as u64]).is_multiple_of(3);
                match side.min() {
                    Some(d) if up + d < 15 && webbed && !cell.is_multiple_of(5) => i.cobweb,
                    _ => i.air,
                }
            }
            Glyph::Weak => weak,
            Glyph::Illusory => illusory,
            Glyph::Planks => i.planks,
            // The block's top half (as a placed platform).
            Glyph::Platform if by >= BLOCK / 2 => i.platform,
            Glyph::Rubble => i.gravel,
            Glyph::Water => i.water,
            Glyph::Lava => i.lava,
            // (A candle is a thing, not cells: `spawns`, a `candle` prop.)
            // A tooth a block, pointing up, with a gap between teeth:
            //   ...#....
            //   ..###...
            //   .#####..
            //   #######.
            //   ########
            Glyph::Spikes if by == 0 || (by == 1 && bx <= 6) || (by == 2 && (1..=5).contains(&bx)) || (by == 3 && (2..=4).contains(&bx)) || (by == 4 && bx == 3) => i.spikes,
            _ => i.air,
        }
    }

    /// Specks: small solid pieces floating free (a sliver a cave left, a
    /// crystal whose wall another cave took, a shred of a mountain's
    /// overhang): any solid piece of at most `SPECK_MOST` cells, followed
    /// into the chunks round as generated up to `SPECK_MARGIN` cells out,
    /// that doesn't reach past that, becomes what it floats in (its cells in
    /// this chunk; the chunks round judge it the same and take theirs).
    /// Pieces reaching further are left (it can't see them whole), and
    /// structures keep theirs. The chunks round are read only where a piece
    /// goes, so a chunk of plain ground pays little.
    fn sweep_specks(&self, pos: ChunkPos, cells: &mut [Cell]) {
        const M: i32 = SPECK_MARGIN;
        const W: i32 = CHUNK + 2 * M;
        // Per window cell: bit 0 known, bit 1 solid, bit 2 seen.
        const KNOWN: u8 = 1;
        const SOLID: u8 = 2;
        const SEEN: u8 = 4;
        let mats_solid = |c: Cell| !c.is_air() && self.solid[c.material.0 as usize];
        let built = self.plan.structures.pieces_in(pos.x, pos.y).next().is_some() || self.plan.sites.has_in_chunk(pos.x, pos.y);
        let o = pos.origin();
        let inside = |x: i32, y: i32| (0..CHUNK).contains(&x) && (0..CHUNK).contains(&y);
        let mut state = vec![0u8; (W * W) as usize];
        let solid_at = |state: &mut [u8], cells: &[Cell], x: i32, y: i32| -> bool {
            let w = ((y + M) * W + x + M) as usize;
            if state[w] & KNOWN == 0 {
                let s = if inside(x, y) { mats_solid(cells[(y * CHUNK + x) as usize]) } else { self.solid[self.material_at(o.x + x, o.y + y).0 as usize] };
                state[w] |= KNOWN | if s { SOLID } else { 0 };
            }
            state[w] & SOLID != 0
        };
        let mut piece: Vec<(i32, i32)> = Vec::new();
        let mut stack: Vec<(i32, i32)> = Vec::new();
        for start in 0..(CHUNK * CHUNK) {
            let (sx, sy) = (start % CHUNK, start / CHUNK);
            let sw = ((sy + M) * W + sx + M) as usize;
            // (A drifter's not a speck: it holds itself up.)
            if state[sw] & SEEN != 0 || !solid_at(&mut state, cells, sx, sy) || self.plan.drifter_at(o.x + sx, o.y + sy).is_some() {
                continue;
            }
            piece.clear();
            stack.push((sx, sy));
            state[sw] |= SEEN;
            // (Too big, or past the margin: kept. It's still followed, but
            // only inside this chunk, so its cells here aren't started on
            // again.)
            let (mut keep, mut around) = (false, None);
            while let Some((x, y)) = stack.pop() {
                piece.push((x, y));
                if piece.len() > SPECK_MOST {
                    keep = true;
                }
                for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                    let (qx, qy) = (x + dx, y + dy);
                    if qx < -M || qy < -M || qx >= CHUNK + M || qy >= CHUNK + M {
                        keep = true;
                        continue;
                    }
                    if keep && !inside(qx, qy) {
                        continue;
                    }
                    if solid_at(&mut state, cells, qx, qy) {
                        let q = ((qy + M) * W + qx + M) as usize;
                        if state[q] & SEEN == 0 {
                            state[q] |= SEEN;
                            stack.push((qx, qy));
                        }
                    } else if inside(qx, qy) {
                        let c = cells[(qy * CHUNK + qx) as usize];
                        if around.is_none() || c.is_air() {
                            around = Some(c);
                        }
                    }
                }
            }
            if keep {
                continue;
            }
            if built && piece.iter().any(|&(x, y)| self.plan.structures.glyph_at(o.x + x, o.y + y).is_some() || self.plan.sites.cell_at(o.x + x, o.y + y).is_some()) {
                continue;
            }
            // What it floats in: a liquid if it's in one, else air (plants
            // on it go too, below, where they lose their hold).
            let fill = around.filter(|c| !self.solid[c.material.0 as usize] && !self.plant[c.material.0 as usize]).unwrap_or(Cell::AIR);
            for &(x, y) in &piece {
                if inside(x, y) {
                    cells[(y * CHUNK + x) as usize] = fill;
                }
            }
        }
    }

    /// Healroot: now and then a sprig on a cave floor (on bare ground, deep
    /// enough to be dark): `HERB`'s columns of leaves, tallest in the
    /// middle, red berries on top (sometimes shorter), each column standing
    /// on the ground (a plant needs what's under it: down to it where the
    /// floor dips), wherever it fits. Picked, it grows back (`heal_chunk`).
    fn herbs(&self, pos: ChunkPos, cells: &mut [Cell], spawns: &[(CellPos, Spawn)]) {
        let i = &self.ids;
        let o = pos.origin();
        let tall = HERB.len() as i32;
        let half = HERB[0].len() as i32 / 2;
        let at = |cells: &[Cell], lx: i32, ly: i32| cells[(ly * CHUNK + lx) as usize];
        let ground = |c: Cell| !c.is_air() && self.solid[c.material.0 as usize] && !self.plant[c.material.0 as usize];
        let built = self.plan.structures.pieces_in(pos.x, pos.y).next().is_some() || self.plan.sites.has_in_chunk(pos.x, pos.y);
        for lx in half..CHUNK - half {
            let x = o.x + lx;
            let surface = self.surface_at(x);
            for ly in HERB_DIP + 1..CHUNK - tall {
                let y = o.y + ly;
                let h = hash(&[self.plan.seed, 0x4E5B, x as u64, y as u64]);
                if surface - y < HERB_DEPTH || !h.is_multiple_of(HERB_ONE_IN) || !at(cells, lx, ly).is_air() || !ground(at(cells, lx, ly - 1)) {
                    continue;
                }
                if built && (self.plan.structures.glyph_at(x, y).is_some() || self.plan.sites.cell_at(x, y).is_some()) {
                    continue;
                }
                // (Not where something stands: a chest, a camp's cart.)
                if spawns.iter().any(|(feet, _)| (feet.x - x).abs() < HERB_CLEAR.0 && (y - feet.y) > -HERB_CLEAR.1 && (y - feet.y) < HERB_CLEAR.1) {
                    continue;
                }
                // (A short one leaves out a few rows of leaves.)
                let short = (h >> 20) & 1 == 1;
                let rows: Vec<&[u8]> = HERB.iter().enumerate().filter(|&(r, _)| !(short && (5..8).contains(&r))).map(|(_, row)| row.as_bytes()).collect();
                // Each column: how far down to the ground under it (none
                // within reach: no sprig), and all of it in the open.
                let mut dips = [0i32; 8];
                let fits = (0..=2 * half).all(|c| {
                    let cx = lx - half + c;
                    let Some(dip) = (0..=HERB_DIP).find(|&d| ground(at(cells, cx, ly - 1 - d))) else { return false };
                    dips[c as usize] = dip;
                    let height = rows.iter().filter(|row| row[c as usize] != b'.').count() as i32;
                    (-dip..height).all(|k| at(cells, cx, ly + k).is_air())
                });
                if !fits {
                    continue;
                }
                for c in 0..=2 * half {
                    let cx = lx - half + c;
                    // (Bottom up: the leaves under it where the floor dips, then its rows.)
                    let column: Vec<u8> = rows.iter().rev().map(|row| row[c as usize]).filter(|&ch| ch != b'.').collect();
                    for k in -dips[c as usize]..column.len() as i32 {
                        let ch = if k < 0 { if k % 2 == 0 { b'L' } else { b'l' } } else { column[k as usize] };
                        let shade = match ch {
                            b's' => 22,
                            b'L' => 58,
                            b'l' => 118,
                            b'R' => 198,
                            _ => 238,
                        };
                        cells[((ly + k) * CHUNK + cx) as usize] = Cell::new(i.healroot, shade);
                    }
                }
            }
        }
    }

    /// A great hall's roof (its upper half), studded with glowworms: faint
    /// blue-green points like a sky of stars over the lake, now and then a
    /// thread of their silk hanging, beaded with light, brightest at its
    /// drop. (Rock open to the hall under it; the vault's air only.)
    fn glowworms(&self, pos: ChunkPos, cells: &mut [Cell]) {
        let i = &self.ids;
        let o = pos.origin();
        let (mx, my) = ((o.x + CHUNK / 2) as f32, (o.y + CHUNK / 2) as f32);
        // (The nearest, should two reach this far.)
        let Some(hall) = self.plan.caves.halls.iter().filter(|h| (mx - h.x).abs() < h.rx * 1.3 + CHUNK as f32 && my > h.y - CHUNK as f32 && my < h.y + h.ry * 1.3 + CHUNK as f32).min_by(|a, b| (mx - a.x).abs().total_cmp(&(mx - b.x).abs())) else { return };
        // (Read from the chunk as it was, written as it's dressed.)
        let before: Vec<MaterialId> = cells.iter().map(|c| c.material).collect();
        let at = |lx: i32, ly: i32| if (0..CHUNK).contains(&lx) && (0..CHUNK).contains(&ly) { before[(ly * CHUNK + lx) as usize] } else { self.material_at(o.x + lx, o.y + ly) };
        // (A hall in the toxic caves is lined with their crust: worms in it too.)
        let rock = |m: MaterialId| m == i.stone || m == i.slate || m == i.basalt || m == i.obsidian || m == i.toxic_crust;
        let seed = self.plan.seed;
        for lx in 0..CHUNK {
            let x = o.x + lx;
            for ly in 0..CHUNK {
                let y = o.y + ly;
                if (y as f32) < hall.y + hall.ry * 0.15 || at(lx, ly) != i.air || !rock(at(lx, ly + 1)) {
                    continue;
                }
                // (The roof over this open cell: a worm in it now and then,
                // and now and then its silk hanging from it.)
                let h = hash(&[seed, 0x610E, x as u64, y as u64]);
                if ly + 1 < CHUNK && h.is_multiple_of(GLOWWORM_ONE_IN) {
                    cells[((ly + 1) * CHUNK + lx) as usize] = Cell::new(i.glowworm, 128 + (h >> 8) as u8 % 128);
                }
                if (h >> 16).is_multiple_of(SILK_ONE_IN) {
                    let long = 2 + (h >> 24) as i32 % 7;
                    for k in 0..long {
                        if ly - k < 0 || at(lx, ly - k) != i.air {
                            break;
                        }
                        cells[((ly - k) * CHUNK + lx) as usize] = Cell::new(i.glowworm_silk, if k + 1 == long { 255 } else { 40 + (k * 30) as u8 });
                    }
                }
            }
        }
    }

    /// The flooded caverns' beds (and the great halls' lakes'): glowkelp
    /// standing up off the rock in strands, darker at the root, glowing at
    /// the tip, as high as the water lets it; now and then a cluster of
    /// bladder pods on a flat of the rock.
    fn lakebed(&self, pos: ChunkPos, cells: &mut [Cell]) {
        let i = &self.ids;
        let o = pos.origin();
        let plan = &*self.plan;
        if plan.rock_band(o.x + CHUNK / 2, o.y + CHUNK / 2) != Band::Caverns || o.y > plan.water_table(o.x) {
            return;
        }
        let before: Vec<MaterialId> = cells.iter().map(|c| c.material).collect();
        let at = |lx: i32, ly: i32| if (0..CHUNK).contains(&lx) && (0..CHUNK).contains(&ly) { before[(ly * CHUNK + lx) as usize] } else { self.material_at(o.x + lx, o.y + ly) };
        let rock = |m: MaterialId| m == i.stone || m == i.slate || m == i.basalt || m == i.obsidian || m == i.dirt;
        let seed = plan.seed;
        for lx in 0..CHUNK {
            for ly in 0..CHUNK {
                if at(lx, ly) != i.water || !rock(at(lx, ly - 1)) {
                    continue;
                }
                let (x, y) = (o.x + lx, o.y + ly);
                let h = hash(&[seed, 0x4E19, x as u64, y as u64]);
                if h.is_multiple_of(KELP_ONE_IN) {
                    // A strand, up through the water only (stopping short of
                    // its top), shaded root to tip.
                    let tall = KELP_TALL.0 + (h >> 8) as i32 % (KELP_TALL.1 - KELP_TALL.0);
                    let room = (0..tall + 3).take_while(|&k| at(lx, ly + k) == i.water).count() as i32 - 3;
                    let tall = tall.min(room);
                    for k in 0..tall.max(0) {
                        if ly + k < CHUNK {
                            cells[((ly + k) * CHUNK + lx) as usize] = Cell::new(i.glowkelp, (k * 255 / tall.max(1)).min(255) as u8);
                        }
                    }
                } else if (h >> 20).is_multiple_of(POD_ONE_IN) && lx + 1 < CHUNK && ly + 1 < CHUNK && rock(at(lx + 1, ly - 1)) && at(lx + 1, ly) == i.water && at(lx, ly + 1) == i.water && at(lx + 1, ly + 1) == i.water {
                    // A cluster of pods: two by two, on a flat of the rock.
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        cells[((ly + dy) * CHUNK + lx + dx) as usize] = Cell::new(i.bladder_pod, ((h >> (dx * 4 + dy * 8)) & 0xFF) as u8);
                    }
                }
            }
        }
    }

    /// The underground biomes dress the rock where it meets open space:
    /// fungal soil and glowing sprouts in the fungal hollows, crystal studs
    /// in the crystal caves, a glowing crust in the toxic grottos.
    fn dress(&self, pos: ChunkPos, cells: &mut [Cell], rng: &mut Rng) {
        let i = &self.ids;
        let o = pos.origin();
        let areas: Vec<&caves::Area> = self
            .plan
            .caves
            .areas
            .iter()
            .filter(|a| {
                let (cx, cy) = ((o.x + CHUNK / 2) as f32, (o.y + CHUNK / 2) as f32);
                ((cx - a.x).abs() - CHUNK as f32) < a.rx && ((cy - a.y).abs() - CHUNK as f32) < a.ry
            })
            .collect();
        if areas.is_empty() {
            return;
        }
        let built = self.plan.structures.pieces_in(pos.x, pos.y).next().is_some() || self.plan.sites.has_in_chunk(pos.x, pos.y);
        // The chunk as generated, with a margin of three cells from the
        // chunks around (asked once each; the widest `near_open` below).
        const M: i32 = 3;
        const W: i32 = CHUNK + 2 * M;
        let mut before = vec![MaterialId::AIR; (W * W) as usize];
        for y in -M..CHUNK + M {
            for x in -M..CHUNK + M {
                before[((y + M) * W + x + M) as usize] = if (0..CHUNK).contains(&x) && (0..CHUNK).contains(&y) {
                    cells[(y * CHUNK + x) as usize].material
                } else {
                    self.material_at(o.x + x, o.y + y)
                };
            }
        }
        let at = |x: i32, y: i32| before[((y + M) * W + x + M) as usize];
        let open = |m: MaterialId| m == i.air || m == i.water || m == i.acid || m == i.lava;
        let rock = |m: MaterialId| m == i.stone || m == i.slate || m == i.dirt || m == i.basalt;
        let near_open = |x: i32, y: i32, r: i32| (-r..=r).any(|dy| (-r..=r).any(|dx| open(at(x + dx, y + dy))));
        let set = |cells: &mut [Cell], lx: i32, ly: i32, m: MaterialId, shade: u8| {
            cells[(ly * CHUNK + lx) as usize] = Cell { heat: self.heat[m.0 as usize], ..Cell::new(m, shade) };
        };
        for ly in 0..CHUNK {
            for lx in 0..CHUNK {
                let (x, y) = (o.x + lx, o.y + ly);
                let Some(zone) = areas.iter().find(|a| a.contains(x as f32, y as f32)).map(|a| a.zone) else { continue };
                if built && (self.plan.structures.glyph_at(x, y).is_some() || self.plan.sites.cell_at(x, y).is_some()) {
                    continue;
                }
                let m = at(lx, ly);
                let h = hash(&[self.plan.seed, 0xD7E5, x as u64, y as u64]);
                match zone {
                    caves::Zone::Fungal => {
                        if rock(m) && near_open(lx, ly, 3) {
                            set(cells, lx, ly, i.fungal_soil, rng.next_u8());
                        } else if m == i.air && rock(at(lx, ly + 1)) && h.is_multiple_of(11) {
                            // A vine hanging from the ceiling, brighter toward its tip.
                            let long = 6 + (h >> 8) as i32 % 24;
                            for k in 0..long {
                                if ly - k < 0 || at(lx, ly - k) != i.air {
                                    break;
                                }
                                set(cells, lx, ly - k, i.glow_vine, (k * 255 / long).min(255) as u8);
                            }
                        } else if m == i.air && ly > 0 && rock(at(lx, ly - 1)) && h.is_multiple_of(8) {
                            // A sprout: a stem of a few cells, a glowing tip.
                            let tall = 2 + (h >> 8) as i32 % 4;
                            for k in 0..=tall {
                                if ly + k >= CHUNK || at(lx, ly + k) != i.air {
                                    break;
                                }
                                set(cells, lx, ly + k, i.glowcap, if k == tall { 230 } else { 40 + (h >> 16) as u8 % 60 });
                            }
                        }
                    }
                    caves::Zone::Crystal => {
                        // Organic diagonal druzy crystal veins studding cave walls
                        // (faceted shade: bright crystalline edge facing open air,
                        // smoky mineral core deeper into the rock).
                        if rock(m) && near_open(lx, ly, 2) {
                            let diag = (x + y).div_euclid(4) as u64;
                            let cross = (x - y).div_euclid(5) as u64;
                            if hash(&[self.plan.seed, 0xC7A1, diag, cross]).is_multiple_of(5) {
                                let exposed = near_open(lx, ly, 1);
                                let facet = if exposed {
                                    170 + (hash(&[self.plan.seed, 0xC7A2, x as u64, y as u64]) % 78) as u8
                                } else {
                                    58 + (hash(&[self.plan.seed, 0xC7A2, x as u64, y as u64]) % 72) as u8
                                };
                                set(cells, lx, ly, i.crystal, facet);
                            }
                        }
                    }
                    caves::Zone::Toxic => {
                        // (Anything touching the acid is crust, ore and gravel
                        // too: acid eats what isn't, so a pool with one ore in
                        // its lining would eat its way out into the rock.)
                        let touches_acid = || (-1..=1).any(|dy| (-1..=1).any(|dx| at(lx + dx, ly + dy) == i.acid));
                        if (rock(m) && near_open(lx, ly, 2)) || (!open(m) && m != i.toxic_crust && touches_acid()) {
                            set(cells, lx, ly, i.toxic_crust, rng.next_u8());
                        }
                    }
                }
            }
        }
    }

    /// A structure's chests and guards whose feet are in this chunk.
    fn structure_spawns(&self, pos: ChunkPos) -> Vec<(CellPos, Spawn)> {
        let o = pos.origin();
        let inside = |(x, y): &(i32, i32)| (o.x..o.x + CHUNK).contains(x) && (o.y..o.y + CHUNK).contains(y);
        let mut out = Vec::new();
        // (What the structures put besides their glyphs': the village's.)
        for s in &self.plan.structures.list {
            out.extend(s.spawns.iter().filter(|(x, y, _)| inside(&(*x, *y))).map(|&(x, y, what)| (CellPos::new(x, y), what)));
        }
        // Dark-fantasy cell-accurate sites' spawns (NPCs, stations, chests, candles, guards).
        for s in self.plan.sites.in_chunk(pos.x, pos.y) {
            out.extend(s.spawns.iter().filter(|(x, y, _)| inside(&(*x, *y))).map(|&(x, y, what)| (CellPos::new(x, y), what)));
        }
        for (s, piece) in self.plan.structures.pieces_in(pos.x, pos.y) {
            // The dead keep crypts; fallen knights and skeleton archers keep
            // mountain castles.
            // (A chest's glyph is its bottom-left block of four, two by
            // two: its feet are a block in, its middle.)
            for (x, y) in piece.blocks_of(Glyph::Chest).map(|(x, y)| (x + BLOCK, y)).filter(inside) {
                out.push((CellPos::new(x, y), Spawn::Chest));
            }
            for (x, y) in piece.blocks_of(Glyph::Spawn).map(|(x, y)| (x + BLOCK / 2, y)).filter(inside) {
                let h = (x as i64 * 73_856_093 ^ y as i64 * 19_349_663).rem_euclid(5);
                let who = match s.kind {
                    StructureKind::Crypt => if h == 0 { "necromancer" } else { "skeleton" },
                    StructureKind::Castle => match h {
                        0 => "skeleton_mage",
                        1 | 2 => "skeleton_archer",
                        _ => "armored_skeleton",
                    },
                    _ => "skeleton",
                };
                out.push((CellPos::new(x, y), Spawn::Creature(who)));
            }
            // Candles: lit, on the floor of their block, its middle.
            for (x, y) in piece.blocks_of(Glyph::Candle).map(|(x, y)| (x + BLOCK / 2, y)).filter(inside) {
                out.push((CellPos::new(x, y), Spawn::Prop("candle")));
            }
            // A crypt's heart is kept by a Fallen Templar; a mountain castle's
            // keep by a Dread Knight.
            for (x, y) in piece.blocks_of(Glyph::Boss).filter(inside) {
                let boss = if s.kind == StructureKind::Castle { "dread_knight" } else { "fallen_templar" };
                out.push((CellPos::new(x + 3, y), Spawn::Creature(boss)));
            }
        }
        out
    }

    /// Ore or a gem at a cell of rock, if there is one (minerals.rs).
    fn mineral(&self, x: i32, y: i32, band: Band) -> Option<MaterialId> {
        let (xf, yf) = (x as f64, y as f64);
        for g in self.gems.iter().filter(|g| g.band == band) {
            let n = self.seam(xf, |xf| self.minerals.get([xf / minerals::GEM_SCALE, yf / minerals::GEM_SCALE, g.salt]));
            if n > minerals::GEM_THRESHOLD
                && self.seam(xf, |xf| self.minerals.get([xf / minerals::GEM_ZONE_SCALE, yf / minerals::GEM_ZONE_SCALE, g.salt + 0.5])) > minerals::GEM_ZONE
                && self.open_near(x, y, minerals::GEM_REACH)
            {
                return Some(g.material);
            }
        }
        // (Whether a cave is near is asked at most once, and only when it
        // could matter.)
        let mut exposed = None;
        for o in &self.ores {
            let Some(threshold) = o.threshold_at(y) else { continue };
            let n = self.seam(xf, |xf| self.minerals.get([xf / o.scale.0, yf / o.scale.1, o.salt]));
            if n > threshold || (n > threshold - minerals::EXPOSED_BONUS && *exposed.get_or_insert_with(|| self.open_near(x, y, minerals::EXPOSED_REACH))) {
                return Some(o.material);
            }
        }
        None
    }

    /// Is there open space (a cave, a chasm, the surface) `r` cells away, in
    /// any of the four directions? As generated, from the plan alone.
    fn open_near(&self, x: i32, y: i32, r: i32) -> bool {
        [(r, 0), (-r, 0), (0, r), (0, -r)].into_iter().any(|(dx, dy)| {
            let (nx, ny) = (x + dx, y + dy);
            let depth = self.plan.surface_at(nx) - ny;
            let band = self.plan.rock_band(nx, ny);
            depth <= 0 || (band != Band::Underworld && (self.plan.chasm_at(nx, ny) || self.cavity(nx, ny, depth, band).is_some()))
        })
    }

    /// A chest in a cave pocket (DESIGN §3.2): some chunks (more the
    /// deeper) get one on the first cave floor found, with room for it (air
    /// on solid ground, inside the chunk). Its feet.
    fn cave_chest(&self, pos: ChunkPos, cells: &[Cell], rng: &mut Rng) -> Option<CellPos> {
        let (w, h) = CHEST_SIZE;
        let origin = pos.origin();
        // (Most chunks have no cave with room for one: these are tries. A
        // chest is a big share of a chunk (it must fit inside it), so these
        // are tuned by measuring, for chests per world, not per chunk.)
        let chance = match self.plan.band_at(origin.y + CHUNK / 2) {
            Band::Underground => 49,
            Band::Caverns => 73,
            Band::Deep => 97,
            _ => return None,
        };
        if !rng.chance(chance) {
            return None;
        }
        // Every spot (columns 6 apart, any height), from a random start: the
        // first cave floor.
        let spots: Vec<(i32, i32)> = (0..=(CHUNK - w) / 6).flat_map(|i| (1..=CHUNK - h).map(move |ly| (i * 6, ly))).collect();
        let start = rng.next_u32() as usize % spots.len();
        let at = |lx: i32, ly: i32| cells[(ly * CHUNK + lx) as usize];
        let (lx, ly) = (0..spots.len()).map(|k| spots[(start + k) % spots.len()]).find(|&(lx, ly)| {
            let open = (0..h).all(|dy| (0..w).all(|dx| at(lx + dx, ly + dy).is_air()));
            // Standing on rock (most of it: caves aren't flat), not over water
            // or lava.
            let floor = (0..w)
                .filter(|&dx| {
                    let c = at(lx + dx, ly - 1);
                    !c.is_air() && c.material != self.ids.water && c.material != self.ids.lava
                })
                .count();
            open && floor >= (w * 3 / 4) as usize
        })?;
        Some(CellPos::new(origin.x + lx + w / 2, origin.y + ly))
    }

    /// Is there a cave floor at (`lx`, `ly`) (chunk cells) `w` wide with `h`
    /// of air over it: most of it on rock, not over a liquid?
    fn floor_at(&self, cells: &[Cell], lx: i32, ly: i32, w: i32, h: i32) -> bool {
        let at = |lx: i32, ly: i32| cells[(ly * CHUNK + lx) as usize];
        let open = (0..h).all(|dy| (0..w).all(|dx| at(lx + dx, ly + dy).is_air()));
        let floor = (0..w)
            .filter(|&dx| {
                let c = at(lx + dx, ly - 1);
                !c.is_air() && c.material != self.ids.water && c.material != self.ids.lava && c.material != self.ids.acid && c.material != self.ids.oil
            })
            .count();
        open && floor >= (w * 7 / 10).max(1) as usize
    }

    /// A cave floor `w` wide with `h` of air over it, somewhere in the
    /// chunk (columns 3 apart, from a random start): its left foot.
    fn floor_spot(&self, cells: &[Cell], w: i32, h: i32, rng: &mut Rng) -> Option<(i32, i32)> {
        let spots: Vec<(i32, i32)> = (0..=(CHUNK - w) / 3).flat_map(|i| (1..=CHUNK - h).map(move |ly| (i * 3, ly))).collect();
        if spots.is_empty() {
            return None;
        }
        let start = rng.next_u32() as usize % spots.len();
        (0..spots.len()).map(|k| spots[(start + k) % spots.len()]).find(|&(lx, ly)| self.floor_at(cells, lx, ly, w, h))
    }

    /// A boulder trap, if the world has one at this spot of its grid
    /// (`TRAP_GRID`, a few spots in `TRAP_CHANCE`/256, underground): a
    /// stretch of tunnel floor `TRAP_WIDE` long, `TRAP_UNDER` to 23 more
    /// high (room to walk), with rock over it: a round boulder (radius
    /// `TRAP_R`) sits in a niche cut into the ceiling, a cell clear of any
    /// rock all round, held by a rope from rock at the niche's top. Judged on the
    /// plan's ground (`material_at`), so it's the same from whichever chunk
    /// it's asked, and spans chunks.
    fn trap_at(&self, gx: i32, gy: i32) -> Option<Trap> {
        let (ax, ay) = (gx * TRAP_GRID, gy * TRAP_GRID);
        let chance = match self.plan.band_at(ay) {
            Band::Underground => TRAP_CHANCE,
            Band::Caverns | Band::Deep => TRAP_CHANCE * 3 / 2,
            _ => return None,
        };
        let h = hash(&[self.plan.seed, 0x7A9, gx as u64, gy as u64]);
        if (h & 0xFF) as u32 >= chance {
            return None;
        }
        let i = &self.ids;
        let open = |x: i32, y: i32| self.material_at(x, y) == i.air;
        let rock = |m: MaterialId| m == i.stone || m == i.slate || m == i.dirt || m == i.basalt;
        // The floor under the spot (within a grid's height below), and the
        // ceiling over it.
        let cx = ax + ((h >> 8) % TRAP_GRID as u64) as i32;
        let start = ay + ((h >> 16) % TRAP_GRID as u64) as i32;
        if !open(cx, start) {
            return None;
        }
        let ly = (1..TRAP_GRID).map(|d| start - d).find(|&y| !open(cx, y))? + 1;
        let cy = (ly + 1..ly + TRAP_UNDER + 24).find(|&y| !open(cx, y))?;
        if cy - ly < TRAP_UNDER || !rock(self.material_at(cx, cy)) {
            return None;
        }
        let half = TRAP_WIDE / 2;
        let floor = (cx - half..cx + half).filter(|&x| rock(self.material_at(x, ly - 1))).count() as i32;
        if floor < TRAP_WIDE * 6 / 10 {
            return None;
        }
        // Walking room near it (a player's height over bumps of 5), and rock
        // for the rope to hang from (the niche is cut round the boulder).
        let walk = (ly + 5..ly + 32).step_by(3).all(|y| (cx - 14..=cx + 14).step_by(5).all(|x| open(x, y)));
        let by = cy + TRAP_R;
        let anchor = rock(self.material_at(cx, by + TRAP_R + 3));
        (walk && anchor).then_some(Trap { cx, ly, by, plate: (h >> 24) & 1 == 1 })
    }

    /// The boulder traps over `pos`, written into its cells (where they're
    /// open: what the chunk put there first stays).
    fn boulder_traps(&self, pos: ChunkPos, cells: &mut [Cell]) {
        let o = pos.origin();
        let i = &self.ids;
        let reach = TRAP_WIDE / 2 + TRAP_GRID;
        let (gx0, gx1) = ((o.x - reach).div_euclid(TRAP_GRID), (o.x + CHUNK + reach).div_euclid(TRAP_GRID));
        let (gy0, gy1) = ((o.y - 120).div_euclid(TRAP_GRID), (o.y + CHUNK + TRAP_GRID).div_euclid(TRAP_GRID));
        for gy in gy0..=gy1 {
            for gx in gx0..=gx1 {
                let Some(t) = self.trap_at(gx, gy) else { continue };
                // Lined: what was loose round the niche (sand, coal, gravel)
                // is stone, or it'd pour out past the boulder.
                for y in t.by - TRAP_R - 4..=t.by + TRAP_R + 4 {
                    for x in t.cx - TRAP_R - 4..=t.cx + TRAP_R + 4 {
                        let (lx, ly) = (x - o.x, y - o.y);
                        let d = (x - t.cx) * (x - t.cx) + (y - t.by) * (y - t.by);
                        if (0..CHUNK).contains(&lx) && (0..CHUNK).contains(&ly) && 4 * d <= (2 * TRAP_R + 7) * (2 * TRAP_R + 7) {
                            let c = &mut cells[(ly * CHUNK + lx) as usize];
                            if self.powder[c.material.0 as usize] {
                                *c = Cell::new(i.stone, c.shade);
                            }
                        }
                    }
                }
                let mut put = |x: i32, y: i32, m: MaterialId, replace_floor: bool| {
                    let (lx, ly) = (x - o.x, y - o.y);
                    if !(0..CHUNK).contains(&lx) || !(0..CHUNK).contains(&ly) {
                        return;
                    }
                    let c = &mut cells[(ly * CHUNK + lx) as usize];
                    if c.is_air() != replace_floor {
                        let shade = (hash(&[self.plan.seed, x as u64, y as u64, 0xB0]) & 0xFF) as u8;
                        *c = Cell { heat: self.heat[m.0 as usize], ..Cell::new(m, shade) };
                    }
                };
                // The niche (a cell and a half clear of the boulder all
                // round: no rock touching it even at a corner, or it's held
                // when the rope goes), the boulder in it, the rope from the
                // niche's top.
                for y in t.by - TRAP_R - 2..=t.by + TRAP_R + 2 {
                    for x in t.cx - TRAP_R - 2..=t.cx + TRAP_R + 2 {
                        let d = (x - t.cx) * (x - t.cx) + (y - t.by) * (y - t.by);
                        if d <= TRAP_R * TRAP_R {
                            put(x, y, i.boulder, true);
                            put(x, y, i.boulder, false);
                        } else if 4 * d <= (2 * TRAP_R + 3) * (2 * TRAP_R + 3) {
                            put(x, y, i.air, true);
                        }
                    }
                }
                put(t.cx, t.by + TRAP_R + 1, i.rope, true);
                put(t.cx, t.by + TRAP_R + 1, i.rope, false);
                if t.plate {
                    for x in t.cx - 5..=t.cx + 5 {
                        put(x, t.ly - 1, i.pressure_plate, true);
                    }
                } else {
                    for x in t.cx - 9..=t.cx + 9 {
                        put(x, t.ly, i.tripwire, false);
                    }
                }
            }
        }
    }

    /// A broad floor can hold a camp. Only a powder depot deliberately
    /// groups explosives. On cramped ledges leave an occasional lone charge.
    fn mine_camp(&self, pos: ChunkPos, cells: &[Cell], rng: &mut Rng) -> Vec<(CellPos, Spawn)> {
        let origin = pos.origin();
        // (Tries, as a cave chest's: a camp needs a floor nearly the
        // chunk's width, and few chunks have one.)
        let (camp, lone) = match self.plan.band_at(origin.y + CHUNK / 2) {
            Band::Underground => (188, 54),
            Band::Caverns => (205, 63),
            Band::Deep => (154, 54),
            _ => return Vec::new(),
        };
        let feet = |lx: i32, ly: i32| CellPos::new(origin.x + lx, origin.y + ly);
        // (Footprints: each prop's size (its creature file's) and a little
        // room round it; the feet in the middle.)
        let roll = rng.next_u32() % 100;
        let (centre, height) = match roll {
            0..60 => (Spawn::Station("crate"), 23),
            60..85 => (Spawn::Station("ore_cart"), 30),
            85..97 => (Spawn::Prop("tnt_barrel"), 23),
            _ => (Spawn::Prop("mine_cart"), 23),
        };
        if rng.chance(camp)
            && let Some((lx, ly)) = self.floor_spot(cells, 39, height, rng)
        {
            let mut out = vec![(feet(lx + 20, ly), centre)];
            let side = if rng.chance(128) { 1 } else { -1 };
            // (A camp is wider than a chunk: what's beside the cart may stand
            // in the next one over, its floor read from the world's own
            // terrain there, this chunk's cells here. Feet in chunk cells,
            // so past its edges too.)
            let i = &self.ids;
            let material = |lx: i32, ly: i32| {
                if (0..CHUNK).contains(&lx) && (0..CHUNK).contains(&ly) { cells[(ly * CHUNK + lx) as usize].material } else { self.material_at(origin.x + lx, origin.y + ly) }
            };
            let floor_at = |x: i32, y: i32, w: i32, h: i32| {
                let floor = (0..w).filter(|&dx| ![i.air, i.water, i.lava, i.acid, i.oil].contains(&material(x + dx, y - 1))).count();
                // (Half of it on rock is enough: caves slope, and a prop
                // settles where it stands.)
                floor >= (w / 2).max(1) as usize && (0..h).all(|dy| (0..w).all(|dx| material(x + dx, y + dy) == i.air))
            };
            let beside = |from: i32, dir: i32, w: i32, h: i32| (0..36).map(|k| from + dir * k).find_map(|x| (0..=24).flat_map(|d| [ly + d, ly - d]).find(|&y| floor_at(x, y, w, h)).map(|y| (x, y)));
            // (Two cells clear of the cart's footprint either side.) Where a
            // prop `w` wide starts going out one way (`dir`).
            let (right, left) = (lx + 41, lx - 2);
            let out_from = |dir: i32, w: i32| if dir > 0 { right } else { left - w };
            // A loaded cart marks a powder depot. Keep the other camps
            // clear of secondary charges even if they have plenty of space.
            let mut used: Option<(i32, i32)> = None;
            for dir in [side, -side] {
                if centre != Spawn::Prop("mine_cart") {
                    break;
                }
                let Some((x, y)) = beside(out_from(dir, 13), dir, 13, 19) else { continue };
                out.push((feet(x + 7, y), Spawn::Prop("tnt_barrel")));
                let mut reach = if dir > 0 { x + 13 } else { x };
                if let Some((x, y)) = beside(if dir > 0 { x + 14 } else { x - 11 }, dir, 10, 13) {
                    out.push((feet(x + 5, y), Spawn::Prop("dynamite")));
                    reach = if dir > 0 { x + 10 } else { x };
                }
                used = Some((dir, reach));
                break;
            }
            // ...the lantern on the other, or past them if only there's room.
            let lantern = match used {
                Some((dir, reach)) => beside(out_from(-dir, 6), -dir, 6, 25).or_else(|| beside(if dir > 0 { reach + 1 } else { reach - 7 }, dir, 6, 25)),
                None => beside(out_from(-side, 6), -side, 6, 25).or_else(|| beside(out_from(side, 6), side, 6, 25)),
            };
            if let Some((x, y)) = lantern {
                out.push((feet(x + 3, y), Spawn::Prop("mine_lantern")));
            }
            return out;
        }
        // A small powder store can fit a ledge too narrow for a cart.
        // Require room under both charges so a pair reads as one cache.
        if roll >= 97 && rng.chance(lone)
            && let Some((x, y)) = self.floor_spot(cells, 28, 21, rng)
            && self.floor_at(cells, x, y, 13, 19)
            && self.floor_at(cells, x + 17, y, 10, 13)
        {
            return vec![(feet(x + 6, y), Spawn::Prop("tnt_barrel")), (feet(x + 22, y), Spawn::Prop("dynamite"))];
        }
        if rng.chance(lone / 4)
            && let Some((lx, ly)) = self.floor_spot(cells, 18, 21, rng)
        {
            let what = if rng.chance(128) { "tnt_barrel" } else { "dynamite" };
            return vec![(feet(lx + 9, ly), Spawn::Prop(what))];
        }
        Vec::new()
    }

    /// The bedrock of a band: stone, then slate in the deep (with obsidian
    /// seams), basalt in the underworld; borders dither over ~150 cells
    /// (the caverns' over a few hundred more, along their wandering floor:
    /// tongues of slate up into the stone and of stone down).
    fn rock(&self, x: i32, y: i32, band: Band) -> MaterialId {
        let i = &self.ids;
        let (xf, yf) = (x as f64, y as f64);
        let deep_lo = self.plan.band_span(Band::Deep).0;
        let jitter = (self.seam(xf, |xf| self.strata.get([xf / 45.0, yf / 45.0])) * 90.0) as i32;
        if band == Band::Underworld || y + jitter < deep_lo {
            return i.basalt;
        }
        let floor = if self.plan.near_floor(y, 600) { self.plan.caverns_floor(x) } else { self.plan.band_span(Band::Caverns).0 };
        let tongues = if (y - floor).abs() < 600 { (self.seam(xf, |xf| self.strata.get([xf / 260.0, yf / 140.0 + 31.0])) * 260.0) as i32 } else { 0 };
        if y + jitter + tongues < floor {
            if self.seam(xf, |xf| self.strata.get([xf / 105.0, yf / 105.0])) > 0.5 {
                return i.obsidian;
            }
            return i.slate;
        }
        i.stone
    }

    /// Open space underground, and what fills it: the planned chambers and
    /// tunnels (`caves.rs`), and in the caverns and the deep, huge chambers
    /// (with stalactites and pillars, flooded below the water table).
    fn cavity(&self, x: i32, y: i32, depth: i32, band: Band) -> Option<MaterialId> {
        let i = &self.ids;
        let plan = &*self.plan;
        // Every flooded basin has a floor: a slab of rock along the caverns'
        // floor that no cave crosses (the deep under it is dry; water over
        // air would pour down it, and keep the whole lake moving), and rock
        // between flooded caves and a chasm's walls.
        if plan.near_floor(y, SEAL) && (y - plan.caverns_floor(x)).abs() <= SEAL {
            // (An acid pool's acid-proof lining stays itself, and its acid
            // there is lining too: acid on bare rock would eat through.)
            return match plan.caves.at(x, y) {
                Some(caves::Open::Lining | caves::Open::Pool(caves::Pool::Acid)) => Some(i.toxic_crust),
                _ => None,
            };
        }
        // (And a dam of rock between two stretches of the water table: no
        // water beside the other's air, or over its level.)
        if band == Band::Caverns && plan.dam_at(x, y) {
            return None;
        }
        let flooded = band == Band::Caverns && y < plan.water_table(x);
        if flooded && (-CHASM_LINING..=CHASM_LINING).step_by(4).any(|dx| plan.chasm_at(x + dx, y)) {
            return None;
        }
        if let Some(open) = plan.caves.at(x, y) {
            // One water table for every cave in the caverns: where the
            // tunnels meet the flooded chambers, the water's already level.
            let air = if flooded { i.water } else { i.air };
            match open {
                caves::Open::Air => return Some(air),
                caves::Open::Pool(caves::Pool::Water) => return Some(if plan.climate.ambient(x, y) <= 0 { i.ice } else { i.water }),
                caves::Open::Pool(caves::Pool::Oil) => return Some(i.oil),
                caves::Open::Pool(caves::Pool::Lava) => return Some(i.lava),
                caves::Open::Pool(caves::Pool::Acid) => return Some(i.acid),
                caves::Open::Lining => return Some(i.toxic_crust),
                // (A nugget: copper mostly, iron now and then, an amethyst.)
                caves::Open::Loose { ore: true, .. } => {
                    let roll = platypus_sim::rng::hash(&[0x9067, (x / 3) as u64, (y / 3) as u64]) % 100;
                    return Some(if roll < 75 { i.copper_ore } else if roll < 90 { i.iron_ore } else { i.amethyst });
                }
                caves::Open::Loose { what: caves::Loose::Sand, .. } => return Some(i.loose_sand),
                caves::Open::Loose { what: caves::Loose::Gravel, .. } => return Some(i.loose_gravel),
                caves::Open::Gas => return Some(i.firedamp),
                caves::Open::Seam => return Some(i.coal_seam),
                caves::Open::Grown { what, root, inside } => {
                    if self.rooted(root) {
                        return match what {
                            caves::Growth::Crystal(_) => Some(i.crystal),
                            caves::Growth::CrystalCollar => Some(if hash(&[plan.seed, 0xC012, (x >> 1) as u64, (y >> 1) as u64]).is_multiple_of(3) { i.slate } else { i.basalt }),
                            caves::Growth::Shelf => Some(i.fungus_shelf),
                            caves::Growth::Ledge => None,
                        };
                    }
                    // (Its wall is gone: no growth.)
                    if inside {
                        return Some(air);
                    }
                }
            }
        }
        self.cavern(x, y, depth, band)
    }

    /// Is this cell rock once every cave is carved? (Where something grown
    /// from a wall is rooted.)
    fn rooted(&self, (x, y): (i32, i32)) -> bool {
        let plan = &*self.plan;
        let depth = plan.surface_at(x) - y;
        depth > 0
            && !matches!(plan.caves.at(x, y), Some(caves::Open::Air | caves::Open::Pool(_) | caves::Open::Gas))
            && self.cavern(x, y, depth, plan.rock_band(x, y)).is_none()
    }

    /// A second, independent system of vertical joints and broad collapses.
    /// It runs behind intact foreground rock too, so a tunnel can intersect
    /// a fault. The first few body lengths below ground always stay sealed.
    fn rear_fissure(&self, x: i32, y: i32, depth: i32, band: Band) -> bool {
        if depth <= 180 { return false; }
        let (basin, crack) = match band {
            Band::Caverns => (0.86, 0.91),
            Band::Deep => (0.61, 0.72),
            // The entire lava vault is one room. Its pillars live in
            // the distant scenery, behind the islands of playable basalt.
            Band::Underworld => return true,
            _ => (0.65, 0.77),
        };
        let shallow = 0.38 * ((1040 - depth) as f64 / 860.0).clamp(0.0, 1.0);
        let lip = 1.1 * ((242 - depth) as f64 / 62.0).clamp(0.0, 1.0);
        let y = y as f64;
        let field = |sx: f64, sy: f64, shear: f64, salt: f64| {
            self.seam(x as f64, |x| self.fissures.get([(x + shear * y) / sx + salt, y / sy + salt * 0.5]))
        };
        let region = field(650.0, 530.0, 0.0, 5.5);
        let hollow = field(315.0, 215.0, -0.14, 41.5) + 0.35 * region - basin;
        let cleft = field(94.0, 337.0, 0.18, 87.5) + 0.45 * region - crack;
        let edge = hollow.max(cleft) - shallow - lip;
        if edge.abs() > 0.25 { return edge > 0.0; }
        edge + 0.065 * field(54.0, 41.0, -0.2, 11.0) + 0.018 * field(11.0, 13.0, 0.0, 93.0) > 0.0
    }

    /// The same continuous mass that carves the foreground, before
    /// stalactites. Higher values are farther inside the chamber.
    fn cavern_field(&self, x: i32, y: i32, depth: i32, band: Band) -> f64 {
        if !matches!(band, Band::Caverns | Band::Deep) || depth <= 200 {
            return 0.0;
        }
        let plan = &*self.plan;
        let (lo, top) = plan.band_span(Band::Caverns);
        let span = SEAL_FADE * (top - lo) as f64;
        let floor = if plan.near_floor(y, span as i32 + 8) { plan.caverns_floor(x) } else { lo };
        let yf = y as f64;
        let fade = if band == Band::Caverns {
            ((top as f64 - yf) / 450.0).min((yf - (floor + SEAL) as f64) / span).clamp(0.0, 1.0)
        } else {
            (((floor - SEAL) as f64 - yf) / span).clamp(0.0, 1.0)
        };
        if fade <= 0.0 {
            return 0.0;
        }
        let xf = x as f64;
        let plain = self.seam(xf, |xf| self.caverns.get([xf / 1.6, yf]));
        let table = plan.water_table(x) as f64;
        let great = GREAT_CHAMBER.0 * self.grand;
        let wet = if band == Band::Caverns { ((table + GREAT_CHAMBER.2 - yf) / (2.0 * GREAT_CHAMBER.2)).clamp(0.0, 1.0) } else { 0.0 };
        let big = if wet > 0.0 { (self.seam(xf, |xf| self.great.get([xf / (1.6 * great) + 5_000.0, yf / great + 7_000.0])) - GREAT_CHAMBER.1) * wet } else { -1.0 };
        plain.max(big) * fade
    }

    fn cavern(&self, x: i32, y: i32, depth: i32, band: Band) -> Option<MaterialId> {
        let i = &self.ids;
        let plan = &*self.plan;
        if !matches!(band, Band::Caverns | Band::Deep) {
            return None;
        }
        let (xf, yf) = (x as f64, y as f64);
        // Kept away from lake and ocean beds.
        let under_water = plan.water_at(x).is_some();
        if depth < if under_water { 180 } else { 90 } {
            return None;
        }
        // Chambers, wider than tall, with stalactites: each column of a
        // chamber hangs one as long as a smooth noise across the columns
        // says (so they taper to points), rock wherever the ceiling is
        // within that of it. Hanging from the real ceiling, they never
        // float, and floors stay clear. (Fading in over the band's top 450
        // cells.)
        // (And closing toward the caverns' floor, opening again under it:
        // the slab of rock between them stays whole, so the flooded
        // chambers above have bottoms.)
        let (lo, top) = plan.band_span(Band::Caverns);
        let span = SEAL_FADE * (top - lo) as f64;
        let floor = if plan.near_floor(y, span as i32 + 8) { plan.caverns_floor(x) } else { lo };
        let fade = |y: f64| {
            if band == Band::Caverns {
                ((top as f64 - y) / 450.0).min((y - (floor + SEAL) as f64) / span).clamp(0.0, 1.0)
            } else {
                (((floor - SEAL) as f64 - y) / span).clamp(0.0, 1.0)
            }
        };
        // (Under the water table, now and then a great flooded chamber:
        // the same noise, `GREAT_CHAMBER` times as big and rarer, fading
        // out a little over the table, so most hold a lake to their roof
        // and some an air pocket over it.)
        let table = plan.water_table(x) as f64;
        let great = GREAT_CHAMBER.0 * self.grand;
        let base = |y: f64| {
            let plain = self.seam(xf, |xf| self.caverns.get([xf / 1.6, y]));
            let wet = if band == Band::Caverns { ((table + GREAT_CHAMBER.2 - y) / (2.0 * GREAT_CHAMBER.2)).clamp(0.0, 1.0) } else { 0.0 };
            let big = if wet > 0.0 { (self.seam(xf, |xf| self.great.get([xf / (1.6 * great) + 5_000.0, y / great + 7_000.0])) - GREAT_CHAMBER.1) * wet } else { -1.0 };
            plain.max(big) * fade(y)
        };
        if base(yf) <= CAVERN_EDGE {
            return None;
        }
        let long = ((self.seam(xf, |xf| self.drips.get([xf / 9.0, 0.3, 7.7])).abs() - 0.35) * 165.0).max(0.0);
        // How far up the ceiling is, from how fast the chamber closes going
        // up (smooth, so a stalactite has no gaps in it).
        let chamber = long < 1.0 || {
            let open = base(yf);
            let closing = (open - base(yf + 6.0)) / 6.0;
            let up = if closing > 1e-5 { (open - CAVERN_EDGE) / closing } else { f64::MAX };
            // (And nothing else carved between here and that ceiling: a
            // tunnel through it would leave the rest hanging.)
            // (And the ceiling really is there: the estimate's short where
            // the ceiling domes up, which would leave a stalactite hanging
            // under the dome.)
            up >= long || base(yf + up + 3.0) > CAVERN_EDGE || (1..=(up as i32 + 4) / 4).any(|k| plan.caves.at(x, y + k * 4).is_some())
        };
        chamber.then(|| if y < plan.water_table(x) && band == Band::Caverns { i.water } else { i.air })
    }

    /// The underworld: a lava sea under a huge vault with a ragged roof, rock
    /// islands hanging in it.
    fn underworld(&self, x: i32, y: i32) -> MaterialId {
        let i = &self.ids;
        let (xf, yf) = (x as f64, y as f64);
        let (lo, hi) = self.plan.band_span(Band::Underworld);
        let h = (hi - lo) as f64;
        // One level, so the sea is asleep on load.
        let lava = (lo as f64 + h * 0.2).floor();
        let roof = hi as f64 - h * 0.15 + self.seam(xf, |xf| self.vault.get([xf, 3.3])) * h * 0.12 - self.seam(xf, |xf| self.drips.get([xf / 13.5, yf / 75.0, 1.7])).abs() * h * 0.05;
        if yf > roof {
            return self.rock(x, y, Band::Underworld);
        }
        // Islands: blobs of basalt, crusted with obsidian near the lava.
        let island = self.seam(xf, |xf| self.vault.get([xf / 1.3, yf * 1.1 + 900.0]));
        if island > 0.3 {
            return if yf < lava + 45.0 { i.obsidian } else { i.basalt };
        }
        if yf < lava { i.lava } else { i.air }
    }
}

impl ChunkGenerator for TerrainGen {
    fn bounds(&self) -> (ChunkPos, ChunkPos) {
        let (w, h) = self.plan.preset.chunks();
        (ChunkPos::new(0, 0), ChunkPos::new(w - 1, h + self.plan.preset.space_chunks() - 1))
    }

    fn wraps(&self) -> Option<i32> {
        Some(self.plan.width)
    }

    fn climate(&self) -> Climate {
        self.plan.climate
    }

    fn village(&self) -> Option<(CellPos, CellPos)> {
        if let Some(v) = self.plan.structures.list.iter().find(|s| s.kind == StructureKind::Village) {
            let lo = v.pieces.iter().fold((i32::MAX, i32::MAX), |(x, y), p| (x.min(p.x), y.min(p.y)));
            let hi = v.pieces.iter().fold((i32::MIN, i32::MIN), |(x, y), p| (x.max(p.x + p.w * BLOCK), y.max(p.y + p.h * BLOCK)));
            return Some((CellPos::new(lo.0, lo.1), CellPos::new(hi.0 - 1, hi.1 - 1)));
        }
        let (x0, y0, x1, y1) = self.plan.sites.sanctuary_bounds()?;
        Some((CellPos::new(x0, y0), CellPos::new(x1 - 1, y1 - 1)))
    }

    fn marks(&self) -> Vec<(CellPos, String)> {
        self.plan.sites.marks()
    }

    fn landmarks(&self) -> Vec<(CellPos, String)> {
        let lairs = self.lair_of.iter().enumerate().filter_map(|(i, l)| l.map(|k| (i, k))).map(|(i, k)| {
            let c = &self.plan.caves.chambers[i];
            (CellPos::new(c.x as i32, c.y as i32), self.lairs[k as usize].name.clone())
        });
        // (Castles and crypts: the middle of their rooms.)
        let built = self.plan.structures.list.iter().filter(|s| matches!(s.kind, StructureKind::Castle | StructureKind::Crypt)).map(|s| {
            let rooms = &s.pieces[..s.rooms.min(s.pieces.len())];
            let (x0, y0, x1, y1) = rooms.iter().fold((i32::MAX, i32::MAX, i32::MIN, i32::MIN), |(x0, y0, x1, y1), p| (x0.min(p.x), y0.min(p.y), x1.max(p.x + p.w * BLOCK), y1.max(p.y + p.h * BLOCK)));
            (CellPos::new((x0 + x1) / 2, (y0 + y1) / 2), s.kind.name().to_string())
        });
        let sites = self.plan.sites.list.iter().filter(|s| s.kind.is_landmark()).map(|s| (CellPos::new(s.anchor.0, s.anchor.1), s.kind.name().to_string()));
        // (The great halls: the middle of their vaults, between the lake
        // and the roof.)
        let halls = self.plan.caves.halls.iter().map(|h| (CellPos::new(h.x as i32, (self.plan.water_table(h.x as i32) + (h.y + h.ry) as i32) / 2), "great hall".to_string()));
        let seas = self.plan.caves.seas.iter().map(|s| (CellPos::new(s.x as i32, s.table), "underground sea".to_string()));
        lairs.chain(built).chain(sites).chain(halls).chain(seas).collect()
    }

    fn zone_at(&self, x: i32, y: i32) -> Option<&'static str> {
        self.plan.caves.zone_at(self.plan.wrap(x), y).map(|z| match z {
            caves::Zone::Fungal => "fungal",
            caves::Zone::Crystal => "crystal",
            caves::Zone::Toxic => "toxic",
        })
    }

    fn in_site(&self, x: i32, y: i32) -> bool {
        let wx = self.plan.wrap(x);
        self.plan.sites.contains(wx, y)
            || self.plan.structures.list.iter().any(|s| {
                s.pieces.iter().any(|p| wx >= p.x && wx < p.x + p.w * BLOCK && y >= p.y && y < p.y + p.h * BLOCK)
            })
    }

    fn surface_hint(&self, x: i32) -> Option<i32> {
        Some(self.surface_at(x))
    }

    fn basin_at(&self, x: i32, y: i32) -> Option<(Basin, i32)> {
        let x = self.plan.wrap(x);
        let basin = self.plan.caves.basin_at(x as f32, y as f32)?;
        Some((basin, self.plan.water_table(x)))
    }

    fn shared_water(&self) -> bool {
        self.plan.shared_water
    }

    fn cavern_waterline(&self, x: i32, y: i32) -> Option<i32> {
        let x = self.plan.wrap(x);
        let table = self.plan.water_table(x);
        if self.plan.rock_band(x, y) != Band::Caverns {
            return None;
        }
        // Carry the horizon through side passages. Above the shoreline
        // keep the high vaults, but leave unrelated dry caves alone.
        (y <= table + 240 || self.plan.caves.basin_at(x as f32, y as f32).is_some()).then_some(table)
    }

    fn band_hint(&self, y: i32) -> Option<&'static str> {
        Some(self.plan.band_at(y).name())
    }

    fn reference_depth(&self, y: i32) -> Option<f32> {
        Some(self.plan.reference_depth(y))
    }

    fn heal(&self, chunk: &Chunk, how: &Healing) -> Option<Healed> {
        Some(self.heal_chunk(chunk, how))
    }

    fn behind(&self, gone: &[(CellPos, u16)], lost: &dyn Fn(i32) -> bool) -> Vec<(CellPos, Cell)> {
        self.behind_trees(gone, lost)
    }

    fn trees_between(&self, x0: i32, x1: i32) -> Vec<i32> {
        // (Round the world: the stretch looked at as stored, a lap at a
        // time, and the trees put back where it was asked.)
        let w = self.plan.width;
        let lap = x0.div_euclid(w) * w;
        let mut xs: Vec<i32> = (0..=(x1 - lap).div_euclid(w))
            .flat_map(|k| {
                let at = lap + k * w;
                self.trees_near(x0 - at, x1 - at).into_iter().map(move |t| t.x + at)
            })
            .filter(|x| (x0..=x1).contains(x))
            .collect();
        xs.sort_unstable();
        xs.dedup();
        xs
    }

    fn material_hint(&self, x: i32, y: i32) -> Option<MaterialId> {
        (0..self.plan.top()).contains(&y).then(|| self.material_at(self.plan.wrap(x), y))
    }

    fn water_hint(&self, x: i32) -> Option<i32> {
        self.plan.water_at(x)
    }

    fn biome_hint(&self, x: i32) -> Option<&'static str> {
        Some(match self.plan.biome_at(x) {
            Biome::Ocean => "ocean",
            Biome::Plains => "plains",
            Biome::Forest => "forest",
            Biome::Desert => "desert",
            Biome::Tundra => "tundra",
            Biome::Jungle => "jungle",
            Biome::Swamp => "swamp",
            Biome::DeepForest => "deep forest",
            Biome::Mountains => "mountains",
        })
    }

    fn cloud_band(&self) -> Option<(i32, i32)> {
        // Above the tallest trees (lightning needs room to fall), low enough
        // to be in view from the surface; the highest peaks poke into it.
        Some((self.plan.sea_level + 225, 264))
    }

    fn rain_from(&self) -> Option<i32> {
        Some(self.plan.rain_from())
    }

    fn rain_roofs(&self) -> Vec<(ChunkPos, u64)> {
        // Read the finished blueprints, including collapsed sections. Keep
        // each storey separate so mining a roof can expose the floor below.
        let mut roofs = std::collections::BTreeMap::new();
        let mut index = |(x0, y0, x1, y1): (i32, i32, i32, i32), solid: &dyn Fn(i32, i32) -> bool| {
            for x in x0..x1 {
                let bottom = y0.max(self.surface_at(x));
                let top = y1.min(self.plan.rain_from());
                let mut y = bottom;
                while y < top {
                    let p = CellPos::new(x, y);
                    let end = (p.chunk().origin().y + CHUNK).min(top);
                    if (y..end).rev().any(|yy| solid(x, yy)) {
                        *roofs.entry(p.chunk()).or_insert(0) |= 1u64 << p.local().0;
                    }
                    y = end;
                }
            }
        };
        for site in &self.plan.sites.list {
            index(site.bbox(), &|x, y| site.cell_at(x, y).is_some_and(|(fg, _)| fg.is_solid()));
        }
        for structure in &self.plan.structures.list {
            for piece in &structure.pieces {
                let (x0, y0, x1, y1) = piece.bbox();
                index((x0, y0, x1 + 1, y1 + 1), &|x, y| {
                    matches!(piece.glyph(x, y), Some(Glyph::Wall | Glyph::Weak | Glyph::Planks))
                });
            }
        }
        roofs.into_iter().collect()
    }

    fn cloud_sea(&self) -> Option<i32> {
        Some(self.plan.cloud_sea)
    }

    fn sky_layers(&self) -> Option<SkyLayers> {
        Some(self.plan.sky_layers())
    }

    fn asteroids(&self) -> Vec<(CellPos, f32, space::Kind)> {
        self.plan.asteroids.rocks().iter().map(|r| (CellPos::new(r.x, r.y), r.r, r.kind)).collect()
    }

    fn sky_islands(&self) -> Vec<(CellPos, CellPos)> {
        self.plan.islands.iter().map(|i| (CellPos::new(i.x0, i.y0), CellPos::new(i.x0 + i.w - 1, i.y0 + i.h - 1))).collect()
    }

    fn spawn_point(&self) -> CellPos {
        *self.spawn.get_or_init(|| {
            // Optional PLATYPUS_SITE=<name> (e.g. `ruined_citadel`, `haunted_mansion`,
            // `sanctuary`) spawns the player right outside the West approach of that
            // landmark for fast inspection & playtesting.
            if let Ok(wanted) = std::env::var("PLATYPUS_SITE") {
                let wanted = wanted.trim().to_ascii_lowercase();
                if let Some(site) = self.plan.sites.list.iter().find(|s| s.kind.name() == wanted) {
                    let x = match site.kind {
                        crate::sites::SiteKind::HauntedMansion | crate::sites::SiteKind::RuinedCitadel => site.x0 + 64,
                        _ => site.anchor.0,
                    };
                    let y = match site.kind {
                        crate::sites::SiteKind::SunkenColonnade => site.anchor.1 + 4,
                        crate::sites::SiteKind::HauntedMansion | crate::sites::SiteKind::RuinedCitadel => site.anchor.1 + 4,
                        _ => self.surface_at(x) + 2,
                    };
                    return CellPos::new(x, y);
                }
            }
            // The middle of the world (or PLATYPUS_SPAWN_X, to try a biome),
            // on the nearest dry ground.
            let var = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<i32>().ok());
            let mid = var("PLATYPUS_SPAWN_X").unwrap_or(self.plan.width / 2);
            // PLATYPUS_SPAWN_Y: the nearest cave floor at or below that
            // height instead (to look at the deep bands).
            if let Some(y) = var("PLATYPUS_SPAWN_Y")
                && let Some(p) = self.cave_floor_near(mid, y)
            {
                return p;
            }
            let x = (0..3_000).flat_map(|d| [mid + d, mid - d]).find(|&x| self.plan.water_at(x).is_none()).unwrap_or(mid);
            CellPos::new(x, self.surface_at(x) + 2)
        })
    }

    fn generate(&self, pos: ChunkPos) -> Chunk {
        self.generate_with_spawns(pos).0
    }

    fn generate_with_spawns(&self, pos: ChunkPos) -> (Chunk, Vec<(CellPos, Spawn)>) {
        let origin = pos.origin();
        let mut rng = Rng::seeded(&[self.plan.seed, 0xC4C4, pos.x as u64, pos.y as u64]);
        let trees = self.trees_near(origin.x, origin.x + CHUNK - 1);
        let mut cells = Vec::with_capacity(CHUNK_AREA);
        let mut bg = Vec::with_capacity(CHUNK_AREA);
        let make = |m: MaterialId, rng: &mut Rng, lx: i32, ly: i32| {
            if m == self.ids.air {
                return Cell::AIR;
            }
            // Laid in a pattern, or a candle's wax and flame, or random.
            let shade = match (&self.patterns[m.0 as usize], self.nuggets[m.0 as usize]) {
                (Some(tile), _) => tile[(ly * CHUNK + lx) as usize],
                (None, Some(n)) => n.shade(m, origin.x + lx, origin.y + ly, rng.next_u8()),
                (None, None) if m == self.ids.candle => if (origin.y + ly).rem_euclid(BLOCK) >= 3 { 230 } else { 40 + rng.next_u8() / 4 },
                (None, None) => rng.next_u8(),
            };
            Cell { heat: self.heat[m.0 as usize], ..Cell::new(m, shade) }
        };
        // (Structures' blocks drawn by what's round them: once a block.)
        let mut looks: std::collections::HashMap<(i32, i32, bool), platypus_sim::look::Around> = std::collections::HashMap::new();
        for ly in 0..CHUNK {
            for lx in 0..CHUNK {
                let (x, y) = (origin.x + lx, origin.y + ly);
                let mut m = self.material_at(x, y);
                if m == self.ids.air {
                    m = self.growth_at(x, y).unwrap_or(m);
                }
                let structure = self.plan.structures.glyph_at(x, y).map(|(_, kind)| kind);
                let site = self.plan.sites.cell_at(x, y);
                let mut front = make(m, &mut rng, lx, ly);
                if m == self.ids.crystal {
                    if let Some(crystal::ClusterHit::Crystal(shade)) = self.plan.spire_cell_at(x, y) {
                        front.shade = shade;
                    } else if let Some(caves::Open::Grown { what: caves::Growth::Crystal(shade), .. }) = self.plan.caves.at(x, y) {
                        front.shade = shade;
                    }
                }
                if let Some(kind) = structure
                    && self.tiles[m.0 as usize].is_some()
                {
                    let block = (x.div_euclid(BLOCK), y.div_euclid(BLOCK));
                    let a = *looks.entry((block.0, block.1, false)).or_insert_with(|| self.around_block(block, m, false, &trees));
                    front = self.structure_cell(front, x, y, kind, false, a).unwrap_or(Cell::AIR);
                } else if let Some((fg, _, s)) = site
                    && fg != sites::SiteMat::Keep
                    && fg != sites::SiteMat::Air
                {
                    front = self.site_cell(front, x, y, fg, s, false);
                }
                cells.push(front);
                let mut tag = 0;
                let mut cut = false;
                let (b, shade) = self.wall_before_fissures(x, y, &trees, &mut tag, &mut cut);
                let mut back = make(b, &mut rng, lx, ly);
                if cut {
                    back = Cell::AIR;
                }
                if let Some(shade) = shade {
                    back.shade = shade;
                }
                back.marks = platypus_sim::cell::marks::with_tree(back.marks, tag);
                if let Some(kind) = structure
                    && self.tiles[b.0 as usize].is_some()
                {
                    let block = (x.div_euclid(BLOCK), y.div_euclid(BLOCK));
                    let a = *looks.entry((block.0, block.1, true)).or_insert_with(|| self.around_block(block, b, true, &trees));
                    back = self.structure_cell(back, x, y, kind, true, a).unwrap_or(Cell::AIR);
                } else if let Some((_, bg_m, s)) = site
                    && bg_m != sites::SiteMat::Keep
                    && bg_m != sites::SiteMat::Air
                {
                    back = self.site_cell(back, x, y, bg_m, s, true);
                }
                bg.push(back);
            }
        }
        self.dress(pos, &mut cells, &mut rng);
        self.glowworms(pos, &mut cells);
        self.lakebed(pos, &mut cells);
        self.dress_lairs(pos, &mut cells);
        self.boulder_traps(pos, &mut cells);
        self.sweep_specks(pos, &mut cells);
        let mut spawns = self.structure_spawns(pos);
        spawns.extend(self.lair_spawns(pos));
        // (A drifter: from the chunk its corner's in.)
        let o = pos.origin();
        spawns.extend(self.plan.drifters.iter().filter(|d| (o.x..o.x + CHUNK).contains(&d.x0) && (o.y..o.y + CHUNK).contains(&d.y0)).map(|d| (CellPos::new(d.x0, d.y0), Spawn::Drifter(d.w as u16, d.h as u16))));
        // Broad, flat floors are ideal camp candidates in a natural cave,
        // but authored rooms already own their furniture and explosives.
        // A camp can straddle the chunk boundary, so check the props too.
        if !self.plan.sites.has_in_chunk(pos.x, pos.y) {
            spawns.extend(self.cave_chest(pos, &cells, &mut rng).map(|p| (p, Spawn::Chest)));
            if self.plan.structures.pieces_in(pos.x, pos.y).next().is_none() {
                let camp = self.mine_camp(pos, &cells, &mut rng);
                if !camp.iter().any(|(p, _)| self.plan.sites.contains(p.x, p.y)) {
                    spawns.extend(camp);
                }
            }
        }
        // (After the chests and camps have found their floors: a herb keeps
        // clear of them.)
        self.herbs(pos, &mut cells, &spawns);
        (Chunk::with_background(pos, cells, bg), spawns)
    }
}

/// A flat box for tests and the sandbox: stone floor, air above.
pub struct FlatGen {
    pub width_chunks: i32,
    pub height_chunks: i32,
    pub floor: i32,
    pub stone: MaterialId,
}

impl ChunkGenerator for FlatGen {
    fn bounds(&self) -> (ChunkPos, ChunkPos) {
        (ChunkPos::new(0, 0), ChunkPos::new(self.width_chunks - 1, self.height_chunks - 1))
    }

    fn spawn_point(&self) -> CellPos {
        CellPos::new(self.width_chunks * CHUNK / 2, self.floor + 2)
    }

    fn generate(&self, pos: ChunkPos) -> Chunk {
        let o = pos.origin();
        let cells = (0..CHUNK)
            .flat_map(|ly| (0..CHUNK).map(move |lx| (lx, ly)))
            .map(|(lx, ly)| {
                if o.y + ly < self.floor { Cell::new(self.stone, ((lx * 7 + ly * 13) & 255) as u8) } else { Cell::AIR }
            })
            .collect();
        Chunk::new(pos, cells)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use platypus_sim::store;

    fn mats() -> MaterialTable {
        MaterialTable::from_ron(include_str!("../../../assets/data/materials.ron")).unwrap()
    }

    #[test]
    fn the_citadel_hall_stays_dry_as_its_ceiling_streams_in() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Medium, &m);
        let hall = g.plan.sites.list.iter().find(|site| site.kind == sites::SiteKind::RuinedCitadel).unwrap();
        let mut w = platypus_sim::World::new(1, Arc::new(m));
        let (base, height) = g.cloud_band().unwrap();
        let mut weather = platypus_sim::Weather::new(1, g.plan.width, base, height).rain_from(g.plan.rain_from());
        weather.set_window(hall.x0 + 1300, hall.x0 + 2100);
        for x in (hall.x0 + 1300..hall.x0 + 2100).step_by(4) {
            weather.feed(x, 100.0);
        }
        for t in 0..platypus_sim::weather::STEP_EVERY {
            weather.step(t, 0.0);
        }
        w.set_weather(weather);
        w.seed_roofs(g.rain_roofs());
        // Check all 664 columns across the choir, including both breaks
        // in the outer slate above the continuous ashlar ceiling.
        let check = |w: &platypus_sim::World| {
            for x in 1372..2036 {
                let at = CellPos::new(hall.x0 + x, hall.y0 + 1450);
                assert!(w.rained_on(at.offset(0, 400)), "storm above the roof at {x}");
                assert!(!w.rained_on(at), "rain inside the choir at {x}");
            }
        };
        check(&w);
        let lo = CellPos::new(hall.x0 + 1372, hall.y0 + 1450).chunk();
        let hi = CellPos::new(hall.x0 + 2035, hall.y0 + 1730).chunk();
        for cy in lo.y..=hi.y {
            for cx in lo.x..=hi.x {
                w.insert_chunk(g.generate(ChunkPos::new(cx, cy)));
            }
        }
        check(&w);
    }

    #[test]
    fn forests_grow_and_trees_are_rooted() {
        let m = mats();
        let g = TerrainGen::new(3, Preset::Large, &m);
        assert!(g.plan.forest.len() > 50, "a world has forests ({} trees)", g.plan.forest.len());
        // A tree's trunk continues into the ground behind the surface.
        let t = g.plan.forest.near(12_000, 18_000)[0];
        let root = g.background_at(t.x, t.base - 2, &g.plan.forest.near(t.x, t.x)).0;
        let trunk = if t.species == flora::Species::Birch { "birch_wood" } else { "wood" };
        assert_eq!(root, m.expect_id(trunk));
        assert_ne!(g.material_at(t.x, t.base - 2), MaterialId::AIR, "the root is behind solid ground");
    }

    #[test]
    fn rear_faults_cluster_and_keep_a_roof() {
        let m = mats();
        let g = TerrainGen::new(17, Preset::Small, &m);
        for (band, low, high) in [
            (Band::Underground, 0.07, 0.20),
            (Band::Caverns, 0.005, 0.10),
            (Band::Deep, 0.08, 0.24),
        ] {
            // These are the additional faults, before the existing cavern cuts.
            let (mut open, mut neighbours) = (0, 0);
            for i in 0..12000 {
                let x = (i * 7919) % g.plan.width;
                let y = (i * 617) % g.plan.height;
                assert!(!g.rear_fissure(x, y, 180, band));
                if g.rear_fissure(x, y, 1500, band) {
                    open += 1;
                    neighbours += g.rear_fissure(x, y + 1, 1500, band) as i32;
                }
            }
            let fraction = open as f32 / 12000.0;
            assert!((low..high).contains(&fraction), "{band:?} {fraction}");
            assert!(neighbours * 100 > open * 90, "{band:?} scattered holes");
        }
    }

    #[test]
    fn broad_chambers_keep_an_unbroken_view_across_chunks() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        // A chamber where the old faults fragmented the central view.
        let x = g.plan.width / 2;
        let y = g.surface_at(x) - 26646;
        let (mut air, mut open, mut changes) = (0, 0, 0);
        for dy in (0..155).step_by(4) {
            let mut last = None;
            for dx in (-200..200).step_by(4) {
                let (front, back) = g.sample(x + dx, y + dy);
                if front != MaterialId::AIR {
                    last = None;
                    continue;
                }
                air += 1;
                let visible = back == MaterialId::AIR;
                open += visible as usize;
                changes += last.is_some_and(|v| v != visible) as usize;
                last = Some(visible);
            }
        }
        assert!(air > 3000 && open * 10 > air * 8, "opening {open} / {air}");
        assert!(changes < 90, "{changes} wall transitions across 39 rows");
        // The ledge at the next site used to have a 15-cell stripe
        // rising above the floor. Check the actual sampled rear material.
        for (cx, cy) in [(98270, 6232), (98367, 6181), (98293, 11506), (98300, 695)] {
            for dy in 0..40 {
                let (front, back) = g.sample(cx, cy + dy);
                if front == MaterialId::AIR {
                    assert_eq!(back, MaterialId::AIR, "wall at {cx},{}", cy + dy);
                }
            }
        }
        // A great hall or sea must not depend on incidental fissures.
        for hall in &g.plan.caves.halls {
            assert!(g.plan.caves.rear_opening(hall.x as i32, hall.y as i32, &g.open_rooms));
        }
        for sea in &g.plan.caves.seas {
            assert!(g.plan.caves.rear_opening(sea.x as i32, sea.y as i32, &g.open_rooms));
        }
    }

    #[test]
    fn one_waterline_across_seas_halls_and_their_side_passages() {
        let m = mats();
        for preset in Preset::ALL {
            let g = TerrainGen::new(1, preset, &m);
            let p = g.plan();
            let level = p.water_table(0);
            assert!(p.caves.seas.iter().all(|s| s.table == level));
            for x in (-100..p.width + 100).step_by(193) {
                assert_eq!(p.water_table(x), level);
                assert!(!p.dam_at(x, level - 60));
                for y in [level + 100, level, level - 350] {
                    assert_eq!(g.cavern_waterline(x, y), Some(level));
                }
                assert_eq!(g.cavern_waterline(x, 10), None);
            }
        }
        let old = WorldPlan::with_shared_water(1, Preset::Large, false);
        assert!(old.stretches().iter().any(|s| s.table != old.water_table(0)));
        assert!(old.caves.seas.iter().any(|s| s.x as i32 == 101471 && s.table == 23786));
    }

    #[test]
    fn basin_backdrop_spans_the_waterline_and_wraps_with_the_world() {
        let g = TerrainGen::new(1, Preset::Large, &mats());
        let caves = &g.plan.caves;
        assert!(!caves.halls.is_empty() && !caves.seas.is_empty());
        for (x, kind) in caves.halls.iter().map(|h| (h.x as i32, Basin::Lake))
            .chain(caves.seas.iter().map(|s| (s.x as i32, Basin::Sea)))
        {
            let table = g.plan.water_table(x);
            for offset in [-18, 0, 18] {
                assert_eq!(g.basin_at(x, table + offset), Some((kind, table)));
                assert_eq!(g.basin_at(x - g.plan.width, table + offset), Some((kind, table)));
            }
            assert_eq!(g.basin_at(x, g.surface_at(x)), None);
        }
    }

    #[test]
    fn same_seed_same_chunk() {
        let m = mats();
        let (a, b) = (TerrainGen::new(7, Preset::Small, &m), TerrainGen::new(7, Preset::Small, &m));
        let c = TerrainGen::new(8, Preset::Small, &m);
        for pos in [ChunkPos::new(3, 10), ChunkPos::new(8, 5)] {
            assert_eq!(store::checksum(&a.generate(pos)), store::checksum(&b.generate(pos)));
        }
        let differs = (0..16).any(|x| store::checksum(&a.generate(ChunkPos::new(x, 10))) != store::checksum(&c.generate(ChunkPos::new(x, 10))));
        assert!(differs, "different seeds give different worlds");
    }

    /// The same seed makes the same plan and the same chunks, in any order
    /// and on any thread: co-op peers and saved games rely on it.
    #[test]
    fn generation_is_deterministic_across_order_and_threads() {
        let m = mats();
        assert_eq!(WorldPlan::new(11, Preset::Small).checksum(), WorldPlan::new(11, Preset::Small).checksum());
        assert_ne!(WorldPlan::new(11, Preset::Small).checksum(), WorldPlan::new(12, Preset::Small).checksum());
        let positions: Vec<ChunkPos> = (0..192).step_by(13).flat_map(|x| (0..96).step_by(7).map(move |y| ChunkPos::new(x, y))).collect();
        let g = TerrainGen::new(11, Preset::Small, &m);
        let forward: Vec<_> = positions.iter().map(|&p| store::checksum(&g.generate(p))).collect();
        // Backwards, on four threads, from a second generator.
        let g2 = TerrainGen::new(11, Preset::Small, &m);
        let mut backward = vec![Default::default(); positions.len()];
        std::thread::scope(|s| {
            for (lane, out) in backward.chunks_mut(positions.len().div_ceil(4)).enumerate() {
                let (g2, positions) = (&g2, &positions);
                s.spawn(move || {
                    let base = lane * positions.len().div_ceil(4);
                    for i in (0..out.len()).rev() {
                        out[i] = store::checksum(&g2.generate(positions[base + i]));
                    }
                });
            }
        });
        assert_eq!(forward, backward);
    }

    /// Ores lie in their bands, harder the deeper; gems only in cave walls;
    /// ore shows on cave walls more than inside the rock.
    #[test]
    fn ores_and_gems_lie_where_they_belong() {
        use std::collections::HashMap;
        let m = mats();
        let g = TerrainGen::new(5, Preset::Large, &m);
        let names = ["coal", "copper_ore", "iron_ore", "silver_ore", "gold_ore", "mithril_ore", "amethyst", "emerald", "ruby"];
        let ids: Vec<MaterialId> = names.iter().map(|n| m.expect_id(n)).collect();
        let (mut found, mut rock, mut wall_rock, mut wall_ore, mut ore_total) = (HashMap::new(), HashMap::new(), 0u32, 0u32, 0u32);
        for x in (0..g.plan.width).step_by(61) {
            for y in (g.plan.band_span(Band::Deep).0..g.plan.band_span(Band::Underground).1).step_by(17) {
                let here = g.material_at(x, y);
                if here == MaterialId::AIR || m.phys(here).kind != platypus_sim::Kind::Static {
                    continue;
                }
                let band = g.plan.band_at(y);
                *rock.entry(band).or_insert(0u32) += 1;
                if let Some(i) = ids.iter().position(|&id| id == here) {
                    *found.entry((names[i], band)).or_insert(0u32) += 1;
                    if i >= 6 {
                        assert!(g.open_near(x, y, minerals::GEM_REACH), "{} inside the rock at {x},{y}", names[i]);
                    }
                }
                if ids[..6].contains(&here) {
                    ore_total += 1;
                }
                if [(3, 0), (-3, 0), (0, 3), (0, -3)].iter().any(|(dx, dy)| g.material_at(x + dx, y + dy) == MaterialId::AIR) {
                    wall_rock += 1;
                    wall_ore += u32::from(ids[..6].contains(&here));
                }
            }
        }
        let n = |name: &str, band: Band| found.get(&(name, band)).copied().unwrap_or(0);
        for (name, band) in [("copper_ore", Band::Underground), ("iron_ore", Band::Underground), ("iron_ore", Band::Caverns), ("silver_ore", Band::Caverns), ("gold_ore", Band::Caverns), ("gold_ore", Band::Deep), ("mithril_ore", Band::Deep), ("amethyst", Band::Underground), ("emerald", Band::Caverns), ("ruby", Band::Deep)] {
            assert!(n(name, band) > 0, "no {name} in the {}", band.name());
        }
        for (name, band) in [("copper_ore", Band::Caverns), ("copper_ore", Band::Deep), ("silver_ore", Band::Underground), ("mithril_ore", Band::Caverns), ("ruby", Band::Underground)] {
            assert_eq!(n(name, band), 0, "{name} in the {}", band.name());
        }
        // Harder ore the deeper.
        let hardness = |band: Band| {
            let (sum, count) = names[..6].iter().fold((0u32, 0u32), |(s, c), name| {
                let k = n(name, band);
                (s + k * m.phys(m.expect_id(name)).hardness as u32, c + k)
            });
            sum as f32 / count.max(1) as f32
        };
        assert!(hardness(Band::Underground) < hardness(Band::Caverns) && hardness(Band::Caverns) < hardness(Band::Deep), "ore hardness by band: {} {} {}", hardness(Band::Underground), hardness(Band::Caverns), hardness(Band::Deep));
        // Enough to find, not so much it's cheap.
        let all_rock: u32 = rock.values().sum();
        let share = ore_total as f32 / all_rock as f32;
        assert!((0.01..0.08).contains(&share), "ore is {:.1}% of the rock", share * 100.0);
        let wall_share = wall_ore as f32 / wall_rock as f32;
        eprintln!("ore {:.1}% of rock, {:.1}% of cave walls; by band: {found:?}", share * 100.0, wall_share * 100.0);
        assert!(wall_share > share * 1.3, "ore shows on cave walls: {:.1}% there vs {:.1}% overall", wall_share * 100.0, share * 100.0);
    }

    /// A new player has trees to fell near the spawn on any seed (seeds
    /// that had none: 2, 7, 42).
    #[test]
    fn every_spawn_has_trees_in_reach() {
        let m = mats();
        for seed in [2u64, 7, 42] {
            let g = TerrainGen::new(seed, Preset::Large, &m);
            let x = g.spawn_point().x;
            let n = g.plan.forest.near(x - 300, x + 300).len();
            assert!(n >= 4, "seed {seed}: {n} trees within 300 of the spawn");
        }
    }

    /// No lair under water: none takes a chamber the caverns flood to its
    /// middle (spiders, bats: they'd drown there).
    #[test]
    fn no_lair_is_under_water() {
        let m = mats();
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/data/lairs.ron")).expect("lairs.ron");
        let g = TerrainGen::new(1, Preset::Large, &m).with_lairs(&lairs::parse(&text).expect("lairs parse"), &m);
        let mut lairs = 0;
        for (i, k) in g.lair_of.iter().enumerate() {
            if k.is_none() {
                continue;
            }
            lairs += 1;
            let c = &g.plan.caves.chambers[i];
            assert!(g.sample(c.x as i32, c.y as i32).0 != g.ids.water, "a lair in a flooded chamber at ({}, {})", c.x, c.y);
        }
        assert!(lairs > 10, "{lairs} lairs");
    }

    /// The great halls: a few in every large world, each a lake under a
    /// vault of air (the water table cutting it two thirds of the way up), its
    /// roof studded with glowworms.
    #[test]
    fn great_halls_hold_a_lake_under_a_vault_of_glowworms() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let halls = &g.plan.caves.halls;
        assert!(halls.len() >= 4, "{} halls", halls.len());
        for h in halls {
            let table = g.plan.water_table(h.x as i32);
            let (bed, roof) = (h.y - h.ry, h.y + h.ry);
            let share = (table as f32 - bed) / (roof - bed);
            assert!((0.57..0.77).contains(&share), "the lake fills {share:.2} of the hall at x {}", h.x);
            // Across its middle: water under the table, air over it,
            // glowworms in its roof.
            let (mut wet, mut dry, mut worms) = (0, 0, 0);
            for x in ((h.x - h.rx * 0.5) as i32..(h.x + h.rx * 0.5) as i32).step_by(7) {
                match g.sample(x, table - 15).0 {
                    w if w == g.ids.water => wet += 1,
                    _ => {}
                }
                if g.sample(x, table + 40).0 == g.ids.air {
                    dry += 1;
                }
            }
            // (Up from the lake to the roof, here and there: its chunk.)
            for x in ((h.x - h.rx * 0.5) as i32..(h.x + h.rx * 0.5) as i32).step_by(97) {
                let Some(top) = (table + 40..roof as i32 + 120).find(|&y| g.sample(x, y).0 != g.ids.air) else { continue };
                let chunk = g.generate(ChunkPos::new(x.div_euclid(CHUNK), top.div_euclid(CHUNK)));
                worms += chunk.cells().iter().filter(|c| c.material == g.ids.glowworm).count();
            }
            assert!(wet > 10 && dry > 10, "hall at x {}: {wet} wet, {dry} dry across its middle", h.x);
            assert!(worms > 5, "hall at x {}: {worms} glowworms in its roof", h.x);
        }
    }

    /// Underground seas: 4-5 in a large world, 2-3 in the reference, 1-2 in
    /// a small one; each wide, three quarters water (over its middle, water
    /// under its level, much of it air over), its water lying on nothing
    /// open (across it, down to its floor), in a stretch of its own, tubes
    /// and bays off it (some tubes climbing into dry air).
    #[test]
    fn underground_seas() {
        let m = mats();
        for (preset, want) in [(Preset::Small, 1..=2), (Preset::Medium, 2..=3), (Preset::Large, 4..=5)] {
            let g = TerrainGen::new(1, preset, &m);
            let seas = &g.plan.caves.seas;
            assert!(want.contains(&seas.len()), "{preset:?}: {} seas", seas.len());
            let tall = (g.plan.band_span(Band::Caverns).1 - g.plan.band_span(Band::Caverns).0) as f32;
            for s in seas {
                assert!(2.0 * s.rx > 0.6 * tall, "{preset:?}: a sea at x {} only {} wide", s.x, 2.0 * s.rx);
                let st = g.plan.stretches().iter().find(|st| st.x0 as f32 <= s.x && (s.x as i32) < st.x1).expect("in a stretch");
                assert!(st.sea && st.table == s.table, "{preset:?}: the sea at x {} isn't in its own stretch", s.x);
                let (mut wet, mut dry, mut n) = (0, 0, 0);
                for x in ((s.x - s.rx * 0.5) as i32..(s.x + s.rx * 0.5) as i32).step_by(53) {
                    n += 1;
                    wet += (g.sample(x, s.table - 60).0 == g.ids.water) as i32;
                    dry += (g.sample(x, s.table + 30).0 == g.ids.air) as i32;
                }
                assert!(wet * 10 > n * 9 && dry * 3 > n, "{preset:?}: the sea at x {}: {wet} wet, {dry} dry of {n}", s.x);
                let mut leaks = Vec::new();
                for x in ((s.x - s.rx * 1.3) as i32..(s.x + s.rx * 1.3) as i32).step_by(151) {
                    for y in (s.y - s.ry * 1.2) as i32..s.table {
                        if g.sample(x, y).0 == g.ids.water && [(0, -1), (-1, 0), (1, 0)].iter().any(|&(dx, dy)| g.sample(x + dx, y + dy).0 == g.ids.air) {
                            leaks.push((x, y));
                        }
                    }
                }
                assert!(leaks.is_empty(), "{preset:?}: the sea at x {}: water on or beside air at {:?}", s.x, &leaks[..leaks.len().min(6)]);
                // Its branches: tubes and bays off its walls and floor, some
                // climbing past its level.
                let off: Vec<&caves::Tunnel> = g.plan.caves.tunnels.iter().filter(|t| t.joins.is_none() && ((t.points[0].0 - s.x) / s.rx).hypot((t.points[0].1 - s.y) / s.ry) < 1.05).collect();
                let climbing = off.iter().filter(|t| t.points.last().is_some_and(|p| p.1 > s.table as f32)).count();
                assert!(off.len() >= 6 && climbing > 0, "{preset:?}: the sea at x {}: {} branches, {climbing} climbing", s.x, off.len());
            }
        }
    }

    /// The caverns are mild: their water scalds nowhere, under the hottest
    /// desert down to their lowest (wandering) floor; under them the deep
    /// heats fast (its lower half is scalding), the bottom as hot as ever.
    #[test]
    fn the_caverns_are_mild_and_the_deep_hot() {
        use platypus_sim::hazard::HARMFUL_HEAT;
        for preset in [Preset::Small, Preset::Medium, Preset::Large] {
            let p = WorldPlan::new(1, preset);
            let c = &p.climate;
            let lowest = p.band_span(Band::Caverns).0 - p.floor_wave();
            let hottest = (0..p.width).step_by(97).map(|x| c.ambient(x, lowest)).max().unwrap();
            assert!(hottest < HARMFUL_HEAT - 3, "{preset:?}: the caverns' floor at {hottest}°C somewhere");
            let (lo, hi) = p.band_span(Band::Deep);
            let mid = p.width / 2;
            assert!(c.ambient(mid, (lo + hi) / 2 - (hi - lo) / 4) > HARMFUL_HEAT, "{preset:?}: the lower deep at {}°C", c.ambient(mid, (lo + hi) / 2 - (hi - lo) / 4));
            assert!((c.ambient(mid, 0) - c.ambient(mid, p.sea_level) - 85).abs() <= 2, "{preset:?}: the bottom {}°C over sea level's", c.ambient(mid, 0) - c.ambient(mid, p.sea_level));
        }
    }

    /// The flooded caverns hold their water: nowhere does it sit on air or
    /// beside it (under the caverns' floor the deep is dry; a chasm runs
    /// through dry), so nothing pours on load and the lakes lie still.
    #[test]
    fn flooded_caverns_have_bottoms_and_walls() {
        let m = mats();
        for seed in [1u64, 2] {
            let g = TerrainGen::new(seed, Preset::Large, &m);
            let floor = g.plan.band_span(Band::Caverns).0;
            let width = g.plan.width;
            let (water, air) = (g.ids.water, g.ids.air);
            let mut leaks = Vec::new();
            let mut look = |x: i32, y: i32| {
                if g.sample(x, y).0 != water {
                    return;
                }
                let open = |dx: i32, dy: i32| g.sample(x + dx, y + dy).0 == air;
                if open(0, -1) || open(-1, 0) || open(1, 0) {
                    leaks.push((x, y));
                }
            };
            // Inside a stretch of the water table, down to the wandering floor.
            for k in 0..16 {
                let x0 = width * k / 16 + 300;
                let table = g.plan.water_table(x0);
                for x in x0..x0 + 160 {
                    for y in g.plan.caverns_floor(x) - 30..table {
                        look(x, y);
                    }
                }
            }
            // Across the dam between two stretches: from under the lower
            // table to the higher (where one side's flooded, the other not).
            // (Every third line, every sea's, and the seam's: the first
            // stretch's left end is the last's right, the world wrapping.)
            let st = g.plan.stretches();
            let n = st.len();
            for k in (0..n).filter(|&k| k % 3 == 1 || k == 0 || st[k].sea || st[(k + n - 1) % n].sea) {
                let line = st[k].x0;
                let (a, b) = (st[(k + n - 1) % n].table, st[k].table);
                for x in (line - 700..line + 700).step_by(2) {
                    for y in a.min(b).max(g.plan.caverns_floor(x)) - 100..a.max(b) {
                        // (The table's water: a chamber's own pool, over its
                        // stretch's table, isn't the dam's to hold.)
                        if g.plan.flooded(x, y) {
                            look(x, y);
                        }
                    }
                }
            }
            assert!(leaks.is_empty(), "seed {seed}: {} cells of water on or beside air, e.g. {:?} (the caverns' floor at {floor})", leaks.len(), &leaks[..leaks.len().min(6)]);
        }
    }

    /// The great ocean: at each end, and one across the seam, about a tenth
    /// of a large world's width and most of the way down the underground
    /// band (a shelf, a slope, the bed, a trench at the seam); its water
    /// held (no air beside it under sea level, however the caves run); the
    /// sunken city's site flat and under it.
    #[test]
    fn the_great_ocean_is_deep_wide_and_holds() {
        let m = mats();
        for (preset, wide) in [(Preset::Small, 1_000..1_500), (Preset::Large, 9_000..11_000)] {
            let g = TerrainGen::new(1, preset, &m);
            let p = &g.plan;
            assert!(wide.contains(&p.ocean), "{preset:?}: the ocean {} wide", p.ocean);
            let under = p.sea_level - p.band_span(Band::Underground).0;
            let (bed, trench) = (p.sea_level - p.surface_at(p.ocean / 2), p.sea_level - p.surface_at(0));
            assert!(bed as f32 > 0.7 * under as f32 && trench > bed, "{preset:?}: the bed {bed} deep, the trench {trench} ({under} to the caverns)");
            let (a, b, level) = p.sunken_city;
            let worst = (a..b).map(|x| (p.surface_at(x) - level).abs()).max().unwrap_or(0);
            assert!(b - a >= p.ocean / 3 && worst < 40 && (a..b).all(|x| p.water_at(x).is_some()), "{preset:?}: the sunken city's site {a}..{b} isn't flat under the sea (off by {worst})");
            let (water, air) = (g.ids.water, g.ids.air);
            let mut leaks = Vec::new();
            for x in (-p.ocean - 200..p.ocean + 200).step_by(if preset == Preset::Large { 7 } else { 2 }) {
                for y in (p.surface_at(x) - 120).max(0)..p.sea_level {
                    if g.sample(x, y).0 == water && [(0, -1), (-1, 0), (1, 0)].iter().any(|&(dx, dy)| g.sample(x + dx, y + dy).0 == air) {
                        leaks.push((x, y));
                    }
                }
            }
            assert!(leaks.is_empty(), "{preset:?}: {} cells of the ocean beside air, e.g. {:?}", leaks.len(), &leaks[..leaks.len().min(6)]);
        }
    }

    /// The world wraps: its right edge runs on into its left as any column
    /// into the next (the ground, the rock, the caves and the water), no
    /// line where it meets itself.
    #[test]
    fn the_world_meets_itself_at_the_seam() {
        let m = mats();
        for preset in [Preset::Small, Preset::Large] {
            let g = TerrainGen::new(3, preset, &m);
            let (w, h) = (g.plan.width, g.plan.height);
            assert_eq!(g.wraps(), Some(w));
            let rise = |a: i32, b: i32| (g.plan.surface_at(a) - g.plan.surface_at(b)).abs();
            assert!(rise(w - 1, 0) <= 3, "{preset:?}: the ground steps {} at the seam", rise(w - 1, 0));
            assert_eq!(g.sample(-5, 100), g.sample(w - 5, 100), "x wraps");
            // Cells differing from their neighbour across: at the seam, and
            // between columns elsewhere (as often, give or take).
            let differ = |a: i32, b: i32| (0..h).filter(|&y| g.sample(a, y).0 != g.sample(b, y).0).count();
            let seam = differ(w - 1, 0);
            let elsewhere: Vec<usize> = [w / 7, w / 3, w / 2 + 211, w * 4 / 5, 60, w - 60].iter().map(|&x| differ(x, x + 1)).collect();
            let most = *elsewhere.iter().max().unwrap();
            eprintln!("{preset:?}: {seam} cells differ across the seam, {elsewhere:?} elsewhere (of {h})");
            assert!(seam <= most + h as usize / 100, "{preset:?}: {seam} cells differ across the seam, at most {most} elsewhere");
        }
    }

    /// Perched pockets: in every world some, each liquid in the middle,
    /// held up by a few cells of rock over open cave (its drips fall there).
    #[test]
    fn perched_pockets_sit_over_caves_on_thin_roofs() {
        let m = mats();
        for seed in [2u64, 7] {
            let g = TerrainGen::new(seed, Preset::Large, &m);
            let pockets = &g.plan.caves.pockets;
            assert!(pockets.len() >= 20, "seed {seed}: {} pockets", pockets.len());
            let sx = g.spawn_point().x as f32;
            let near = pockets.iter().filter(|p| (p.x - sx).abs() < 2_000.0).count();
            eprintln!("seed {seed}: {} pockets ({} oil), {near} within 2000 of the spawn", pockets.len(), pockets.iter().filter(|p| p.kind == caves::Pool::Oil).count());
            let mut by: Vec<_> = pockets.iter().collect();
            by.retain(|p| (p.x - sx).abs() < 3_000.0);
            let depth = |p: &caves::Pocket| g.plan.surface_at(p.x as i32) as f32 - p.y;
            by.sort_by(|a, b| depth(a).total_cmp(&depth(b)));
            for p in by.iter().take(4) {
                let x = p.x as i32;
                let floor = ((p.y - p.ry) as i32 - 120..(p.y - p.ry) as i32).rev().skip_while(|&y| g.material_hint(x, y) != Some(g.ids.air)).find(|&y| g.material_hint(x, y) != Some(g.ids.air));
                eprintln!("  {:?} at {x},{} ({}x{}, {} down), floor under it {floor:?}", p.kind, p.y as i32, p.rx as i32, p.ry as i32, depth(p) as i32);
            }
            let liquid = [g.ids.water, g.ids.ice, g.ids.oil];
            for p in pockets.iter().take(40) {
                let (x, y) = (p.x as i32, p.y as i32);
                let got = g.material_hint(x, y).unwrap();
                assert!(liquid.contains(&got), "seed {seed}: pocket at {x},{y} isn't liquid: {} (surface {}, band {:?}, chasm {}, at {:?})", m.def(got).name, g.plan.surface_at(x), g.plan.band_at(y), g.plan.chasm_at(x, y), g.plan.caves.at(x, y));
                let bottom = (p.y - p.ry) as i32 + 1;
                let roof = (1..12).find(|d| g.material_hint(x, bottom - d) == Some(g.ids.air)).expect("open cave under the pocket");
                assert!((3..=7).contains(&roof), "seed {seed}: pocket at {x},{y} on a roof {roof} thick");
            }
        }
    }

    /// Loose roofs: some of the underground's chambers have one, loose sand
    /// or gravel over their open middle (ore glinting in some).
    #[test]
    fn loose_roofs_hang_over_some_chambers() {
        let m = mats();
        let g = TerrainGen::new(2, Preset::Large, &m);
        let caves = &g.plan.caves;
        let roofed: Vec<_> = caves.chambers.iter().filter(|c| c.roof.is_some()).collect();
        let under = caves.chambers.iter().filter(|c| c.y >= g.plan.band_span(Band::Caverns).1 as f32).count();
        assert!(roofed.len() * 10 > under && roofed.len() * 3 < under, "{} roofed of {under}", roofed.len());
        let (sand, gravel) = (g.ids.loose_sand, g.ids.loose_gravel);
        let sx = g.spawn_point().x as f32;
        let mut near: Vec<_> = roofed.iter().filter(|c| (c.x - sx).abs() < 3_000.0 && !c.start).collect();
        near.sort_by(|a, b| a.y.total_cmp(&b.y).reverse());
        let mut loose_over = 0;
        for c in &roofed {
            let x = c.x as i32;
            let Some(top) = (c.y as i32..c.y as i32 + 200).find(|&y| g.material_hint(x, y) != Some(g.ids.air)) else { continue };
            loose_over += u32::from(matches!(g.material_hint(x, top), Some(m) if m == sand || m == gravel));
        }
        // (Not all: often a tunnel leaves up through the middle.)
        assert!(loose_over as usize * 3 > roofed.len(), "loose over the middle of {loose_over} of {}", roofed.len());
        for c in near.iter().take(3) {
            eprintln!("  {:?} roof over a chamber at {},{} ({}x{}, {} down)", c.roof.unwrap(), c.x as i32, c.y as i32, c.rx as i32, c.ry as i32, g.plan.surface_at(c.x as i32) - c.y as i32);
        }
    }

    /// Firedamp: some of the underground's chambers hold it under their
    /// ceilings (none with a loose roof, none of the start's), coal seams in
    /// the rock round them.
    #[test]
    fn firedamp_gathers_under_some_ceilings_with_coal_round_it() {
        let m = mats();
        let g = TerrainGen::new(2, Preset::Large, &m);
        let caves = &g.plan.caves;
        let gassy: Vec<_> = caves.chambers.iter().filter(|c| c.gas.is_some()).collect();
        let under = caves.chambers.iter().filter(|c| c.y >= g.plan.band_span(Band::Caverns).1 as f32).count();
        assert!(gassy.len() * 20 > under && gassy.len() * 5 < under, "{} with firedamp of {under}", gassy.len());
        assert!(gassy.iter().all(|c| c.roof.is_none() && !c.start));
        let (mut gas, mut coal) = (0, 0);
        for c in &gassy {
            let level = c.gas.unwrap();
            let x = c.x as i32;
            for y in level as i32..(c.y + c.ry * 1.4) as i32 + 8 {
                match g.material_hint(x, y) {
                    Some(h) if h == g.ids.firedamp => gas += 1,
                    Some(h) if h == g.ids.coal_seam => coal += 1,
                    _ => {}
                }
            }
        }
        assert!(gas > gassy.len() * 8 && coal > gassy.len(), "firedamp {gas} cells, coal {coal} over the middles of {}", gassy.len());
        let sx = g.spawn_point().x as f32;
        let mut near: Vec<_> = gassy.iter().filter(|c| (c.x - sx).abs() < 3_000.0).collect();
        near.sort_by(|a, b| a.y.total_cmp(&b.y).reverse());
        for c in near.iter().take(3) {
            eprintln!("  firedamp from {} in a chamber at {},{} ({}x{}, {} down)", c.gas.unwrap() as i32, c.x as i32, c.y as i32, c.rx as i32, c.ry as i32, g.plan.surface_at(c.x as i32) - c.y as i32);
        }
    }

    /// Trees (the front layer's, to fell) near the spawn, seed by seed
    /// (`cargo test -p platypus_worldgen trees_at_spawn -- --ignored
    /// --nocapture`).
    /// How long the chunks of a forest take to generate (`--ignored
    /// --nocapture`): the surface band 6,000 cells either side of the start.
    #[test]
    #[ignore]
    fn forest_chunks_timed() {
        let m = mats();
        let g = TerrainGen::new(3, Preset::Large, &m);
        let s = g.spawn_point();
        let (cx, cy) = (s.x.div_euclid(CHUNK), s.y.div_euclid(CHUNK));
        let mut best = f64::MAX;
        for _ in 0..3 {
            let t = std::time::Instant::now();
            let mut n = 0;
            for dx in -94..=94 {
                for dy in -1..=5 {
                    std::hint::black_box(g.generate(ChunkPos::new(cx + dx, cy + dy)));
                    n += 1;
                }
            }
            best = best.min(t.elapsed().as_secs_f64() * 1000.0 / n as f64);
        }
        eprintln!("forest chunks: {best:.3} ms a chunk; trees in the band: {}", g.plan.forest.near(s.x - 6000, s.x + 6000).len());
    }

    #[test]
    #[ignore]
    fn trees_at_spawn() {
        let m = mats();
        let mut counts = Vec::new();
        let only: Option<u64> = std::env::var("PLATYPUS_TREESEED").ok().and_then(|v| v.parse().ok());
        for seed in (1..=24u64).filter(|s| only.is_none_or(|o| o == *s)) {
            let g = TerrainGen::new(seed, Preset::Large, &m);
            let x = g.spawn_point().x;
            let n = |r: i32| g.plan.forest.near(x - r, x + r).len();
            counts.push((seed, n(300), n(600)));
        }
        for (seed, a, b) in &counts {
            eprintln!("seed {seed:>3}: {a:>2} trees within 300 of the spawn, {b:>2} within 600");
        }
        eprintln!("none within 300: {} of {}", counts.iter().filter(|c| c.1 == 0).count(), counts.len());
    }

    /// How much of the rock each ore is, by band, and iron's first 600
    /// cells (where its window starts): numbers to tune `minerals::rules`
    /// by (`cargo test -p platypus_worldgen ore_densities -- --ignored
    /// --nocapture`).
    #[test]
    #[ignore]
    fn ore_densities() {
        use std::collections::BTreeMap;
        let m = mats();
        let g = TerrainGen::new(5, Preset::Large, &m);
        let names = ["coal", "copper_ore", "iron_ore", "silver_ore", "gold_ore", "mithril_ore"];
        let ids: Vec<MaterialId> = names.iter().map(|n| m.expect_id(n)).collect();
        let iron_top = minerals::rules(&g.plan, &m).0[2].window.1;
        let (mut rock, mut found, mut top_rock, mut top_iron) = (BTreeMap::new(), BTreeMap::new(), 0u32, 0u32);
        for x in (0..g.plan.width).step_by(23) {
            for y in (g.plan.band_span(Band::Deep).0..g.plan.band_span(Band::Underground).1).step_by(7) {
                let here = g.material_at(x, y);
                if here == MaterialId::AIR || !matches!(m.phys(here).kind, platypus_sim::Kind::Static | platypus_sim::Kind::Powder) {
                    continue;
                }
                let band = g.plan.band_at(y).name();
                *rock.entry(band).or_insert(0u32) += 1;
                if let Some(i) = ids.iter().position(|&id| id == here) {
                    *found.entry((band, names[i])).or_insert(0u32) += 1;
                }
                if (iron_top - 600..=iron_top).contains(&y) {
                    top_rock += 1;
                    top_iron += u32::from(here == ids[2]);
                }
            }
        }
        for ((band, name), n) in &found {
            eprintln!("{band:>12} {name:>12} {:.2}%", *n as f32 * 100.0 / rock[band] as f32);
        }
        eprintln!("iron in its first 600 cells: {:.2}%", top_iron as f32 * 100.0 / top_rock.max(1) as f32);
    }

    /// Crypts stand on level ground with no tree in their ruin; chunks report
    /// each chest and guard exactly once.
    #[test]
    fn crypts_are_sited_and_rasterised_whole() {
        use std::collections::HashSet;
        let m = mats();
        let g = TerrainGen::new(1, Preset::Small, &m);
        let crypts: Vec<_> = g.plan.structures.list.iter().filter(|s| s.kind == structures::StructureKind::Crypt).collect();
        assert!(crypts.len() >= 2, "a small world has crypts ({})", crypts.len());
        for c in crypts {
            let ruin = &c.pieces[0];
            let (x0, _, x1, _) = ruin.bbox();
            assert!((ruin.y + BLOCK - g.surface_at(c.site.0)).abs() <= BLOCK, "the ruin's floor is the ground");
            // (A neighbour's crown may reach over it.)
            assert!(g.plan.forest.near(x0, x1).iter().all(|t| t.x < x0 - 12 || t.x > x1 + 12), "no tree grows in the ruin at {}", c.site.0);
            let (bx0, by0, bx1, by1) = c.bbox();
            let (lo, hi) = (CellPos::new(bx0, by0).chunk(), CellPos::new(bx1, by1).chunk());
            let (mut chests_seen, mut spawns) = (Vec::new(), Vec::new());
            for cy in lo.y..=hi.y {
                for cx in lo.x..=hi.x {
                    for (p, what) in g.generate_with_spawns(ChunkPos::new(cx, cy)).1 {
                        match what {
                            Spawn::Chest => chests_seen.push(p),
                            Spawn::Creature(_) => spawns.push(p),
                            Spawn::Prop(_) | Spawn::Keeper(_) | Spawn::Station(_) | Spawn::Hanging(..) | Spawn::Drifter(..) => {}
                        }
                    }
                }
            }
            let chests: usize = c.pieces.iter().map(|p| p.blocks_of(Glyph::Chest).count()).sum();
            // (Cave chests can turn up in the crypt's chunks too.)
            let placed = chests_seen.iter().filter(|p| c.pieces.iter().any(|piece| piece.blocks_of(Glyph::Chest).any(|(x, y)| (x + BLOCK, y) == (p.x, p.y)))).count();
            assert_eq!(placed, chests, "each chest reported once");
            // (Its heart's kept by one: a Fallen Templar.)
            let guards: usize = c.pieces.iter().map(|p| p.blocks_of(Glyph::Spawn).count() + p.blocks_of(Glyph::Boss).count()).sum();
            assert_eq!(spawns.len(), guards, "each guard reported once");
            assert_eq!(spawns.iter().collect::<HashSet<_>>().len(), guards, "no guard twice");
        }
    }

    /// Deep lakes keep a chest on their bed, under water.
    #[test]
    fn deep_lakes_hide_a_chest() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let sunken: Vec<_> = g.plan.structures.list.iter().filter(|s| s.kind == structures::StructureKind::Sunken).collect();
        assert!(sunken.len() >= 3, "{} lake chests", sunken.len());
        for s in sunken {
            let (x, bed) = s.site;
            assert!(g.plan.water_at(x).is_some_and(|w| w > bed + 30), "deep water over the chest at {x}");
            let piece = &s.pieces[0];
            let feet = CellPos::new(piece.x + BLOCK, piece.y);
            assert!(g.generate_with_spawns(feet.chunk()).1.contains(&(feet, Spawn::Chest)), "the chest is on the bed at {x}");
        }
    }

    /// Along the tunnels, as generated, there's room for the player (a
    /// 11 × 29 box within a few cells of the path; ledges take half the width
    /// at some heights).
    #[test]
    fn the_player_fits_through_the_tunnels() {
        use platypus_sim::Kind;
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let solid = |x: i32, y: i32| {
            let k = m.phys(g.material_at(x, y)).kind;
            matches!(k, Kind::Static | Kind::Powder)
        };
        let (mut checked, mut blocked) = (0, Vec::new());
        for t in g.plan.caves.tunnels.iter().filter(|t| !t.crevice()).step_by(11).take(160) {
            for &(px, py) in &t.points[1..t.points.len() - 1] {
                let (x, y) = (px as i32, py as i32);
                // (Structures and chasms are their own business.)
                if g.plan.structures.glyph_at(x, y).is_some() || g.plan.chasm_at(x, y) || y >= g.surface_at(x) - 30 {
                    continue;
                }
                checked += 1;
                let fits = (-12..=12).any(|dx| (-15..=3).any(|dy| (0..11).all(|bx| (0..29).all(|by| !solid(x + dx + bx - 5, y + dy + by - 14)))));
                if !fits {
                    blocked.push((x, y));
                }
            }
        }
        assert!(checked > 500, "{checked} points");
        assert!(blocked.len() * 100 <= checked, "the player fits along the tunnels: blocked at {} of {checked}: {:?}", blocked.len(), &blocked[..blocked.len().min(8)]);
    }

    /// Each underground biome is there and dressed: fungal soil and sprouts
    /// and giant mushrooms, crystals, toxic crust and acid.
    #[test]
    fn underground_biomes_are_dressed() {
        use std::collections::HashMap;
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let mut seen: HashMap<caves::Zone, Vec<MaterialId>> = HashMap::new();
        for a in &g.plan.caves.areas {
            let mut found = Vec::new();
            for k in 0..120 {
                let (x, y) = (a.x + a.rx * 0.8 * ((k * 37 % 120) as f32 / 60.0 - 1.0), a.y + a.ry * 0.8 * ((k * 17 % 120) as f32 / 60.0 - 1.0));
                let pos = CellPos::new(x as i32, y as i32).chunk();
                let (c, _) = g.generate_with_spawns(pos);
                found.extend(c.cells().iter().map(|c| c.material));
                found.extend(c.background().iter().map(|c| c.material));
            }
            found.sort();
            found.dedup();
            seen.entry(a.zone).or_default().extend(found);
        }
        let has = |z: caves::Zone, name: &str| seen.get(&z).is_some_and(|v| v.contains(&m.expect_id(name)));
        for (zone, names) in [
            (caves::Zone::Fungal, ["fungal_soil", "glowcap", "mushroom_cap", "mushroom_gills", "mushroom_glow", "fungus_shelf", "glow_vine"].as_slice()),
            (caves::Zone::Crystal, ["crystal"].as_slice()),
            (caves::Zone::Toxic, ["toxic_crust", "acid"].as_slice()),
        ] {
            for n in names {
                assert!(has(zone, n), "{} have {n}", zone.name());
            }
        }
    }

    /// No rock floats in the caves: in windows of generated chunks, solid
    /// pieces that touch nothing (not the window's edge, not another piece)
    /// are counted; there are next to none.
    #[test]
    fn no_rock_floats_in_the_caves() {
        for preset in [Preset::Medium, Preset::Large] {
            no_rock_floats_in(preset);
        }
    }

    fn no_rock_floats_in(preset: Preset) {
        use platypus_sim::Kind;
        let m = mats();
        let g = TerrainGen::new(1, preset, &m);
        let solid = |c: Cell| matches!(m.phys(c.material).kind, Kind::Static | Kind::Powder);
        let mut floating = Vec::new();
        let areas: Vec<(i32, i32)> = g.plan.caves.areas.iter().map(|a| (a.x as i32, a.y as i32)).chain([(24_000, 16_500), (24_000, 11_400), (18_000, 5_250)]).collect();
        for (x, y) in areas {
            let c0 = CellPos::new(x, y).chunk();
            const R: i32 = 3;
            let w = (2 * R + 1) * CHUNK;
            let mut grid = vec![false; (w * w) as usize];
            for cy in -R..=R {
                for cx in -R..=R {
                    let ch = g.generate(ChunkPos::new(c0.x + cx, c0.y + cy));
                    for ly in 0..CHUNK {
                        for lx in 0..CHUNK {
                            let (gx, gy) = ((cx + R) * CHUNK + lx, (cy + R) * CHUNK + ly);
                            grid[(gy * w + gx) as usize] = solid(ch.get(lx as usize, ly as usize));
                        }
                    }
                }
            }
            let mut seen = vec![false; grid.len()];
            for start in 0..grid.len() {
                if !grid[start] || seen[start] {
                    continue;
                }
                let (mut stack, mut size, mut edge) = (vec![start], 0, false);
                seen[start] = true;
                while let Some(i) = stack.pop() {
                    size += 1;
                    let (px, py) = (i as i32 % w, i as i32 / w);
                    edge |= px == 0 || py == 0 || px == w - 1 || py == w - 1;
                    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let (qx, qy) = (px + dx, py + dy);
                        if qx >= 0 && qy >= 0 && qx < w && qy < w {
                            let q = (qy * w + qx) as usize;
                            if grid[q] && !seen[q] {
                                seen[q] = true;
                                stack.push(q);
                            }
                        }
                    }
                }
                if !edge {
                    let (px, py) = (start as i32 % w, start as i32 / w);
                    floating.push(((c0.x - R) * CHUNK + px, (c0.y - R) * CHUNK + py, size));
                    if (6..2000).contains(&size) && std::env::var("DUMP").is_ok() {
                        let mut out = String::new();
                        for qy in (py - 5..py + 75).rev() {
                            for qx in px - 30..px + 30 {
                                let q = (qy * w + qx) as usize;
                                out.push(if qx < 0 || qy < 0 || qx >= w || qy >= w { ' ' } else if qx == px && qy == py { '@' } else if grid[q] { '#' } else { '.' });
                            }
                            out.push('\n');
                        }
                        eprintln!("piece at {:?}:\n{out}", ((c0.x - R) * CHUNK + px, (c0.y - R) * CHUNK + py));
                    }
                }
            }
        }
        // Small pieces (specks, cut-off stalactites, crystals whose wall is
        // gone): none. Big masses of rock between caves (thousands of cells)
        // can stand free, like boulders in a cavern.
        // (A rare speck is let be: about one in three places looked at;
        // PLAN, known issues.)
        let small: Vec<_> = floating.iter().filter(|f| f.2 < 2_250).collect();
        let looked = g.plan.caves.areas.len() + 3;
        assert!(small.len() * 3 <= looked, "{}: {} small pieces of rock floating in {looked} places: {:?}", preset.name(), small.len(), &small[..small.len().min(10)]);
    }

    /// A giant mushroom stands on the floor, and cut through its stem it
    /// comes down like a tree (a body), leaving nothing hanging.
    #[test]
    fn a_cut_mushroom_falls_like_a_tree() {
        use platypus_sim::{World, WorldEdit};
        use std::sync::Arc;
        let m = Arc::new(mats());
        // (The first of a few reference worlds with lone tall parasols: a
        // rare mushroom elsewhere is held up by a shelf grown from the wall:
        // PLAN, known issues. One world's caves alone change with every
        // change to the land above.)
        let pick = |g: &TerrainGen| -> Vec<caves::Mushroom> {
            g.plan
            .caves
            .chambers
            .iter()
            .flat_map(|c| c.mushrooms.iter().copied())
            .filter(|s| s.species == caves::Species::Parasol && s.top - s.foot > 75.0 && s.lean.abs() < 9.0 && g.rooted((s.x as i32, s.foot as i32 + 14)))
            // (On rock as generated: a tunnel under its foot isn't what this
            // is about.)
            .filter(|s| g.material_at(s.x as i32, s.foot as i32 + 14) != MaterialId::AIR)
            // (Alone: no other mushroom within reach of its stem.)
            .filter(|s| g.plan.caves.chambers.iter().flat_map(|c| &c.mushrooms).filter(|o| (o.x - s.x).abs() < 60.0 && (o.foot - s.foot).abs() < 120.0).count() == 1)
            .take(3)
            .collect()
        };
        let (g, parasols) = (1..=6).map(|seed| TerrainGen::new(seed, Preset::Medium, &m)).map(|g| { let p = pick(&g); (g, p) }).find(|(_, p)| !p.is_empty()).expect("a parasol to fell");
        let stem = m.expect_id("mushroom_stem");
        for s in parasols {
            let (x, floor) = (s.x as i32, s.foot as i32 + 15);
            // It stands on its floor: the cell under its foot of stem is rock.
            assert!(g.material_at(x, floor - 1) != MaterialId::AIR, "the mushroom at {x} stands on the floor");
            let mut w = World::new(1, m.clone());
            w.set_climate(g.climate());
            let (cx, cy) = (x.div_euclid(CHUNK), floor.div_euclid(CHUNK));
            for dy in -2..=3 {
                for dx in -3..=3 {
                    w.insert_chunk(g.generate(ChunkPos::new(cx + dx, cy + dy)));
                }
            }
            assert_eq!(w.get_bg(CellPos::new(x, floor + 18)).map(|c| c.material), Some(stem), "its stem at {x}");
            w.apply_edit(&WorldEdit::Dig { center: CellPos::new(x, floor + 18), radius: s.stem as i32 + 6, max_hardness: 200 });
            if w.bodies().is_empty() {
                for y in (floor + 18..s.top as i32 + 6).step_by(3) {
                    let row: String = (x - 12..=x + 12)
                        .map(|xx| {
                            let p = CellPos::new(xx, y);
                            let f = w.get(p).map(|c| c.material).unwrap_or(MaterialId::AIR);
                            let b = w.get_bg(p).map(|c| c.material).unwrap_or(MaterialId::AIR);
                            if f != MaterialId::AIR { 'F' } else if b == stem { 'S' } else if b == MaterialId::AIR { '.' } else if m.phys(b).kind == platypus_sim::Kind::Plant { 'p' } else { 'w' }
                        })
                        .collect();
                    eprintln!("{y}: {row}");
                }
            }
            assert!(!w.bodies().is_empty(), "the mushroom at {x} came down");
        }
    }

    /// Water runs over each column as (start, end, level), left to right.
    fn lakes(p: &WorldPlan) -> Vec<(i32, i32, i32)> {
        let mut out = Vec::new();
        let mut x = 0;
        while x < p.width {
            match p.water_at(x) {
                Some(level) => {
                    let start = x;
                    while x < p.width && p.water_at(x) == Some(level) {
                        x += 1;
                    }
                    out.push((start, x, level));
                }
                None => x += 1,
            }
        }
        out
    }

    #[test]
    fn oceans_at_both_ends_and_held_lakes_inland() {
        for preset in [Preset::Medium, Preset::Large] {
            oceans_and_lakes(preset);
        }
    }

    fn oceans_and_lakes(preset: Preset) {
        let m = mats();
        let g = TerrainGen::new(1, preset, &m);
        let p = g.plan();
        assert_eq!(p.water_at(15), Some(p.sea_level), "an ocean on the left");
        assert_eq!(p.water_at(p.width - 15), Some(p.sea_level), "and on the right");
        let inland: Vec<_> = lakes(p).into_iter().filter(|&(a, b, _)| p.biome_at(a) != Biome::Ocean && p.biome_at(b - 1) != Biome::Ocean).collect();
        assert!(inland.len() >= 3, "lakes inland ({})", inland.len());
        assert!(inland.iter().any(|&(a, b, _)| b - a > 700), "at least one big one: {inland:?}");
        for (a, b, level) in inland {
            // Held: the ground either side reaches the water line, so it's
            // asleep on load, not pouring away.
            assert!(p.surface_at(a - 1) >= level && p.surface_at(b) >= level, "lake {a}..{b} at {level} spills");
            // Frozen exactly where it's freezing. (Checked in the reference
            // world: elsewhere a crypt's ruin can stand in a lake's shallows:
            // PLAN, known issues.)
            let x = (a + b) / 2;
            if preset == Preset::Medium {
                let expect = if p.climate.ambient(x, level - 1) <= 0 { m.expect_id("ice") } else { m.expect_id("water") };
                assert_eq!(g.material_at(x, level - 1), expect, "lake at {x}");
            }
        }
    }

    #[test]
    fn high_peaks_are_snowy() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let p = g.plan();
        let (peaks_floor, _) = p.band_span(Band::Peaks);
        assert!((0..p.width).any(|x| p.surface_at(x) > peaks_floor + 900), "mountains rise well into the peaks band");
        // Where it's well below freezing and not steep, the ground is snow.
        let cold: Vec<i32> = (0..p.width)
            .filter(|&x| p.climate.ambient(x, p.surface_at(x)) <= -5 && (p.surface_at(x + 6) - p.surface_at(x - 6)).abs() <= 6)
            .filter(|&x| p.water_at(x).is_none()) // (a frozen lake's bed is sand)
            .filter(|&x| !p.chasm_at(x, p.surface_at(x) - 1)) // (a chasm's mouth is air)
            .filter(|&x| !p.structures.near_column(x, 375) && !p.sites.near_column(x, 24)) // (a castle's or site's footprint)
            .collect();
        assert!(cold.len() > 150, "some cold, gentle ground ({})", cold.len());
        let snow = m.expect_id("snow");
        let snowy = cold.iter().filter(|&&x| g.material_at(x, p.surface_at(x) - 1) == snow).count();
        assert!(snowy * 10 >= cold.len() * 9, "{snowy} of {} cold, gentle columns are snow", cold.len());
    }

    /// The great islands: many, some wide enough for a castle, a wood and
    /// a lake; their lakes held in, each with a spring open to the sky.
    #[test]
    fn space_is_full_of_asteroids() {
        let m = mats();
        let t = std::time::Instant::now();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let p = g.plan();
        let rocks = p.asteroids.rocks();
        let of = |k: space::Kind| rocks.iter().filter(|r| r.kind == k).count();
        let big = rocks.iter().filter(|r| r.r > 60.0).count();
        eprintln!("{} asteroids (planned with the rest in {:?}): {} stony, {} metal, {} icy, {} sunstone; {big} over 120 across; space {}..{}", rocks.len(), t.elapsed(), of(space::Kind::Stony), of(space::Kind::Metal), of(space::Kind::Icy), of(space::Kind::Sunstone), p.asteroids.floor, p.asteroids.top);
        assert!(rocks.len() > 3_000 && big > 20, "{} asteroids, {big} big", rocks.len());
        for k in [space::Kind::Stony, space::Kind::Metal, space::Kind::Icy, space::Kind::Sunstone] {
            assert!(of(k) > 50, "{k:?}: {}", of(k));
        }
        assert!(rocks.iter().all(|r| r.y as f32 - r.r > p.asteroids.floor as f32 && (r.y as f32) < p.asteroids.top as f32 - 400.0), "all in space, clear of the top");
        // What's in them: a stony one's middle is rock under a skin of
        // dust; a metal one's heart starmetal; a sunstone one glitters.
        let (regolith, starmetal, solarite) = (m.expect_id("regolith"), m.expect_id("starmetal_ore"), m.expect_id("solarite_ore"));
        let count = |r: &space::Asteroid, mat: MaterialId| {
            let n = r.r as i32;
            (-n..=n).flat_map(|dy| (-n..=n).map(move |dx| (r.x + dx, r.y + dy))).filter(|&(x, y)| g.material_at(x, y) == mat).count()
        };
        let pick = |k: space::Kind| rocks.iter().filter(|r| r.kind == k && r.r > 25.0).take(3).collect::<Vec<_>>();
        for r in pick(space::Kind::Stony) {
            assert!(count(r, regolith) > 0 && count(r, MaterialId::AIR) < (r.r * r.r * 2.4) as usize, "a stony rock at {},{} r {}: dust on it, mostly rock", r.x, r.y, r.r);
        }
        for r in pick(space::Kind::Metal) {
            assert!(count(r, starmetal) > (r.r * r.r) as usize / 2, "a metal rock's starmetal heart at {},{}", r.x, r.y);
        }
        for r in pick(space::Kind::Sunstone) {
            assert!(count(r, solarite) > (r.r * r.r) as usize / 4, "a sunstone rock's solarite at {},{}", r.x, r.y);
        }
        // A chunk of space makes quickly.
        let r = rocks.iter().find(|r| r.r > 40.0).unwrap();
        let t = std::time::Instant::now();
        let c = g.generate(ChunkPos::new(r.x.div_euclid(CHUNK), r.y.div_euclid(CHUNK)));
        eprintln!("a chunk through a rock made in {:?}", t.elapsed());
        assert!(c.cells().iter().filter(|c| !c.is_air()).count() > 1_000, "the chunk through it holds rock");
    }

    #[test]
    fn great_islands_hold_a_lake_and_a_waterfall() {
        let m = mats();
        let t = std::time::Instant::now();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let p = g.plan();
        let widths: Vec<i32> = p.islands.iter().map(|i| i.w).collect();
        let great = widths.iter().filter(|&&w| w >= 840).count();
        eprintln!("{} islands (planned in {:?}), {great} great; widths {:?}; {} drifters", p.islands.len(), t.elapsed(), widths, p.drifters.len());
        assert!(p.islands.len() >= 70 && great >= 10, "{} islands, {great} great", p.islands.len());
        let (water, spring) = (m.expect_id("water"), m.expect_id("spring"));
        let mut lakes = 0;
        for i in p.islands.iter().filter(|i| i.w >= 840) {
            let cells = |c: IslandCell| (0..i.w).flat_map(|x| (0..i.h).map(move |y| (i.x0 + x, i.y0 + y))).filter(move |&(x, y)| i.at(x, y) == c);
            let wet: Vec<(i32, i32)> = cells(IslandCell::Water).collect();
            if wet.is_empty() {
                continue;
            }
            lakes += 1;
            // Held: nothing open beside or under its water.
            for &(x, y) in &wet {
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1)] {
                    let n = i.at(x + dx, y + dy);
                    assert!(!matches!(n, IslandCell::None | IslandCell::Cave), "the lake at {x},{y} leaks into {:?} at {},{}", n, x + dx, y + dy);
                }
            }
            assert!(matches!(g.material_at(wet[0].0, wet[0].1), w if w == water || w == m.expect_id("ice")), "the lake at {:?} is {}", wet[0], m.def(g.material_at(wet[0].0, wet[0].1)).name);
            // Its spring, open to the sky on its outer side.
            let springs: Vec<(i32, i32)> = cells(IslandCell::Spring).collect();
            assert!(!springs.is_empty(), "the island at {} has a lake and no spring", i.x0);
            assert!(springs.iter().any(|&(x, y)| i.at(x - 1, y) == IslandCell::None || i.at(x + 1, y) == IslandCell::None), "the spring at {:?} is walled in", springs[0]);
            assert_eq!(g.material_at(springs[0].0, springs[0].1), spring);
        }
        assert!(lakes * 2 >= great, "{lakes} lakes on {great} great islands");
    }

    /// Drifters about the islands: a few each, small, aerolite in them,
    /// made as cells, and each reported once (its corner's chunk) for the
    /// game to take over.
    #[test]
    fn drifters_float_about_the_islands() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let p = g.plan();
        let n = p.drifters.len();
        eprintln!("{n} drifters about {} islands", p.islands.len());
        assert!(n >= p.islands.len() * 3 / 2, "{n} drifters about {} islands", p.islands.len());
        let aero = m.expect_id("aerolite_ore");
        // (None among an island's trees.)
        for d in &p.drifters {
            for i in p.islands.iter().filter(|i| d.x0 <= i.x0 + i.w && d.x0 + d.w >= i.x0) {
                assert!(d.y0 > i.y0 + i.h + 140 || d.y0 + d.h < i.y0, "the drifter at {},{} is among the trees of the island at {},{}", d.x0, d.y0, i.x0, i.y0);
            }
        }
        for d in p.drifters.iter().take(20) {
            let cells = (d.x0..d.x0 + d.w).flat_map(|x| (d.y0..d.y0 + d.h).map(move |y| (x, y))).filter(|&(x, y)| g.material_at(x, y) != MaterialId::AIR).count();
            let ore = (d.x0..d.x0 + d.w).flat_map(|x| (d.y0..d.y0 + d.h).map(move |y| (x, y))).filter(|&(x, y)| g.material_at(x, y) == aero).count();
            assert!(cells > 40 && ore * 6 > cells, "the drifter at {},{}: {cells} cells, {ore} aerolite", d.x0, d.y0);
            let at = CellPos::new(d.x0, d.y0);
            let spawns = g.generate_with_spawns(at.chunk()).1;
            assert_eq!(spawns.iter().filter(|(p, s)| *p == at && matches!(s, Spawn::Drifter(..))).count(), 1, "the drifter at {},{} reported", d.x0, d.y0);
        }
    }

    #[test]
    fn sky_islands_float_green_with_trees() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let p = g.plan();
        assert!(p.islands.len() >= 6, "{} islands", p.islands.len());
        let (grass, snow) = (m.expect_id("grass"), m.expect_id("snow"));
        // (Through the whole sky, the lowest just over the peaks: some under
        // the sky band's floor, all well clear of the ground.)
        let (sky_floor, _) = p.band_span(Band::Sky);
        assert!(p.islands.iter().any(|i| i.y0 < sky_floor) && p.islands.iter().any(|i| i.y0 > sky_floor + 2_000), "islands low and high");
        for i in &p.islands {
            let ground = (i.x0..i.x0 + i.w).map(|x| p.surface_at(x)).max().unwrap_or(0);
            assert!(i.y0 > ground + 250, "island at {} floats clear of the ground ({} over it)", i.x0, i.y0 - ground);
            // (Grassy, or, over the cold lands, snowy: the air up there is
            // as warm as the land's below it; one over the edge of the cold
            // lands is some of each.)
            // (Right at freezing, either: its top isn't level, and a cell
            // up is a little colder.)
            let top = |x: i32, got: MaterialId| match p.climate.ambient(x, i.y0 + i.h) {
                t if t < 0 => got == snow,
                0..=1 => got == snow || got == grass,
                _ => got == grass,
            };
            let green = (i.x0..i.x0 + i.w).filter(|&x| i.top_at(x).is_some_and(|t| top(x, g.material_at(x, t - 1)))).count();
            assert!(green as i32 > i.w / 2, "island at {} isn't grassy or snowy as its air is ({green} of {})", i.x0, i.w);
        }
        assert!(p.island_forest.len() >= p.islands.len(), "trees on them ({})", p.island_forest.len());
        // (Scarred by old lightning: fulgurite down from their tops.)
        let glass = m.expect_id("fulgurite");
        let scarred = p.islands.iter().filter(|i| (i.x0..i.x0 + i.w).any(|x| (i.y0..i.y0 + i.h).any(|y| g.material_at(x, y) == glass))).count();
        assert!(scarred * 10 >= p.islands.len() * 9, "{scarred} of {} islands scarred by lightning", p.islands.len());
    }

    /// Drying: water stood on the ground where the seed put none goes from
    /// the top down, more of it the longer it's been, sooner on earth than
    /// on stone; water poured on purpose stays, and so does the seed's own.
    #[test]
    fn stray_water_dries_from_the_top_and_poured_water_stays() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Medium, &m);
        let s = g.spawn_point();
        let none = |_: i32| None;
        let water = m.expect_id("water");
        let stone = m.expect_id("stone");
        // Three columns of water 12 deep on the ground: on a slab of soil
        // laid under it, on one of stone, and poured (kept). (A chunk by the
        // start with its ground low enough in it.)
        let top = |c: &Chunk, lx: i32| (0..CHUNK).rev().find(|&ly| !c.get(lx as usize, ly as usize).is_air());
        let pos = (-3..3)
            .map(|k| CellPos::new(s.x, s.y + k * CHUNK).chunk())
            .find(|&p| {
                let c = g.generate(p);
                [10, 30, 50].iter().all(|&lx| top(&c, lx).is_some_and(|y| (2..CHUNK - 16).contains(&y)))
            })
            .expect("a chunk with ground low in it by the start");
        let mut c = g.generate(pos);
        let ground = |c: &Chunk, lx: i32| top(c, lx).expect("ground in the chunk");
        let soil = m.expect_id("soil");
        let put = |c: &mut Chunk, lx: i32, slab: MaterialId, kept: bool| -> i32 {
            let mut y = ground(c, lx) + 1;
            c.set(lx as usize, y as usize, Cell::new(slab, 0));
            y += 1;
            for k in 0..12 {
                let mut w = Cell::new(water, 0);
                if kept {
                    w.marks |= platypus_sim::cell::marks::KEPT;
                }
                c.set(lx as usize, (y + k) as usize, w);
            }
            y + 11
        };
        let water_top = put(&mut c, 10, soil, false);
        put(&mut c, 30, stone, false);
        put(&mut c, 50, soil, true);
        let left = |h: &Healed, lx: i32| 12 - h.dried.iter().filter(|p| p.x - pos.origin().x == lx).count() as i32;
        let h = g.heal(&c, &Healing { days: 0.0, tree: &none, judge: false, cooled: false, scorched: None, dry: 0.0 }).unwrap();
        assert!(h.dried.is_empty() && h.stray == 24, "none dried yet, 24 stray: {} dried, {} stray", h.dried.len(), h.stray);
        let h = g.heal(&c, &Healing { days: 0.0, tree: &none, judge: false, cooled: false, scorched: None, dry: 0.5 }).unwrap();
        let (earth, slab, kept) = (left(&h, 10), left(&h, 30), left(&h, 50));
        assert!(earth < slab && slab < 12 && kept == 12, "half a day: on earth {earth} left, on stone {slab}, poured {kept}");
        // (From the top: what dried is the column's top cells.)
        let mut ys: Vec<i32> = h.dried.iter().filter(|p| p.x - pos.origin().x == 10).map(|p| p.y - pos.origin().y).collect();
        ys.sort_unstable();
        assert!(ys.last() == Some(&water_top) && ys.windows(2).all(|w| w[1] == w[0] + 1), "dried from the top: {ys:?} (its top {water_top})");
        let h = g.heal(&c, &Healing { days: 0.0, tree: &none, judge: false, cooled: false, scorched: None, dry: 3.0 }).unwrap();
        assert!(left(&h, 10) == 0 && left(&h, 30) == 0 && left(&h, 50) == 12, "three days: all of it but the poured");
    }

    /// Healroot grows on cave floors, deep down, now and then; picked, a
    /// little of it is back by half a day, all of it in two (from the
    /// ground up, a row a pass).
    #[test]
    fn healroot_grows_in_caves_and_back_where_picked() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Medium, &m);
        let s = g.spawn_point();
        let none = |_: i32| None;
        let herb = m.expect_id("healroot");
        let herbs = |c: &Chunk| (0..CHUNK).flat_map(|y| (0..CHUNK).map(move |x| (x, y))).filter(|&(x, y)| c.get(x as usize, y as usize).material == herb).count();
        let mut found = 0;
        let mut pos = None;
        for cx in -6..6 {
            // (Deep enough to find one whatever the caves under the start
            // are like: canon42's wider tunnels moved the one that was in
            // the top 9.)
            for cy in 1..18 {
                let p = ChunkPos::new(s.chunk().x + cx, s.chunk().y - cy);
                let n = herbs(&g.generate(p));
                found += n;
                if n >= 6 && pos.is_none() {
                    pos = Some(p);
                }
            }
        }
        let pos = pos.unwrap_or_else(|| panic!("a chunk with healroot under the start ({found} cells in all)"));
        assert!(found < 2000, "now and then, not everywhere: {found} cells in 204 chunks");
        let mut c = g.generate(pos);
        let had = herbs(&c);
        // Every sprig on it picked.
        for y in 0..CHUNK as usize {
            for x in 0..CHUNK as usize {
                if c.get(x, y).material == herb {
                    c.set(x, y, Cell::AIR);
                }
            }
        }
        let heal = |c: &Chunk, days: f32| g.heal(c, &Healing { days, tree: &none, judge: false, cooled: false, scorched: None, dry: 0.0 }).unwrap();
        let back = |h: &Healed| h.edits.iter().filter(|(_, _, cell)| cell.material == herb).count();
        assert_eq!(back(&heal(&c, 0.0)), 0, "nothing back at once");
        let early = back(&heal(&c, 0.5));
        let mut late = c;
        for _ in 0..HERB.len() {
            for (p, _, cell) in heal(&late, 2.0).edits {
                let (lx, ly) = (p.x - pos.origin().x, p.y - pos.origin().y);
                late.set(lx as usize, ly as usize, cell);
            }
        }
        assert!(early < had / 2, "half a day: a little back ({early} of {had})");
        assert_eq!(herbs(&late), had, "two days: all of it back");
    }

    /// Healing (the world clock's regrowth): a chunk as the seed made it has
    /// nothing to heal; burnt, its tree is found hurt and nothing grows
    /// back at once; days later (the tree regrowing, grown), it heals whole
    /// and then rests.
    #[test]
    fn nature_heals_toward_the_seed() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Medium, &m);
        let s = g.spawn_point();
        let t = g.plan.forest.near(s.x - 900, s.x + 900).into_iter().find(|t| t.bbox.3 - t.base > 60).expect("a tree near the start");
        let pos = CellPos::new(t.x, t.base + 18).chunk();
        let none = |_: i32| None;
        let pristine = g.generate(pos);
        let h = g.heal(&pristine, &Healing { days: 0.0, tree: &none, judge: true, cooled: true, scorched: None, dry: 0.0 }).unwrap();
        assert!(h.edits.is_empty() && h.sudden.is_empty() && h.hurt_trees.is_empty() && h.unhealed == 0, "as made, nothing to heal: {h:?}");

        // Burnt: the trees to charcoal, the grass to soil.
        let (charcoal, soil, grass) = (m.expect_id("charcoal"), m.expect_id("soil"), m.expect_id("grass"));
        let trees = ["wood", "leaves", "needles", "dark_leaves", "leafy_wood", "needle_wood", "dark_leafy_wood", "birch_wood", "birch_leaves", "birch_leafy_wood"].map(|n| m.expect_id(n));
        let mut c = g.generate(pos);
        let mut burnt = 0;
        for ly in 0..CHUNK as usize {
            for lx in 0..CHUNK as usize {
                if trees.contains(&c.get_bg(lx, ly).material) {
                    c.set_bg(lx, ly, Cell::new(charcoal, 0));
                    burnt += 1;
                }
                if c.get(lx, ly).material == grass {
                    c.set(lx, ly, Cell::new(soil, 0));
                }
            }
        }
        // (Enough to call it a tree: the world near the start moves when
        // structures change size.)
        assert!(burnt > 150, "the chunk had trees ({burnt} cells)");
        let h = g.heal(&c, &Healing { days: 0.0, tree: &none, judge: true, cooled: false, scorched: None, dry: 0.0 }).unwrap();
        assert!(h.hurt_trees.contains(&t.x), "the burnt tree is found: {:?}", h.hurt_trees);
        assert!(h.edits.is_empty() && h.unhealed > 0, "nothing grows back at once");

        // Five days on, the tree regrown (a new one): whole, then at rest.
        let regrown = |x: i32| h.hurt_trees.contains(&x).then_some((1.0, 1));
        for pass in 0..3 {
            let h = g.heal(&c, &Healing { days: 5.0, tree: &regrown, judge: false, cooled: false, scorched: None, dry: 0.0 }).unwrap();
            if h.edits.is_empty() {
                assert_eq!(h.unhealed, 0);
                let back = (0..CHUNK as usize).flat_map(|y| (0..CHUNK as usize).map(move |x| (x, y))).filter(|&(x, y)| trees.contains(&c.get_bg(x, y).material)).count();
                assert!(back > burnt / 4, "the trees are back ({back} cells, {burnt} burnt)");
                assert!((0..CHUNK as usize).flat_map(|y| (0..CHUNK as usize).map(move |x| (x, y))).all(|(x, y)| c.get(x, y).material != soil || pristine.get(x, y).material == soil), "the grass is back");
                return;
            }
            assert!(pass < 2, "healing settles");
            let o = pos.origin();
            for (p, back, cell) in h.edits {
                let (lx, ly) = ((p.x - o.x) as usize, (p.y - o.y) as usize);
                if back { c.set_bg(lx, ly, cell) } else { c.set(lx, ly, cell) }
            }
        }
    }

    /// A wildfire's scar (the world clock's, where no one was): as it would
    /// be by now, the same however often it's asked; days on, healed.
    #[test]
    fn a_wildfire_scar_heals_like_a_burn() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Medium, &m);
        let s = g.spawn_point();
        // (The chunk the ground under the spawn is in: the spawn itself,
        // two cells over it, may be in the one above.)
        let pos = CellPos::new(s.x, s.y - 4).chunk();
        let pristine = g.generate(pos);
        let none = |_: i32| None;
        let grass = m.expect_id("grass");
        let count = |c: &Chunk, id: MaterialId| (0..CHUNK as usize).flat_map(|y| (0..CHUNK as usize).map(move |x| (x, y))).filter(|&(x, y)| c.get(x, y).material == id).count();
        let apply = |c: &mut Chunk, h: Healed| {
            let o = pos.origin();
            for (p, back, cell) in h.edits {
                let (lx, ly) = ((p.x - o.x) as usize, (p.y - o.y) as usize);
                if back { c.set_bg(lx, ly, cell) } else { c.set(lx, ly, cell) }
            }
        };
        assert!(count(&pristine, grass) > 20, "grass at the start");
        let mut c = g.generate(pos);
        let fresh = Healing { days: 0.0, tree: &none, judge: false, cooled: false, scorched: Some(0.05), dry: 0.0 };
        let h = g.heal(&c, &fresh).unwrap();
        assert!(h.unhealed > 0);
        apply(&mut c, h);
        assert!(count(&c, grass) * 10 < count(&pristine, grass), "the grass burnt: {} of {}", count(&c, grass), count(&pristine, grass));
        assert!(count(&c, m.expect_id("ash")) > 0, "ash lying");
        let h = g.heal(&c, &fresh).unwrap();
        assert!(h.edits.is_empty(), "the same scar when asked again ({} edits)", h.edits.len());
        let later = Healing { scorched: Some(3.0), ..fresh };
        // (Tall grass grows back a row a pass: its height's worth, the
        // tallest's.)
        for _ in 0..GRASS_MOST {
            let h = g.heal(&c, &later).unwrap();
            apply(&mut c, h);
        }
        for name in ["grass", "soil", "ash", "tall_grass"] {
            let id = m.expect_id(name);
            assert_eq!(count(&c, id), count(&pristine, id), "healed: {name}");
        }
    }

    /// The start is a plain: round the spawn, at every size, the ground
    /// rolls gently (rises and dips, not a table; never steep over a
    /// stretch: easy walking), and it's dry.
    #[test]
    fn the_start_is_a_plain() {
        let m = mats();
        for preset in Preset::ALL {
            let g = TerrainGen::new(1, preset, &m);
            let (x0, x1, level) = g.plan.plain;
            let s = g.spawn_point();
            assert!((x0..=x1).contains(&s.x), "{preset:?}: the spawn ({}) on the plain ({x0}..{x1})", s.x);
            let worst = (x0..=x1).map(|x| (g.plan.surface_at(x) - level).abs()).max().unwrap();
            let steep = (x0..x1 - 30).map(|x| (g.plan.surface_at(x + 30) - g.plan.surface_at(x)).abs()).max().unwrap();
            eprintln!("{preset:?}: a plain {} wide at {level}, rolling at most {worst}, at most {steep} over 30 cells", x1 - x0);
            assert!(worst <= 90, "{preset:?}: the plain rolls {worst} cells from its level");
            assert!(steep <= 12, "{preset:?}: {steep} cells up or down over 30: too steep for a plain");
            if preset != Preset::Small {
                assert!(worst >= 8, "{preset:?}: the plain rolls only {worst}: a table");
            }
            let wet: Vec<i32> = (x0..=x1).filter(|&x| g.plan.water_at(x).is_some()).collect();
            // (Dry but for its pond: one stretch of water, no more than
            // 230 across, well away from where the player wakes.)
            assert!(!wet.is_empty(), "{preset:?}: the meadow has its pond");
            let (w0, w1) = (wet[0], wet[wet.len() - 1]);
            let mid = (x0 + x1) / 2;
            assert!(wet.len() as i32 == w1 - w0 + 1 && w1 - w0 <= 230, "{preset:?}: one pond, not {} wet columns over {w0}..{w1}", wet.len());
            assert!((w0 - mid).abs().min((w1 - mid).abs()) > (x1 - x0) / 20, "{preset:?}: the pond ({w0}..{w1}) is away from the spawn ({mid})");
        }
    }

    /// The village stands on the plain beside the spawn: its people and
    /// its stations, in the medium and large worlds (the small one's plain
    /// has room for a house or two).
    #[test]
    fn a_village_by_the_spawn() {
        // (Not in the world for now.)
        if !crate::plan::VILLAGE {
            return;
        }
        let m = mats();
        for preset in [Preset::Medium, Preset::Large] {
            let g = TerrainGen::new(1, preset, &m);
            let v = g.plan.structures.list.iter().find(|s| s.kind == StructureKind::Village).expect("a village");
            let (x0, _, x1, _) = v.bbox();
            let (p0, p1, _) = g.plan.plain;
            assert!(x0 > g.spawn_point().x && x0 >= p0 && x1 <= p1, "{preset:?}: the village ({x0}..{x1}) on the plain ({p0}..{p1}), right of the spawn");
            // (Keepers: one killed comes back, as a lair's do.)
            let people: Vec<&str> = v.spawns.iter().filter_map(|s| if let Spawn::Keeper(k) = s.2 { Some(k) } else { None }).collect();
            let stations = v.spawns.iter().filter(|s| matches!(s.2, Spawn::Station(_))).count();
            assert_eq!(people, ["guide", "smith", "healer", "merchant"], "{preset:?}");
            assert_eq!(stations, 3, "{preset:?}: an anvil, a furnace, a workbench");
            // Every one of them stands in the open, on the floor.
            for &(x, y, _) in &v.spawns {
                assert_eq!(g.material_at(x, y), MaterialId::AIR, "{preset:?}: open where one stands ({x}, {y})");
                assert_ne!(g.material_at(x, y - 1), MaterialId::AIR, "{preset:?}: a floor under ({x}, {y})");
            }
            // And the spawn's chunk gives them to the game.
            let mut found = 0;
            for cx in x0.div_euclid(CHUNK)..=x1.div_euclid(CHUNK) {
                for cy in (v.site.1 - 96).div_euclid(CHUNK)..=(v.site.1 + 96).div_euclid(CHUNK) {
                    found += g.generate_with_spawns(ChunkPos::new(cx, cy)).1.iter().filter(|(_, s)| matches!(s, Spawn::Keeper(_) | Spawn::Station(_))).count();
                }
            }
            assert_eq!(found, 7, "{preset:?}: each reported once, by its chunk");
        }
    }

    #[test]
    fn spawn_is_dry_plain_ground() {
        let m = mats();
        for preset in [Preset::Small, Preset::Large] {
            let g = TerrainGen::new(1, preset, &m);
            let s = g.spawn_point();
            assert_eq!(g.plan().biome_at(s.x), Biome::Plains);
            assert!(g.plan().water_at(s.x).is_none());
            assert_eq!(g.material_at(s.x, s.y), MaterialId::AIR);
            assert_ne!(g.material_at(s.x, s.y - 3), MaterialId::AIR, "standing on ground");
        }
    }

    #[test]
    fn acid_pools_away_from_the_grottos_sit_in_acid_proof_crust() {
        let m = mats();
        // (The medium world: the small one has too few chambers to count on.)
        let g = TerrainGen::new(1, Preset::Medium, &m);
        let crust = m.expect_id("toxic_crust");
        let pools: Vec<_> = g.plan.caves.chambers.iter().filter(|c| c.zone.is_none() && matches!(c.pool, Some((caves::Pool::Acid, _)))).collect();
        assert!(pools.len() >= 3, "acid pools outside the toxic grottos: {}", pools.len());
        let mut looked = 0;
        for c in pools.iter().take(8) {
            let Some((_, level)) = c.pool else { continue };
            // Down from the pool's middle: acid, then (where the rock
            // starts) crust.
            let x = c.x as i32;
            let below = (0..(c.ry * 2.0) as i32).map(|d| level as i32 - 1 - d).map(|y| g.material_at(x, y)).find(|&mm| mm != m.expect_id("acid") && mm != MaterialId::AIR);
            // (One with a tunnel coming up into it right under its middle
            // has no rock there to line: the next.)
            if below == Some(g.ids.water) {
                continue;
            }
            assert_eq!(below, Some(crust), "the acid at ({x}, {level}) lies on crust");
            looked += 1;
        }
        assert!(looked >= 3, "{looked} acid pools looked at");
    }

    #[test]
    fn miners_left_camps_and_explosives_in_the_caves() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Small, &m);
        let (a, b) = (g.plan.band_span(Band::Underground), g.plan.band_span(Band::Deep));
        let (lo, hi) = (a.0.min(a.1).min(b.0).min(b.1), a.0.max(a.1).max(b.0).max(b.1));
        let mut props: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        let mut chunks = 0;
        let (mut depots, mut safe, mut lit) = (0, 0, 0);
        for cx in (0..g.plan.width / CHUNK).step_by(1) {
            for cy in (lo / CHUNK..hi / CHUNK).step_by(1) {
                chunks += 1;
                let spawns = g.generate_with_spawns(ChunkPos::new(cx, cy)).1;
                let has = |k: &'static str| spawns.iter().any(|(_, w)| *w == Spawn::Prop(k));
                let charges = ["mine_cart", "tnt_barrel", "dynamite"].into_iter().filter(|&k| has(k)).count();
                if charges > 1 {
                    assert!(has("mine_cart") || has("tnt_barrel") && has("dynamite"));
                    depots += 1;
                }
                if has("mine_lantern") {
                    lit += 1;
                }
                if spawns.iter().any(|(_, w)| matches!(w, Spawn::Station("ore_cart" | "crate"))) && !g.plan.sites.has_in_chunk(cx, cy) {
                    assert_eq!(charges, 0);
                    safe += 1;
                }
                for (_, what) in spawns {
                    if let Spawn::Prop(kind) = what {
                        *props.entry(kind).or_default() += 1;
                    }
                }
            }
        }
        eprintln!("{chunks} chunks: {props:?}, {safe} safe camps, {lit} lit, {depots} depots");
        assert!(safe > 0 && lit > 0 && depots < safe);
        assert!(props.get("tnt_barrel").copied().unwrap_or(0) + props.get("dynamite").copied().unwrap_or(0) >= 1);

        // A flat test floor still has occasional full depots, including
        // charges placed across the chunk boundary.
        let mut cells = vec![Cell::AIR; (CHUNK * CHUNK) as usize];
        let mut rng = Rng::seeded(&[727]);
        let mut full = 0;
        let mut seen = [0; 4];
        let pos = ChunkPos::new(4, (a.0 + a.1) / (2 * CHUNK));
        for v in &mut cells[..CHUNK as usize] {
            *v = m.spawn(g.ids.stone, &mut rng);
        }
        for _ in 0..2000 {
            let camp = g.mine_camp(pos, &cells, &mut rng);
            let Some(&(p, what)) = camp.first() else { continue };
            if p.x - pos.origin().x < 20 { continue; }
            let n = camp.iter().filter(|(_, v)| matches!(v, Spawn::Prop("mine_cart" | "tnt_barrel" | "dynamite"))).count();
            match what {
                Spawn::Station("crate") => seen[0] += 1,
                Spawn::Station("ore_cart") => seen[1] += 1,
                Spawn::Prop("tnt_barrel" | "dynamite") => seen[2] += 1,
                Spawn::Prop("mine_cart") => seen[3] += 1,
                _ => unreachable!(),
            }
            if n > 1 {
                if what == Spawn::Prop("mine_cart") {
                    full += 1;
                } else {
                    assert_eq!(what, Spawn::Prop("tnt_barrel"));
                    assert_eq!(n, 2);
                }
            }
        }
        assert!(seen[0] > seen[1] && seen[1] > seen[2] && seen[2] > seen[3] && full > 0, "{seen:?} with {full} chains");
    }

    /// Boulder traps hang in the tunnels (the medium world): so many, each
    /// written as it should be (a rope up to rock, the boulder under it,
    /// the plate or the wire on the floor), whichever chunk it's in.
    #[test]
    fn boulder_traps_hang_in_the_tunnels() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Medium, &m);
        let (a, b) = (g.plan.band_span(Band::Underground), g.plan.band_span(Band::Deep));
        let (lo, hi) = (a.0.min(a.1).min(b.0).min(b.1), a.0.max(a.1).max(b.0).max(b.1));
        let (rope, boulder, wire, plate) = (m.expect_id("rope"), m.expect_id("boulder"), m.expect_id("tripwire"), m.expect_id("pressure_plate"));
        let traps: Vec<Trap> = (lo / TRAP_GRID..hi / TRAP_GRID).flat_map(|gy| (0..g.plan.width / TRAP_GRID).map(move |gx| (gx, gy))).filter_map(|(gx, gy)| g.trap_at(gx, gy)).collect();
        let plates = traps.iter().filter(|t| t.plate).count();
        eprintln!("{} boulder traps ({plates} plates)", traps.len());
        assert!(traps.len() >= 20 && plates >= 5 && traps.len() - plates >= 5, "{} traps, {plates} plates", traps.len());
        let cell = |x: i32, y: i32| {
            let p = CellPos::new(x, y);
            let c = g.generate(p.chunk());
            let (lx, ly) = p.local();
            c.get(lx, ly).material
        };
        for t in traps.iter().take(6) {
            assert_eq!(cell(t.cx, t.by + TRAP_R + 1), rope, "a rope over the boulder at {}", t.cx);
            assert_eq!(cell(t.cx, t.by), boulder, "the boulder at {}", t.cx);
            assert_eq!(cell(t.cx, t.by + TRAP_R + 2), g.material_at(t.cx, t.by + TRAP_R + 2), "the rope hangs from rock");
            // Nothing touches it but the rope, even at a corner (or it's
            // held when the rope goes).
            for y in t.by - TRAP_R..=t.by + TRAP_R {
                for x in t.cx - TRAP_R..=t.cx + TRAP_R {
                    if cell(x, y) != boulder {
                        continue;
                    }
                    for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                        let n = cell(x + dx, y + dy);
                        assert!(n == MaterialId::AIR || n == boulder || n == rope, "the boulder at {} touches {n:?} at ({}, {})", t.cx, x + dx, y + dy);
                    }
                }
            }
            let trigger = if t.plate { cell(t.cx, t.ly - 1) } else { cell(t.cx, t.ly) };
            assert_eq!(trigger, if t.plate { plate } else { wire }, "what springs it, under it");
        }
    }

    /// Caves open in the hillsides: at the foot of a steep bank, a way in
    /// under the hill on foot (open at its mouth, roofed with rock a little
    /// way in), most of them on down to a chamber.
    #[test]
    fn caves_open_in_the_hillsides() {
        let m = mats();
        for seed in [1u64, 3] {
            let g = TerrainGen::new(seed, Preset::Large, &m);
            let p = g.plan();
            // (The start caverns' own ways up begin at the ground: these, a
            // cave's half height over it.)
            let mouths: Vec<&caves::Tunnel> = p.caves.tunnels.iter().filter(|t| t.joins.is_none() && t.width >= caves::MIN_TUNNEL && t.points.len() >= 3 && t.points[0].1 > p.surface_at(t.points[0].0 as i32) as f32 + 12.0 && (t.points[1].1 - t.points[0].1).abs() < (t.points[1].0 - t.points[0].0).abs()).collect();
            assert!(mouths.len() >= 20, "seed {seed}: {} caves in the hillsides", mouths.len());
            let mut deep = 0;
            for t in &mouths {
                let (out, mid) = (t.points[0], t.points[1]);
                let (ox, oy) = (out.0 as i32, out.1 as i32);
                assert!((ox - p.width / 2).abs() > 375, "seed {seed}: none in the spawn's meadow ({ox})");
                // Its mouth: open, at the ground (no more than a step up
                // into it, nor a drop).
                assert_eq!(g.material_at(ox, oy), MaterialId::AIR, "seed {seed}: the mouth at {ox},{oy} is open: {} (the ground planned at {}, structure near {}, rugged {})", m.def(g.material_at(ox, oy)).name, p.surface_at(ox), p.structures.near_column(ox, 100), p.rugged_at(ox));
                let Some(floor) = (0..40).find(|d| g.material_at(ox, oy - d) != MaterialId::AIR) else {
                    panic!("seed {seed}: no ground under the mouth at {ox},{oy}: the ground's planned at {} there, {} and {} 12 either side; rugged {:.2}", p.surface_at(ox), p.surface_at(ox - 12), p.surface_at(ox + 12), p.rugged_at(ox));
                };
                assert!(floor <= t.width as i32 / 2 + 12, "seed {seed}: the mouth at {ox} is {floor} over its floor");
                // Half way in: open still, and rock over it.
                let (mx, my) = (mid.0 as i32, mid.1 as i32);
                assert_eq!(g.material_at(mx, my), MaterialId::AIR, "seed {seed}: the cave at {ox} is open inside");
                assert!(p.surface_at(mx) > my + t.width as i32 / 2 + 3, "seed {seed}: the cave at {ox} is roofed inside ({} over its middle)", p.surface_at(mx) - my);
                deep += (t.points.len() > 3) as usize;
            }
            assert!(deep * 2 > mouths.len(), "seed {seed}: {deep} of {} go on down to a chamber", mouths.len());
            println!("seed {seed}: {} caves in the hillsides, {deep} on down to a chamber", mouths.len());
        }
    }

    /// No shaft runs from the surface straight down to the deep: the way
    /// down is by caves.
    #[test]
    fn no_chasm_opens_the_land() {
        let m = mats();
        for seed in [1, 3] {
            let g = TerrainGen::new(seed, Preset::Large, &m);
            assert!(g.plan().chasms.is_empty(), "{} chasms", g.plan().chasms.len());
        }
    }

    #[test]
    fn each_band_has_its_rock_and_the_underworld_a_lava_sea() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let p = g.plan();
        let share = |band: Band, id: MaterialId| {
            let (lo, hi) = p.band_span(band);
            let cells: Vec<MaterialId> = (0..400).map(|k| g.material_at(3_000 + k * 107, lo + (k * 37) % (hi - lo))).collect();
            cells.iter().filter(|&&c| c == id).count() as f32 / cells.len() as f32
        };
        assert!(share(Band::Underground, m.expect_id("stone")) > 0.4);
        assert!(share(Band::Deep, m.expect_id("slate")) > 0.4);
        let (lo, hi) = p.band_span(Band::Underworld);
        // The sea is flat (asleep on load) and a vault opens over it.
        let level = (lo as f64 + (hi - lo) as f64 * 0.2).floor() as i32;
        let lava = m.expect_id("lava");
        let seas = (0..200).map(|k| 1_500 + k * 225).filter(|&x| g.material_at(x, level - 1) == lava).count();
        assert!(seas > 120, "lava sea under most of the world ({seas} of 200)");
        assert!((0..200).map(|k| 1_500 + k * 225).all(|x| g.material_at(x, level) != lava), "flat at {level}");
        let open = (0..200).map(|k| 1_500 + k * 225).filter(|&x| g.material_at(x, level + 120) == MaterialId::AIR).count();
        assert!(open > 120, "a vault over it ({open} of 200)");
    }

    #[test]
    fn some_cavern_chambers_are_flooded() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let p = g.plan();
        let (lo, hi) = p.band_span(Band::Caverns);
        let water = m.expect_id("water");
        let (mut wet, mut open) = (0, 0);
        for x in (2_550..46_500).step_by(146) {
            for y in (lo..hi).step_by(80) {
                match g.material_at(x, y) {
                    id if id == water => wet += 1,
                    MaterialId::AIR => open += 1,
                    _ => {}
                }
            }
        }
        assert!(open > 1_500 && wet > 200, "caverns: {open} open, {wet} flooded samples");
    }

    #[test]
    fn cave_camps_do_not_fill_the_cistern_or_mine() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let site = g.plan.sites.list.iter().find(|s| s.kind == sites::SiteKind::HauntedMansion).unwrap();
        for y in [50, 118, 504] {
            let lo = CellPos::new(site.x0 + 1000, site.y0 + y).chunk();
            let hi = CellPos::new(site.x0 + 1590, site.y0 + y).chunk();
            for cx in lo.x..=hi.x {
                let (_, spawns) = g.generate_with_spawns(ChunkPos::new(cx, lo.y));
                for (p, what) in spawns {
                    if matches!(what, Spawn::Chest | Spawn::Prop(_)) {
                        assert!(site.spawns.contains(&(p.x, p.y, what)), "extra {what:?} at {p:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn chests_sit_on_cave_floors_with_room() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let (lo, _) = g.plan().band_span(Band::Deep);
        let (_, hi) = g.plan().band_span(Band::Underground);
        let (w, h) = CHEST_SIZE;
        let (mut chunks, mut chests) = (0, 0);
        for cx in (45..720).step_by(10) {
            for cy in (lo / CHUNK..hi / CHUNK).step_by(13) {
                let (c, spawns) = g.generate_with_spawns(ChunkPos::new(cx, cy));
                chunks += 1;
                let o = c.pos.origin();
                let at = |x: i32, y: i32| {
                    let (lx, ly) = (x - o.x, y - o.y);
                    if (0..CHUNK).contains(&lx) && (0..CHUNK).contains(&ly) { c.get(lx as usize, ly as usize).material } else { MaterialId::AIR }
                };
                for (feet, what) in spawns {
                    if what != Spawn::Chest || g.plan.structures.glyph_at(feet.x, feet.y).is_some() {
                        continue; // (a structure's)
                    }
                    chests += 1;
                    let x0 = feet.x - w / 2;
                    assert!((0..h).all(|dy| (0..w).all(|dx| at(x0 + dx, feet.y + dy) == MaterialId::AIR)), "room for a chest at {feet:?}");
                    assert!((0..w).filter(|&dx| at(x0 + dx, feet.y - 1) != MaterialId::AIR).count() >= (w * 3 / 4) as usize, "on a floor at {feet:?}");
                }
            }
        }
        // Roughly one in a hundred and ten underground chunks.
        println!("{chests} chests in {chunks} chunks");
        assert!(chests * 340 > chunks && chests * 45 < chunks, "{chests} chests in {chunks} chunks");
    }


    #[test]
    fn the_tundra_is_a_snowy_pine_forest() {
        let m = mats();
        for preset in [Preset::Medium, Preset::Large] {
            // Every tundra (of a few worlds: one's may lie where the woods
            // thin): all pines, a forest of them over them all.
            let (mut pines, mut across) = (0, 0);
            for seed in [1, 2, 3] {
                let p = WorldPlan::new(seed, preset);
                for (x0, x1, _) in p.regions().into_iter().filter(|r| r.2 == Biome::Tundra) {
                    // (Well inside it: its cold comes on over its border, as
                    // wide as biomes blend.)
                    let trees: Vec<_> = p.forest.near(x0 + 1_000, x1 - 1_000).into_iter().filter(|t| t.x >= x0 + 1_000 && t.x <= x1 - 1_000).collect();
                    pines += trees.iter().filter(|t| t.species.needled() && t.snowy).count();
                    across += (x1 - x0 - 2_000).max(0) as usize;
                    assert!(trees.iter().all(|t| t.species.needled()), "{}: no broadleaves in the cold at {x0}", preset.name());
                }
            }
            assert!(across > 0, "{}: a tundra", preset.name());
            // (Seven per 1 500 cells: eight, less the trees that would
            // stand over a cave's mouth and are left out.)
            assert!(pines * 1_500 >= across * 5, "{}: a forest: {pines} snowy pines over {across} cells", preset.name());
        }
        let _ = m;
    }

    /// The start valley: a plain round the spawn, a forest of the start's
    /// trees one side, a deep forest the other; shallow caverns under it,
    /// each a start lair of its side (not all the same), each with a chest
    /// on its floor.
    #[test]
    fn the_start_valley_has_its_woods_and_caverns() {
        let m = mats();
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/data/lairs.ron")).expect("lairs.ron");
        let defs = lairs::parse(&text).expect("lairs parse");
        for seed in [1, 7] {
            let g = TerrainGen::new(seed, Preset::Large, &m).with_lairs(&defs, &m);
            let v = g.plan.start;
            let middle = |(a, b): (i32, i32)| (a + b) / 2;
            assert_eq!(g.plan.biome_at(middle(v.plain)), Biome::Plains);
            assert_eq!(g.plan.biome_at(middle(v.dark)), Biome::DeepForest);
            assert_eq!(g.plan.biome_at(middle(v.light)), Biome::Forest);
            assert!(v.plain.0 <= g.spawn_point().x && g.spawn_point().x <= v.plain.1, "the spawn on the plain");
            let starts: Vec<usize> = g.plan.caves.chambers.iter().enumerate().filter(|(_, c)| c.start).map(|(i, _)| i).collect();
            assert!(starts.len() >= 6, "{} start caverns", starts.len());
            let mut kinds = Vec::new();
            for &i in &starts {
                let c = &g.plan.caves.chambers[i];
                let (span0, span1) = v.span();
                assert!((span0..span1).contains(&(c.x as i32)), "cavern {i} under the valley");
                let depth = g.plan.surface_at(c.x as i32) as f32 - (c.y + c.ry);
                assert!((30.0..300.0).contains(&depth), "cavern {i} shallow ({depth:.0} under)");
                let k = g.lair_of[i].expect("each start cavern is a lair's") as usize;
                let side = defs[k].start.expect("a start lair");
                let dark = ((c.x as i32 - g.plan.width / 2).signum()) == v.dark_side();
                assert!(side == lairs::Side::Any || (side == lairs::Side::Dark) == dark, "{}: on the {} side", defs[k].name, if dark { "dark" } else { "light" });
                assert!(g.lair_chest(i).is_some(), "{}'s chest has a floor", defs[k].name);
                kinds.push(k);
            }
            kinds.sort();
            kinds.dedup();
            assert!(kinds.len() >= 4, "{} kinds of start lair", kinds.len());
        }
    }

    #[test]
    fn the_deep_forest_is_wide_and_grows_giants_at_its_heart() {
        // (The medium world gives the start valley its dark wood out of
        // its land: its other deep forest may be one region.)
        for (preset, wide) in [(Preset::Medium, 5_000), (Preset::Large, 7_500)] {
            deep_forest_is_wide(&WorldPlan::new(1, preset), wide);
        }
    }

    /// Its widest deep forest (regions side by side are one forest).
    fn deep_forest_is_wide(p: &WorldPlan, wide: i32) {
        let mut forests: Vec<(i32, i32)> = Vec::new();
        for (a, b, _) in p.regions().into_iter().filter(|r| r.2 == Biome::DeepForest) {
            match forests.last_mut() {
                Some(f) if f.1 == a => f.1 = b,
                _ => forests.push((a, b)),
            }
        }
        let (x0, x1) = forests.into_iter().max_by_key(|(a, b)| b - a).expect("a deep forest");
        assert!(x1 - x0 >= wide, "wide enough to get lost in ({} cells)", x1 - x0);
        let (w, mid) = ((x1 - x0) / 5, (x0 + x1) / 2);
        let heart = p.forest.near(mid - w / 2, mid + w / 2);
        let edge = p.forest.near(x0, x0 + w);
        let avg = |ts: &[&flora::Tree]| ts.iter().map(|t| t.height as f32).sum::<f32>() / ts.len().max(1) as f32;
        assert!(heart.iter().filter(|t| t.species == flora::Species::Elder).count() * 2 > heart.len(), "elders at the heart");
        // (How big its kind grows there is what the forest decides; how tall
        // each tree then comes out is its own luck, and an edge is a handful
        // of trees: so the first by a margin, the second only not the other
        // way round.)
        let grows = |ts: &[&flora::Tree]| ts.iter().map(|t| t.grow).sum::<f32>() / ts.len().max(1) as f32;
        assert!(grows(&heart) > grows(&edge) * 1.12, "grows bigger toward the heart: {:.2} vs {:.2}", grows(&heart), grows(&edge));
        assert!(avg(&heart) > avg(&edge), "taller toward the heart: {:.0} vs {:.0}", avg(&heart), avg(&edge));
    }

    #[test]
    fn the_mountain_range_has_several_snowy_peaks() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        let p = g.plan();
        // (Its widest range.)
        let (x0, x1, _) = p.regions().into_iter().filter(|r| r.2 == Biome::Mountains).max_by_key(|r| r.1 - r.0).expect("a range");
        // Peaks: local maxima over ±450 cells, 1 800+ above sea level.
        let peaks: Vec<i32> = (x0..x1)
            .step_by(30)
            .filter(|&x| p.surface_at(x) > p.sea_level + 1_800 && (x - 450..=x + 450).step_by(30).all(|q| p.surface_at(q) <= p.surface_at(x)))
            .collect();
        assert!(peaks.len() >= 4, "{} peaks: {peaks:?}", peaks.len());
        let snow = m.expect_id("snow");
        // (A castle on a summit isn't snow.)
        for &x in peaks.iter().filter(|&&x| !p.structures.near_column(x, 375)) {
            let top = (p.surface_at(x) - 90..p.surface_at(x) + 90).rev().find(|&y| g.material_at(x, y) != MaterialId::AIR).unwrap();
            let white = (-60..=60).filter(|&d| g.material_at(x + d, (top - 600..top + 120).rev().find(|&y| g.material_at(x + d, y) != MaterialId::AIR).unwrap_or(top)) == snow).count();
            assert!(white > 60, "peak at {x} is snowy ({white} of 121 columns)");
        }
    }

    #[test]
    fn has_sky_ground_and_bedrock() {
        let m = mats();
        let g = TerrainGen::new(1, Preset::Large, &m);
        // On gentle ground (the spawn's), not a mountain face.
        let x = g.spawn_point().x;
        let s = g.surface_at(x);
        assert_eq!(g.material_at(x, s + 5), MaterialId::AIR);
        assert_ne!(g.material_at(x, s - 3), MaterialId::AIR);
        assert_eq!(g.material_at(x, 0), m.expect_id("bedrock"));
    }

    /// Leaves are held by wood within `LEAF_REACH` (through leaves); worldgen
    /// must not grow any further out, or they'd drop the first time anything
    /// near them is checked.
    #[test]
    fn generated_leaves_are_near_wood() {
        use std::collections::{HashMap, VecDeque};
        let m = mats();
        let g = TerrainGen::new(3, Preset::Large, &m);
        let (wood, leaves) = (m.expect_id("wood"), m.expect_id("leaves"));
        let mut worst = 0u32;
        // (Tall broadleaves round the start, the forest there.)
        let s = g.spawn_point().x;
        for t in g.plan.forest.near(s - 18_000, s + 18_000).into_iter().filter(|t| t.height > 165 && t.species == flora::Species::Broadleaf).take(12) {
            // The tree and every tree overlapping it: a neighbour's crown
            // reaching in is held by its own wood, which may be outside t's box.
            // (And every tree overlapping those, till there are no more: in
            // a dense wood the crowns run on from tree to tree.)
            let (mut x0, mut y0, mut x1, mut y1) = t.bbox;
            let trees = loop {
                let trees = g.plan.forest.near(x0 - 3, x1 + 3);
                let b = trees.iter().fold((x0, y0, x1, y1), |b, n| (b.0.min(n.bbox.0), b.1.min(n.bbox.1), b.2.max(n.bbox.2), b.3.max(n.bbox.3)));
                if b == (x0, y0, x1, y1) || b.2 - b.0 > 4_000 {
                    break trees;
                }
                (x0, y0, x1, y1) = b;
            };
            let at = |x: i32, y: i32| g.background_at(x, y, &trees).0;
            let mut dist: HashMap<(i32, i32), u32> = HashMap::new();
            let mut q = VecDeque::new();
            for y in y0 - 3..=y1 + 3 {
                for x in x0 - 3..=x1 + 3 {
                    if at(x, y) == wood {
                        dist.insert((x, y), 0);
                        q.push_back((x, y));
                    }
                }
            }
            while let Some((x, y)) = q.pop_front() {
                let d = dist[&(x, y)];
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let n = (x + dx, y + dy);
                    if n.0 < x0 - 3 || n.0 > x1 + 3 || n.1 < y0 - 3 || n.1 > y1 + 3 || dist.contains_key(&n) || at(n.0, n.1) != leaves {
                        continue;
                    }
                    dist.insert(n, d + 1);
                    worst = worst.max(d + 1);
                    q.push_back(n);
                }
            }
        }
        assert!(worst > 30 && worst < platypus_sim::LEAF_REACH, "farthest leaf from wood: {worst}");
    }

    /// `PLATYPUS_PROFILE=file.ppm`: the planned land in side view, at its
    /// true proportions: the ground (its biome's colour), water, the trees
    /// (a stroke each, as tall as it is). The whole world in rows, or
    /// `PLATYPUS_PROFILE_X`, `PLATYPUS_PROFILE_W` a part of it;
    /// `PLATYPUS_PROFILE_SCALE` cells to a pixel (12), `PLATYPUS_PROFILE_SEED`.
    #[test]
    fn a_profile_of_the_land() {
        let Ok(path) = std::env::var("PLATYPUS_PROFILE") else { return };
        let num = |n: &str, d: i32| std::env::var(n).ok().and_then(|s| s.parse().ok()).unwrap_or(d);
        let m = mats();
        let g = TerrainGen::new(num("PLATYPUS_PROFILE_SEED", 3) as u64, Preset::Large, &m);
        let p = &g.plan;
        let k = num("PLATYPUS_PROFILE_SCALE", 12).max(1);
        let (x0, w) = (num("PLATYPUS_PROFILE_X", 0), num("PLATYPUS_PROFILE_W", p.width));
        let row_cells = (2048 * k).min(w);
        let rows = (w + row_cells - 1) / row_cells;
        let (below, above) = (num("PLATYPUS_PROFILE_BELOW", 700), num("PLATYPUS_PROFILE_ABOVE", 3000));
        let (pw, ph) = ((row_cells / k) as usize, ((below + above) / k) as usize);
        let mut img = vec![[150u8, 190, 235]; pw * ph * rows as usize];
        let colour = |b: Biome| match b {
            Biome::Ocean => [200, 190, 140],
            Biome::Plains => [130, 190, 80],
            Biome::Forest => [70, 140, 60],
            Biome::Desert => [225, 195, 120],
            Biome::Tundra => [235, 240, 245],
            Biome::Jungle => [40, 150, 90],
            Biome::Swamp => [90, 110, 70],
            Biome::DeepForest => [30, 80, 45],
            Biome::Mountains => [130, 130, 140],
        };
        for r in 0..rows {
            let rx = x0 + r * row_cells;
            let py = |y: i32| ((p.sea_level + above - y) / k).clamp(0, ph as i32 - 1) as usize + r as usize * ph;
            for px in 0..pw {
                let x = rx + px as i32 * k;
                if x >= x0 + w {
                    break;
                }
                // (The highest and the lowest ground under this pixel.)
                let (lo, hi) = (0..k).map(|d| p.surface_at(x + d)).fold((i32::MAX, i32::MIN), |(lo, hi), h| (lo.min(h), hi.max(h)));
                if let Some(wl) = p.water_at(x) {
                    for y in py(wl)..py(lo) {
                        img[y * pw + px] = [60, 110, 200];
                    }
                }
                let c = colour(p.biome_at(x));
                for y in py(hi)..(r as usize + 1) * ph {
                    let deep = y > py(lo) + 2;
                    img[y * pw + px] = if deep { [c[0] / 2 + 30, c[1] / 2 + 30, c[2] / 2 + 30] } else { c };
                }
            }
            for t in p.forest.near(rx, rx + row_cells) {
                let px = (t.x - rx) / k;
                if px < 0 || px >= pw as i32 || t.x >= x0 + w {
                    continue;
                }
                for y in py(t.base + t.height)..py(t.base) {
                    img[y * pw + px as usize] = [20, 60, 30];
                }
            }
            // (A tick every 1 000 cells along the row's foot; the spawn's red.)
            for px in 0..pw {
                let x = rx + px as i32 * k;
                let y = (r as usize + 1) * ph - 1;
                if (x / 1000) != ((x + k) / 1000) {
                    for d in 0..4 {
                        img[(y - d) * pw + px] = [0, 0, 0];
                    }
                }
                if (x..x + k).contains(&(p.width / 2)) {
                    for d in 0..12 {
                        img[(y - d) * pw + px] = [230, 30, 30];
                    }
                }
            }
        }
        // The caves' mouths in the hillsides: a mark over each.
        let mouths: Vec<(i32, i32)> = p.caves.tunnels.iter().filter(|t| t.joins.is_none() && t.points[0].1 > p.surface_at(t.points[0].0 as i32) as f32).map(|t| (t.points[0].0 as i32, t.points[0].1 as i32)).collect();
        for &(mx, my) in &mouths {
            if mx < x0 || mx >= x0 + w {
                continue;
            }
            let (r, px) = ((mx - x0) / row_cells, ((mx - x0) % row_cells / k) as usize);
            let y = ((p.sea_level + above - my) / k).clamp(8, ph as i32 - 1) as usize + r as usize * ph;
            for d in 2..8 {
                img[(y - d) * pw + px.min(pw - 1)] = [230, 0, 200];
            }
        }
        eprintln!("profile: {} caves' mouths in the hillsides: {:?}", mouths.len(), mouths.iter().take(12).collect::<Vec<_>>());
        let mut out = format!("P6\n{} {}\n255\n", pw, ph * rows as usize).into_bytes();
        out.extend(img.iter().flatten());
        std::fs::write(&path, out).unwrap();
        // (Each region's width, and its trees to a thousand cells.)
        let regions: Vec<String> = p.regions().iter().map(|&(a, b, bi)| format!("{bi:?} {} ({:.1})", b - a, p.forest.near(a, b).iter().filter(|t| t.x >= a && t.x < b).count() as f64 * 1000.0 / (b - a) as f64)).collect();
        eprintln!("profile: {} rows of {row_cells} cells, {k} cells a pixel; regions: {}", rows, regions.join(", "));
    }

    /// `PLATYPUS_STRIP=file.ppm` (and `PLATYPUS_STRIP_SEED`, `PLATYPUS_STRIP_X`
    /// its left edge, `PLATYPUS_STRIP_W` its width in cells): a strip of the
    /// world's surface as generated, to look at (woods, mostly).
    #[test]
    fn a_strip_of_the_world() {
        use platypus_sim::World;
        use std::sync::Arc;
        let Ok(path) = std::env::var("PLATYPUS_STRIP") else { return };
        let num = |n: &str, d: i32| std::env::var(n).ok().and_then(|s| s.parse().ok()).unwrap_or(d);
        let m = Arc::new(mats());
        let g = TerrainGen::new(num("PLATYPUS_STRIP_SEED", 3) as u64, Preset::Large, &m);
        let w = num("PLATYPUS_STRIP_W", 2400);
        // (Unless told where: the nth most wooded stretch, `PLATYPUS_STRIP_N`.)
        let mut stretches: Vec<(usize, i32)> = (0..g.plan.width / w - 1).map(|k| (g.plan.forest.near(k * w, k * w + w).len(), k * w)).collect();
        stretches.sort_by_key(|s| std::cmp::Reverse(s.0));
        let x0 = num("PLATYPUS_STRIP_X", stretches[num("PLATYPUS_STRIP_N", 0) as usize].1);
        eprintln!("strip at {x0}");
        let tops: Vec<i32> = (x0..x0 + w).map(|x| g.surface_at(x)).collect();
        // (`PLATYPUS_STRIP_BELOW`: this far under its lowest ground too.)
        let (lo, hi) = (*tops.iter().min().unwrap() - num("PLATYPUS_STRIP_BELOW", 30), *tops.iter().max().unwrap() + num("PLATYPUS_STRIP_ABOVE", 290));
        let mut world = World::new(3, m.clone());
        for cy in lo.div_euclid(CHUNK)..=hi.div_euclid(CHUNK) {
            for cx in x0.div_euclid(CHUNK)..=(x0 + w).div_euclid(CHUNK) {
                world.insert_chunk(g.generate(ChunkPos::new(cx, cy)));
            }
        }
        let mut out = format!("P6\n{} {}\n255\n", w, hi - lo).into_bytes();
        for y in (lo..hi).rev() {
            for x in x0..x0 + w {
                let p = CellPos::new(x, y);
                let c = match (world.get(p), world.get_bg(p)) {
                    (Some(f), _) if !f.is_air() => m.color(f),
                    // (A cave's wall behind its air, as the game shows it: dim.)
                    (_, Some(b)) if !b.is_air() && y < g.surface_at(x) => { let c = m.color(b); [c[0] / 3, c[1] / 3, c[2] / 3, 255] }
                    (_, Some(b)) if !b.is_air() => m.color(b),
                    _ => [140, 180, 232, 255],
                };
                out.extend_from_slice(&c[..3]);
            }
        }
        std::fs::write(path, out).unwrap();
    }

    /// Felling real generated trees: each comes down as one body, and no
    /// leaf or twig is left hanging in the air afterwards.
    #[test]
    fn felled_generated_trees_leave_nothing_hanging() {
        use platypus_sim::{Kind, World, WorldEdit};
        use std::sync::Arc;
        let m = Arc::new(mats());
        let g = TerrainGen::new(3, Preset::Large, &m);
        let near = g.plan.forest.near(0, g.plan.width);
        // No wood touching another tree's wood: interlocked branches hold each
        // other up, which is right, but not what this checks.
        let wood = |t: &flora::Tree, x: i32, y: i32| matches!(t.part_at(x, y, &g.leaf_edge), Some(TreePart::Wood(_) | TreePart::Hidden(..)));
        let alone = |t: &&&flora::Tree| {
            near.iter().filter(|n| n.x != t.x && n.bbox.2 >= t.bbox.0 && n.bbox.0 <= t.bbox.2).all(|n| {
                let (x0, x1) = (t.bbox.0.max(n.bbox.0) - 1, t.bbox.2.min(n.bbox.2) + 1);
                let (y0, y1) = (t.bbox.1.max(n.bbox.1) - 1, t.bbox.3.min(n.bbox.3) + 1);
                !(x0..=x1).any(|x| (y0..=y1).any(|y| wood(t, x, y) && [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| wood(n, x + dx, y + dy))))
            })
        };
        let mut picks: Vec<&&flora::Tree> = near.iter().filter(|t| t.height > 90).filter(alone).take(5).collect();
        picks.extend(near.iter().filter(|t| t.height > 195).filter(alone).take(1));
        assert_eq!(picks.len(), 6, "five trees and a giant");
        let trees: Vec<(i32, i32, f32)> = picks.iter().map(|t| (t.x, t.base, t.girth)).collect();
        for (x, base, girth) in trees {
            let mut w = World::new(3, m.clone());
            w.set_climate(g.climate());
            let (cx, cy) = (x.div_euclid(CHUNK), base.div_euclid(CHUNK));
            for dy in -3..=6 {
                for dx in -6..=6 {
                    w.insert_chunk(g.generate(ChunkPos::new(cx + dx, cy + dy)));
                }
            }
            let (x0, y0) = ((cx - 6) * CHUNK, (cy - 3) * CHUNK);
            let (x1, y1) = ((cx + 7) * CHUNK, (cy + 7) * CHUNK);
            // Background cells not connected (by edges, through background)
            // to anything resting on solid playfield (or running out of the
            // loaded region: a neighbour's trunk may root below it).
            let hanging = |w: &World| -> Vec<CellPos> {
                let bg = |p: CellPos| w.get_bg(p).is_some_and(|b| !b.is_air());
                let anchor = |p: CellPos| w.get(p).is_some_and(|f| !f.is_air() && matches!(m.phys(f.material).kind, Kind::Static | Kind::Powder));
                let mut held = std::collections::HashSet::new();
                let mut stack: Vec<CellPos> = (x0..x1).flat_map(|x| (y0..y1).map(move |y| CellPos::new(x, y))).filter(|&p| bg(p) && (anchor(p) || p.x == x0 || p.x == x1 - 1 || p.y == y0 || p.y == y1 - 1)).collect();
                while let Some(p) = stack.pop() {
                    if !held.insert(p) {
                        continue;
                    }
                    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let q = CellPos::new(p.x + dx, p.y + dy);
                        if q.x >= x0 && q.x < x1 && q.y >= y0 && q.y < y1 && bg(q) && !held.contains(&q) {
                            stack.push(q);
                        }
                    }
                }
                (x0..x1).flat_map(|x| (y0..y1).map(move |y| CellPos::new(x, y))).filter(|&p| bg(p) && !held.contains(&p)).collect()
            };
            let before = hanging(&w);
            assert!(before.is_empty(), "worldgen: {} cells hanging, e.g. {:?}", before.len(), &before[..before.len().min(6)]);
            for _ in 0..2 {
                w.apply_edit(&WorldEdit::Dig { center: CellPos::new(x, base + 30), radius: girth as i32 + 6, max_hardness: 200 });
            }
            assert!(!w.bodies().is_empty(), "tree at {x} came down");
            for _ in 0..1_200 {
                w.step();
            }
            assert!(w.bodies().is_empty(), "it settled");
            let hanging = hanging(&w);
            assert!(hanging.is_empty(), "tree at {x}: {} cells hanging, e.g. {:?}", hanging.len(), &hanging[..hanging.len().min(6)]);
        }
    }


    /// Burning real generated trees, two of each kind: when the fire's out
    /// nothing of it is left hanging in the air, behind or in the
    /// playfield. Minutes long: run by name (`-- --ignored`).
    /// (`PLATYPUS_BURN_SHEET=dir` writes what's left of each, the hanging
    /// cells red, the playfield's pink; `PLATYPUS_BURN_ONLY=Oak` burns
    /// only those.)
    #[test]
    #[ignore]
    fn burnt_generated_trees_leave_nothing_hanging() {
        use platypus_sim::{Kind, World, WorldEdit};
        use std::sync::Arc;
        let m = Arc::new(mats());
        let g = Arc::new(TerrainGen::new(3, Preset::Large, &m));
        let near = g.plan.forest.near(0, g.plan.width);
        let mut picks: Vec<&&flora::Tree> = Vec::new();
        for t in near.iter().filter(|t| t.height > 80) {
            if picks.iter().filter(|p| p.species == t.species).count() < 2 {
                picks.push(t);
            }
        }
        let only = std::env::var("PLATYPUS_BURN_ONLY").ok();
        let trees: Vec<(i32, i32, flora::Species)> = picks.iter().map(|t| (t.x, t.base, t.species)).filter(|t| only.as_ref().is_none_or(|o| format!("{:?}_{}", t.2, t.0).contains(o.as_str()))).collect();
        let mut bad = Vec::new();
        for (x, base, species) in trees {
            let mut w = World::new(3, m.clone());
            w.set_climate(g.climate());
            let hook = g.clone();
            w.set_behind(Some(Arc::new(move |gone: &[(CellPos, u16)]| hook.behind(gone, &|_| false))));
            let (cx, cy) = (x.div_euclid(CHUNK), base.div_euclid(CHUNK));
            for dy in -3..=6 {
                for dx in -6..=6 {
                    w.insert_chunk(g.generate(ChunkPos::new(cx + dx, cy + dy)));
                }
            }
            let (x0, y0) = ((cx - 6) * CHUNK, (cy - 3) * CHUNK);
            let (x1, y1) = ((cx + 7) * CHUNK, (cy + 7) * CHUNK);
            let hanging = |w: &World| -> Vec<CellPos> {
                let bg = |p: CellPos| w.get_bg(p).is_some_and(|b| !b.is_air());
                let anchor = |p: CellPos| w.get(p).is_some_and(|f| !f.is_air() && matches!(m.phys(f.material).kind, Kind::Static | Kind::Powder));
                let mut held = std::collections::HashSet::new();
                let mut stack: Vec<CellPos> = (x0..x1).flat_map(|x| (y0..y1).map(move |y| CellPos::new(x, y))).filter(|&p| bg(p) && (anchor(p) || p.x == x0 || p.x == x1 - 1 || p.y == y0 || p.y == y1 - 1)).collect();
                while let Some(p) = stack.pop() {
                    if !held.insert(p) {
                        continue;
                    }
                    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let q = CellPos::new(p.x + dx, p.y + dy);
                        if q.x >= x0 && q.x < x1 && q.y >= y0 && q.y < y1 && bg(q) && !held.contains(&q) {
                            stack.push(q);
                        }
                    }
                }
                (x0..x1).flat_map(|x| (y0..y1).map(move |y| CellPos::new(x, y))).filter(|&p| bg(p) && !held.contains(&p)).collect()
            };
            let alight = |w: &World| (x0..x1).flat_map(|x| (y0..y1).map(move |y| CellPos::new(x, y))).filter(|&p| [w.get(p), w.get_bg(p)].iter().flatten().any(|c| c.flags & platypus_sim::cell::flags::BURNING != 0)).count();
            for dy in [14, 40] {
                w.apply_edit(&WorldEdit::Ignite { center: CellPos::new(x, base + dy), radius: 7 });
            }
            let mut ticks = 0;
            for t in 0..90_000 {
                w.step();
                ticks = t;
                if t > 600 && t % 60 == 0 && alight(&w) == 0 && w.bodies().is_empty() {
                    break;
                }
            }
            // (And what came to rest is looked at again (`RELOOK`), and
            // specks swept for, as the game does about the player.)
            for _ in 0..2_700 {
                w.sweep_specks(CellPos::new(x, base + 100), (380, 280));
                w.step();
            }
            // The playfield's solids, the same: joined to the region's edge.
            let adrift = |w: &World| -> Vec<CellPos> {
                // (Liquid too: a log afloat on a pond is where it should be.)
                let solid = |p: CellPos| w.get(p).is_some_and(|f| !f.is_air() && matches!(m.phys(f.material).kind, Kind::Static | Kind::Powder | Kind::Liquid));
                let mut held = std::collections::HashSet::new();
                let mut stack: Vec<CellPos> = (x0..x1).flat_map(|x| (y0..y1).map(move |y| CellPos::new(x, y))).filter(|&p| solid(p) && (p.x == x0 || p.x == x1 - 1 || p.y == y0 || p.y == y1 - 1)).collect();
                while let Some(p) = stack.pop() {
                    if !held.insert(p) {
                        continue;
                    }
                    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let q = CellPos::new(p.x + dx, p.y + dy);
                        if q.x >= x0 && q.x < x1 && q.y >= y0 && q.y < y1 && solid(q) && !held.contains(&q) {
                            stack.push(q);
                        }
                    }
                }
                (x0..x1).flat_map(|x| (y0..y1).map(move |y| CellPos::new(x, y))).filter(|&p| solid(p) && !held.contains(&p) && w.get(p).is_some_and(|f| m.phys(f.material).kind != Kind::Liquid)).collect()
            };
            let front = adrift(&w);
            if !front.is_empty() {
                let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
                for &p in &front {
                    let c = w.get(p).unwrap();
                    *kinds.entry(format!("{}{}", m.def(c.material).name, if c.flags & platypus_sim::cell::flags::LOOSE != 0 { "(loose)" } else { "" })).or_default() += 1;
                }
                println!("  playfield adrift: {kinds:?}, bodies {}", w.bodies().len());
                if std::env::var("PLATYPUS_BURN_WHY").is_ok() {
                    let firm: std::collections::HashSet<CellPos> = front.iter().copied().filter(|&p| w.get(p).unwrap().flags & platypus_sim::cell::flags::LOOSE == 0 && m.def(w.get(p).unwrap().material).name.contains("wood")).collect();
                    let mut under: std::collections::BTreeMap<String, usize> = Default::default();
                    for &p in &firm {
                        for (dx, dy) in [(0, -1), (1, 0), (-1, 0), (0, 1)] {
                            let q = CellPos::new(p.x + dx, p.y + dy);
                            if firm.contains(&q) { continue; }
                            let c = w.get(q).unwrap();
                            if c.is_air() { continue; }
                            *under.entry(format!("{}{}{}@{},{} life{}", m.def(c.material).name, if c.flags & platypus_sim::cell::flags::LOOSE != 0 { "(loose)" } else { "" }, if c.flags & platypus_sim::cell::flags::BURNING != 0 { "*" } else { "" }, dx, dy, c.life / 64)).or_default() += 1;
                        }
                    }
                    let (lo, hi) = (firm.iter().map(|p| p.y).min(), firm.iter().map(|p| p.y).max());
                    println!("  touching the wood adrift (y {lo:?}..{hi:?}, base {base}): {under:?}");
                }
                let wood: usize = kinds.iter().filter(|(k, _)| k.contains("wood") && !k.contains("(loose)")).map(|(_, n)| n).sum();
                if wood > 0 {
                    bad.push(format!("{species:?} at {x}: {wood} cells of wood adrift in the playfield"));
                }
            }
            let left = hanging(&w);
            println!("burnt {species:?} at {x}: out after {ticks} ticks, {} cells hanging", left.len());
            if let Ok(dir) = std::env::var("PLATYPUS_BURN_SHEET") {
                let (lo, hi, l, r) = (base - 60, base + 260, x - 300, x + 300);
                let mut out = format!("P6\n{} {}\n255\n", r - l, hi - lo).into_bytes();
                let red: std::collections::HashSet<CellPos> = left.iter().copied().collect();
                let pink: std::collections::HashSet<CellPos> = front.iter().copied().collect();
                for y in (lo..hi).rev() {
                    for x in l..r {
                        let p = CellPos::new(x, y);
                        let c = match (w.get(p), w.get_bg(p)) {
                            _ if red.contains(&p) => [255, 30, 30, 255],
                            _ if pink.contains(&p) => [255, 0, 255, 255],
                            (Some(f), _) if !f.is_air() => m.color(f),
                            (_, Some(b)) if !b.is_air() => m.color(b),
                            _ => [140, 180, 232, 255],
                        };
                        out.extend_from_slice(&c[..3]);
                    }
                }
                std::fs::write(format!("{dir}/burnt_{species:?}_{x}.ppm"), out).unwrap();
            }
            if !left.is_empty() {
                let what: Vec<String> = left.iter().map(|&p| { let b = w.get_bg(p).unwrap(); format!("{}{}@{},{}", m.def(b.material).name, if b.flags & platypus_sim::cell::flags::BURNING != 0 { "*" } else { "" }, p.x - x, p.y - base) }).collect();
                bad.push(format!("{species:?} at {x}: {what:?}"));
            }
        }
        assert!(bad.is_empty(), "left hanging: {bad:#?}");
    }

    /// A tree that burns away in front of another: that one shows where it
    /// was, as when it falls. And only once: the one burning behind it
    /// doesn't bring the first back in turn.
    #[test]
    fn a_tree_that_burns_away_leaves_the_trees_behind_it_showing() {
        use platypus_sim::World;
        use platypus_sim::cell::{flags, marks};
        use std::sync::Arc;
        let m = Arc::new(mats());
        let g = Arc::new(TerrainGen::new(3, Preset::Large, &m));
        let near = g.plan.forest.near(0, g.plan.width);
        let behind = |t: &flora::Tree, o: &flora::Tree| {
            let (x0, x1) = (t.bbox.0.max(o.bbox.0), t.bbox.2.min(o.bbox.2));
            let (y0, y1) = (t.bbox.1.max(o.bbox.1), t.bbox.3.min(o.bbox.3));
            (x0..=x1).flat_map(|x| (y0..=y1).map(move |y| (x, y))).filter(|&(x, y)| t.part_at(x, y, &g.leaf_edge).is_some() && o.part_at(x, y, &g.leaf_edge).is_some()).count()
        };
        let picks: Vec<&&flora::Tree> = near.iter().enumerate().filter(|(k, t)| t.height > 90 && near.iter().enumerate().any(|(j, o)| j != *k && (o.x - t.x).abs() < 200 && behind(t, o) > 400)).map(|(_, t)| t).collect();
        // (Three of them: those that do have some of another's cells to
        // show, once what stands before them both is reckoned.)
        let mut tried = 0;
        for t in picks {
            if tried == 3 {
                break;
            }
            let mut w = World::new(3, m.clone());
            w.set_climate(g.climate());
            let hook = g.clone();
            w.set_behind(Some(Arc::new(move |gone: &[(CellPos, u16)]| hook.behind(gone, &|_| false))));
            let (cx, cy) = (t.x.div_euclid(CHUNK), t.base.div_euclid(CHUNK));
            // (All of it and of the trees by it, on whatever slope.)
            for dy in -4..=9 {
                for dx in -7..=7 {
                    w.insert_chunk(g.generate(ChunkPos::new(cx + dx, cy + dy)));
                }
            }
            let own = |w: &World| {
                let mut own = Vec::new();
                for x in t.bbox.0..=t.bbox.2 {
                    for y in t.bbox.1..=t.bbox.3 {
                        let p = CellPos::new(x, y);
                        if w.get_bg(p).is_some_and(|b| !b.is_air() && marks::tree(b) == t.tag) && t.part_at(x, y, &g.leaf_edge).is_some() {
                            own.push(p);
                        }
                    }
                }
                own
            };
            // Where it stands in front of the others, at its last ember.
            let others: Vec<&flora::Tree> = g.trees_near(t.bbox.0, t.bbox.2).into_iter().filter(|o| o.x != t.x).collect();
            let theirs = |p: CellPos| {
                let mut tag = 0;
                g.background_of(p.x, p.y, &others, &mut tag);
                tag
            };
            let was: Vec<CellPos> = own(&w).into_iter().filter(|&p| theirs(p) != 0).collect();
            if was.len() <= 400 {
                continue;
            }
            tried += 1;
            let ember = |w: &mut World, p: CellPos| {
                let b = w.get_bg(p).unwrap();
                if !b.is_air() {
                    w.set_bg(p, Cell { flags: b.flags | flags::BURNING, life: 0, ..b });
                }
            };
            let back = |w: &World| was.iter().filter(|&&p| w.get_bg(p).is_some_and(|b| !b.is_air() && marks::tree(b) == t.tag)).count();
            was.iter().for_each(|&p| ember(&mut w, p));
            for _ in 0..8 {
                w.step();
            }
            assert_eq!(back(&w), 0, "the tree at {} burnt away there", t.x);
            // (Their wood at once, their leaves when the fire's out.)
            let wood = |p: CellPos| {
                let mut tag = 0;
                m.phys(g.background_of(p.x, p.y, &others, &mut tag).0).kind != platypus_sim::Kind::Plant
            };
            let bare = was.iter().filter(|&&p| wood(p) && w.get_bg(p).is_none_or(|b| b.is_air())).count();
            assert!(bare * 50 < was.len(), "the tree at {}: {bare} cells of wood behind it aren't there", t.x);
            // (The fire put out, or it's the whole wood's.)
            let douse = |w: &mut World| {
                w.clear_loose();
                for x in t.bbox.0 - 60..=t.bbox.2 + 60 {
                    for y in t.bbox.1 - 60..=t.bbox.3 + 60 {
                        let p = CellPos::new(x, y);
                        if let Some(b) = w.get_bg(p).filter(|b| !b.is_air()) {
                            w.set_bg(p, Cell { flags: b.flags & !flags::BURNING, heat: g.heat[b.material.0 as usize], ..b });
                        }
                        match w.get(p) {
                            Some(f) if f.material == g.ids.fire || f.material == g.ids.smoke => {
                                w.set(p, Cell::AIR);
                            }
                            Some(f) if !f.is_air() => {
                                w.set(p, Cell { flags: f.flags & !flags::BURNING, heat: g.heat[f.material.0 as usize], ..f });
                            }
                            _ => {}
                        }
                    }
                }
            };
            douse(&mut w);
            for _ in 0..600 {
                w.step();
            }
            let missing = was.iter().filter(|&&p| w.get_bg(p).is_none_or(|b| b.is_air() || marks::tree(b) != theirs(p))).count();
            // (Some of theirs hung on the burnt tree alone, and went with it:
            // more where old giants stand crown in crown.)
            assert!(missing * 16 < was.len(), "the tree at {}: of {} cells of the trees behind it, {missing} aren't there", t.x, was.len());
            // Those burn away in turn: the first, still standing all
            // about, isn't back there for it.
            was.iter().for_each(|&p| ember(&mut w, p));
            for k in 0..80 {
                for _ in 0..8 {
                    w.step();
                }
                if k == 0 {
                    douse(&mut w);
                }
                assert_eq!(back(&w), 0, "the tree at {}: its cells are back, {} ticks on", t.x, (k + 1) * 8);
            }
        }
        assert_eq!(tried, 3);
    }

    /// A big tree that comes down whole does so in its stem and its larger
    /// limbs, joined at their necks: where it lands they fold, some snap,
    /// and it comes to rest as cells again, all its wood still there (but
    /// for splinters).
    #[test]
    fn a_falling_tree_bends_at_its_limbs() {
        use platypus_sim::World;
        use std::sync::Arc;
        let m = Arc::new(mats());
        let g = Arc::new(TerrainGen::new(3, Preset::Large, &m));
        let near = g.plan.forest.near(0, g.plan.width);
        // (One in a wood, others by it. One by itself on a slope comes down
        // in a heap, and where pieces come to rest on each other in the one
        // tick, what's more than 15 cells deep in the heap is lost:
        // `World::set_down`. It was a seventh of the wood, once.)
        let elder = |t: &&&flora::Tree| t.species == flora::Species::Elder && t.height > 80;
        let t = near.iter().filter(elder).find(|t| near.iter().filter(elder).filter(|o| o.x != t.x && (o.x - t.x).abs() < 150).count() >= 2).expect("an elder in a wood");
        let mut w = World::new(3, m.clone());
        w.set_climate(g.climate());
        // (No trees shown behind it as it goes: their wood would be new.)
        let (cx, cy) = (t.x.div_euclid(CHUNK), t.base.div_euclid(CHUNK));
        for dy in -3..=6 {
            for dx in -6..=6 {
                w.insert_chunk(g.generate(ChunkPos::new(cx + dx, cy + dy)));
            }
        }
        // (Wood anywhere: standing, lying, in flight.)
        let wood = |w: &World| -> usize {
            let (x0, y0, x1, y1) = ((cx - 6) * CHUNK, (cy - 3) * CHUNK, (cx + 7) * CHUNK, (cy + 7) * CHUNK);
            let is = |c: Cell| !c.is_air() && m.phys(c.material).grows && m.phys(c.material).kind != platypus_sim::Kind::Plant;
            let cells = (x0..x1).flat_map(|x| (y0..y1).map(move |y| CellPos::new(x, y))).map(|p| w.get(p).is_some_and(is) as usize + w.get_bg(p).is_some_and(is) as usize).sum::<usize>();
            cells + w.bodies().iter().map(|b| b.loot(&m).iter().map(|(_, n)| *n as usize).sum::<usize>()).sum::<usize>()
        };
        let half = t.girth as i32 * 2 + 8;
        for y in t.base + 8..t.base + 13 {
            for dx in -half..=half {
                w.set_bg(CellPos::new(t.x + dx, y), Cell::AIR);
            }
        }
        let stood = wood(&w);
        w.loosen_background(CellPos::new(t.x, t.base + 10), half);
        let limbs = w.bodies().iter().filter(|b| b.jointed()).count();
        // (One stem: what else comes loose is a neighbour's twig that
        // hung by it, where they stand crown in crown.)
        let loose: Vec<usize> = w.bodies().iter().filter(|b| !b.jointed()).map(|b| b.loot(&m).iter().map(|(_, n)| *n as usize).sum::<usize>()).collect();
        let stem = loose.iter().copied().max().unwrap_or(0);
        assert!(stem > 1_000 && loose.iter().filter(|&&n| n * 10 > stem).count() == 1, "one stem: {loose:?}");
        assert!(limbs >= 3, "an elder has big limbs: {limbs} jointed");
        assert_eq!(wood(&w), stood, "in pieces, it's the same wood");
        let (mut folded, mut most) = (0.0f32, 0);
        let mut ticks = 0;
        while !w.bodies().is_empty() && ticks < 2_000 {
            w.step();
            ticks += 1;
            most = most.max(w.bodies().len());
            folded = w.bodies().iter().filter_map(|b| b.folded()).fold(folded, f32::max);
        }
        assert!(w.bodies().is_empty(), "it came to rest ({} bodies still in flight after {ticks} ticks)", w.bodies().len());
        assert!(folded > 0.15, "a limb folded where it landed: the most, {folded:.2} radians");
        let lies = wood(&w);
        println!("an elder of {stood} cells of wood round it: {limbs} jointed limbs, most bodies {most}, folded up to {folded:.2} rad, {} limbs snapped, at rest after {ticks} ticks with {lies} cells", w.snapped);
        assert!(lies * 100 >= stood * 97 && lies * 100 <= stood * 101, "its wood is still there: {lies} cells of {stood}");
    }

    /// `PLATYPUS_TOPPLE_FILM=dir`: real generated trees cut through at the
    /// foot (not felled with an axe: they come down whole), filmed as they
    /// fall, a frame every third tick (`topple_<kind>_<x>_<frame>.ppm`).
    /// (`PLATYPUS_TOPPLE_ONLY=Oak` for those only; `PLATYPUS_TOPPLE_PAIRS=1`
    /// picks trees whose wood touches a neighbour's.)
    /// The world has one background layer: where a tree stands in front of
    /// another, only it is stored. When it falls, the trees behind it show
    /// whole where it was (`World::set_behind`), nothing of theirs coming
    /// down with it.
    #[test]
    fn a_tree_that_falls_leaves_the_trees_behind_it_whole() {
        use platypus_sim::World;
        use std::sync::Arc;
        let m = Arc::new(mats());
        let g = Arc::new(TerrainGen::new(3, Preset::Large, &m));
        let near = g.plan.forest.near(0, g.plan.width);
        // Trees with a good deal of another behind them.
        let behind = |t: &flora::Tree, o: &flora::Tree| {
            let (x0, x1) = (t.bbox.0.max(o.bbox.0), t.bbox.2.min(o.bbox.2));
            let (y0, y1) = (t.bbox.1.max(o.bbox.1), t.bbox.3.min(o.bbox.3));
            (x0..=x1).flat_map(|x| (y0..=y1).map(move |y| (x, y))).filter(|&(x, y)| t.part_at(x, y, &g.leaf_edge).is_some() && o.part_at(x, y, &g.leaf_edge).is_some()).count()
        };
        let picks: Vec<&&flora::Tree> = near.iter().enumerate().filter(|(k, t)| t.height > 90 && near.iter().enumerate().any(|(j, o)| j != *k && (o.x - t.x).abs() < 200 && behind(t, o) > 400)).map(|(_, t)| t).take(6).collect();
        let mut felled = 0;
        for t in picks {
            let mut w = World::new(3, m.clone());
            w.set_climate(g.climate());
            let hook = g.clone();
            w.set_behind(Some(Arc::new(move |gone: &[(CellPos, u16)]| hook.behind(gone, &|_| false))));
            let (cx, cy) = (t.x.div_euclid(CHUNK), t.base.div_euclid(CHUNK));
            for dy in -4..=9 {
                for dx in -7..=7 {
                    w.insert_chunk(g.generate(ChunkPos::new(cx + dx, cy + dy)));
                }
            }
            let half = t.girth as i32 * 2 + 8;
            let cut = t.base + 8..t.base + 13;
            for y in cut.clone() {
                for dx in -half..=half {
                    w.set_bg(CellPos::new(t.x + dx, y), Cell::AIR);
                }
            }
            w.loosen_background(CellPos::new(t.x, t.base + 10), half);
            // (One this cut doesn't fell, its foot deep in a slope: the next.)
            if w.bodies().is_empty() {
                continue;
            }
            felled += 1;
            // (Its limbs are bodies joined to its stem.)
            assert_eq!(w.bodies().iter().filter(|b| !b.jointed()).count(), 1, "the tree at {} comes down, and only it", t.x);
            // Without it: what the others have, they have in the world.
            let others: Vec<&flora::Tree> = g.trees_near(t.bbox.0, t.bbox.2).into_iter().filter(|o| o.x != t.x).collect();
            let (mut theirs, mut missing) = (0, 0);
            for x in t.bbox.0..=t.bbox.2 {
                for y in (t.bbox.1..=t.bbox.3).filter(|y| !cut.contains(y)) {
                    let mut tag = 0;
                    let (want, _) = g.background_of(x, y, &others, &mut tag);
                    if tag == 0 {
                        continue;
                    }
                    theirs += 1;
                    let b = w.get_bg(CellPos::new(x, y)).unwrap();
                    missing += (b.material != want || platypus_sim::cell::marks::tree(b) != tag) as u32;
                }
            }
            assert!(theirs > 400, "the tree at {} had trees behind it: {theirs} cells", t.x);
            // (But a stray tuft of their leaves that hung by the fallen
            // one's and nothing of its own: it comes away with it.)
            assert!(missing * 50 < theirs, "the tree at {}: of {theirs} cells of the trees behind it, {missing} aren't there", t.x);
        }
        assert!(felled >= 3, "trees felled in front of others: {felled}");
    }

    #[test]
    fn a_film_of_trees_toppling() {
        use platypus_sim::{Kind, World};
        use std::sync::Arc;
        let Ok(dir) = std::env::var("PLATYPUS_TOPPLE_FILM") else { return };
        let m = Arc::new(mats());
        let g = Arc::new(TerrainGen::new(3, Preset::Large, &m));
        let near = g.plan.forest.near(0, g.plan.width);
        let pairs = std::env::var("PLATYPUS_TOPPLE_PAIRS").is_ok();
        let wood = |t: &flora::Tree, x: i32, y: i32| matches!(t.part_at(x, y, &g.leaf_edge), Some(TreePart::Wood(_) | TreePart::Hidden(..)));
        // (Their wood touching: a cell of the one beside a cell of the other.)
        let touch = |a: &flora::Tree, b: &flora::Tree| {
            let (x0, x1) = (a.bbox.0.max(b.bbox.0), a.bbox.2.min(b.bbox.2));
            let (y0, y1) = (a.bbox.1.max(b.bbox.1), a.bbox.3.min(b.bbox.3));
            (x0..=x1).any(|x| (y0..=y1).any(|y| wood(a, x, y) && (wood(b, x, y) || wood(b, x + 1, y) || wood(b, x - 1, y) || wood(b, x, y + 1) || wood(b, x, y - 1))))
        };
        let mut picks: Vec<&&flora::Tree> = Vec::new();
        for (k, t) in near.iter().enumerate().filter(|(_, t)| t.height > 90) {
            if pairs && !near.iter().enumerate().any(|(j, o)| j != k && (o.x - t.x).abs() < 200 && touch(t, o)) {
                continue;
            }
            if picks.iter().filter(|p| p.species == t.species).count() < 2 {
                picks.push(t);
            }
        }
        let only = std::env::var("PLATYPUS_TOPPLE_ONLY").ok();
        for t in picks.iter().filter(|t| only.as_ref().is_none_or(|o| format!("{:?}_{}", t.species, t.x).contains(o.as_str()))) {
            let (x, base, species) = (t.x, t.base, t.species);
            let mut w = World::new(3, m.clone());
            w.set_climate(g.climate());
            // (The trees behind it shown whole, as in the game; not, to
            // see it without.)
            if std::env::var("PLATYPUS_TOPPLE_BARE").is_err() {
                let g = g.clone();
                w.set_behind(Some(Arc::new(move |gone: &[(CellPos, u16)]| g.behind(gone, &|_| false))));
            }
            let (cx, cy) = (x.div_euclid(CHUNK), base.div_euclid(CHUNK));
            for dy in -3..=6 {
                for dx in -6..=6 {
                    w.insert_chunk(g.generate(ChunkPos::new(cx + dx, cy + dy)));
                }
            }
            let grown = |w: &World| -> usize {
                let (x0, y0, x1, y1) = ((cx - 6) * CHUNK, (cy - 3) * CHUNK, (cx + 7) * CHUNK, (cy + 7) * CHUNK);
                (x0..x1).flat_map(|x| (y0..y1).map(move |y| CellPos::new(x, y))).filter(|&p| w.get_bg(p).is_some_and(|b| !b.is_air() && m.phys(b.material).grows && m.phys(b.material).kind != Kind::Plant)).count()
            };
            let stood = grown(&w);
            let half = t.girth as i32 * 2 + 8;
            for y in base + 8..base + 13 {
                for dx in -half..=half {
                    w.set_bg(CellPos::new(x + dx, y), Cell::AIR);
                }
            }
            let t0 = std::time::Instant::now();
            w.loosen_background(CellPos::new(x, base + 10), half);
            println!("{species:?} at {x}: the cut looked at in {:?}", t0.elapsed());
            let down: usize = w.bodies().iter().map(|b| b.loot(&m).iter().map(|(_, n)| *n as usize).sum::<usize>()).sum();
            println!("{species:?} at {x}: {} bodies ({} of them jointed limbs), {down} cells of wood coming down of {stood} standing round it", w.bodies().len(), w.bodies().iter().filter(|b| b.jointed()).count());
            let (lo, hi, l, r) = (base - 40, base + 240, x - 280, x + 280);
            let (mut most, mut worst) = (0, std::time::Duration::ZERO);
            for tick in 0..720 {
                let t0 = std::time::Instant::now();
                w.step();
                worst = worst.max(t0.elapsed());
                most = most.max(w.bodies().len());
                if tick % 3 != 0 {
                    continue;
                }
                let mut out = format!("P6\n{} {}\n255\n", r - l, hi - lo).into_bytes();
                for y in (lo..hi).rev() {
                    for x in l..r {
                        let p = CellPos::new(x, y);
                        let at = [x as f32 + 0.5, y as f32 + 0.5];
                        let body = w.bodies().iter().find_map(|b| b.sample(at));
                        let c = match (w.get(p), body, w.get_bg(p)) {
                            (Some(f), _, _) if !f.is_air() => m.color(f),
                            (_, Some(b), _) => m.color(b),
                            (_, _, Some(b)) if !b.is_air() => {
                                let c = m.color(b);
                                [(c[0] as u16 * 3 / 4) as u8, (c[1] as u16 * 3 / 4) as u8, (c[2] as u16 * 3 / 4) as u8, 255]
                            }
                            _ => [140, 180, 232, 255],
                        };
                        out.extend_from_slice(&c[..3]);
                    }
                }
                for d in w.particles() {
                    let (px, py) = (d.pos[0].floor() as i32, d.pos[1].floor() as i32);
                    if px >= l && px < r && py >= lo && py < hi {
                        let i = out.len() - ((py - lo + 1) * (r - l) * 3) as usize + ((px - l) * 3) as usize;
                        out[i..i + 3].copy_from_slice(&m.color(d.cell)[..3]);
                    }
                }
                std::fs::write(format!("{dir}/topple_{species:?}_{x}_{:03}.ppm", tick / 3), out).unwrap();
            }
            println!("  limbs snapped {}, most bodies {most}, worst tick {:.2} ms, {} bodies still in flight", w.snapped, worst.as_secs_f64() * 1e3, w.bodies().len());
        }
    }

    /// `cargo test --release -p platypus_worldgen spiders_counted -- --ignored
    /// --nocapture`: the nests by kind, their size, who's in them; and the
    /// rooms there are for them.
    #[test]
    #[ignore]
    fn spiders_counted() {
        let m = mats();
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/data/lairs.ron")).expect("lairs.ron");
        let defs = lairs::parse(&text).expect("lairs parse");
        for (seed, preset) in [(1, Preset::Large), (7, Preset::Large), (3, Preset::Small)] {
            let g = TerrainGen::new(seed, preset, &m).with_lairs(&defs, &m);
            let mut kinds: std::collections::BTreeMap<&str, Vec<(f32, f32, f32)>> = Default::default();
            let mut rooms: std::collections::BTreeMap<String, Vec<f32>> = Default::default();
            for (i, c) in g.plan.caves.chambers.iter().enumerate() {
                let depth = g.plan.surface_at(c.x as i32) as f32 - c.y;
                if let Some(k) = g.lair_of[i] {
                    kinds.entry(&defs[k as usize].name).or_default().push((depth, c.rx, c.ry));
                }
                let floor = !g.plan.flooded(c.x as i32, (c.y - c.ry) as i32);
                if c.pool.is_none() && !c.start && floor {
                    rooms.entry(format!("{:?} naked {} great {}", g.plan.band_at(c.y as i32), g.open_rooms[i], c.great)).or_default().push(c.rx);
                }
            }
            eprintln!("seed {seed} {preset:?}");
            for (n, v) in &kinds {
                let of = |f: fn(&(f32, f32, f32)) -> f32| { let mut a: Vec<f32> = v.iter().map(f).collect(); a.sort_by(f32::total_cmp); (a[0] as i32, a[a.len() / 2] as i32, a[a.len() - 1] as i32) };
                eprintln!("  {n}: {} of them; depth {:?}, half width {:?}, half height {:?}", v.len(), of(|x| x.0), of(|x| x.1), of(|x| x.2));
            }
            for (n, v) in &mut rooms {
                v.sort_by(f32::total_cmp);
                eprintln!("  room: {n}: {}; half width {:.0} / {:.0} / {:.0}; over 130: {}, over 180: {}", v.len(), v[0], v[v.len() / 2], v[v.len() - 1], v.iter().filter(|r| **r >= 130.0).count(), v.iter().filter(|r| **r >= 180.0).count());
            }
        }
    }

    /// Lairs take some chambers (the same ones every time), line them, and
    /// report their keepers once, from the chunk of the chamber's middle.
    #[test]
    fn lairs_take_chambers_line_them_and_keep_them() {
        let m = mats();
        let defs = vec![lairs::LairDef {
            name: "spider nest".into(),
            depth: (120.0, 100_000.0),
            zones: vec![],
            bands: vec![],
            chance: 0.2,
            lining: "cobweb".into(),
            density: 0.6,
            litter: None,
            litter_density: 0.0,
            keepers: vec![("spider".into(), 1), ("egg_sac".into(), 2)],
            min_size: 21.0,
            max_size: f32::INFINITY,
            min_tall: 0.0,
            spread: false,
            webs: 0,
            start: None,
            great: false,
            chest: false,
        }];
        let g = TerrainGen::new(7, Preset::Small, &m).with_lairs(&defs, &m);
        let again = TerrainGen::new(7, Preset::Small, &m).with_lairs(&defs, &m);
        assert_eq!(g.lair_of, again.lair_of, "the same chambers every time");
        let taken: Vec<usize> = g.lair_of.iter().enumerate().filter(|(_, l)| l.is_some()).map(|(i, _)| i).collect();
        assert!(taken.len() >= 3, "some chambers are lairs: {}", taken.len());
        let c = &g.plan.caves.chambers[taken[0]];
        let mid = CellPos::new(c.x as i32, c.y as i32).chunk();
        let (chunk, spawns) = g.generate_with_spawns(mid);
        let kinds: Vec<&str> = spawns.iter().filter_map(|(_, s)| if let Spawn::Keeper(k) = s { Some(*k) } else { None }).collect();
        assert!(kinds.contains(&"spider") && kinds.iter().filter(|k| **k == "egg_sac").count() == 2, "its keepers: {kinds:?}");
        let web = m.expect_id("cobweb");
        let near: i32 = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))).map(|(dx, dy)| {
            let (ch, _) = g.generate_with_spawns(ChunkPos::new(mid.x + dx, mid.y + dy));
            let _ = &chunk;
            (0..CHUNK).flat_map(|y| (0..CHUNK).map(move |x| (x, y))).filter(|&(x, y)| ch.get(x as usize, y as usize).material == web).count() as i32
        }).sum();
        assert!(near > 20, "webs line it: {near} cells");
    }

    /// A roost's litter (guano) lies heaped on its chamber's floor: on
    /// solid ground, in heaps, never hanging in the air.
    #[test]
    fn a_roost_heaps_guano_on_its_floor() {
        let m = mats();
        let defs = vec![lairs::LairDef {
            name: "bat colony".into(),
            depth: (100.0, 100_000.0),
            zones: vec![],
            bands: vec![],
            chance: 0.3,
            lining: "cobweb".into(),
            density: 0.0,
            litter: Some("guano".into()),
            litter_density: 0.6,
            keepers: vec![("cave_bat".into(), 8)],
            min_size: 16.0,
            max_size: f32::INFINITY,
            min_tall: 0.0,
            spread: false,
            webs: 0,
            start: None,
            great: false,
            chest: false,
        }];
        let g = TerrainGen::new(7, Preset::Small, &m).with_lairs(&defs, &m);
        let guano = m.expect_id("guano");
        let taken: Vec<usize> = g.lair_of.iter().enumerate().filter(|(_, l)| l.is_some()).map(|(i, _)| i).collect();
        assert!(taken.len() >= 3, "some chambers are roosts: {}", taken.len());
        let (mut heaped, mut floating) = (0, 0);
        for &ci in taken.iter().take(4) {
            let c = &g.plan.caves.chambers[ci];
            let mid = CellPos::new(c.x as i32, c.y as i32).chunk();
            for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
                let at = ChunkPos::new(mid.x + dx, mid.y + dy);
                let ch = g.generate(at);
                for y in 0..CHUNK as usize {
                    for x in 0..CHUNK as usize {
                        if ch.get(x, y).material != guano {
                            continue;
                        }
                        heaped += 1;
                        // (What's under it: solid, or more guano; at the
                        // chunk's bottom, the ground as made next door.)
                        let o = at.origin();
                        let under = if y > 0 { ch.get(x, y - 1).material } else { g.material_at(o.x + x as i32, o.y - 1) };
                        if under == g.ids.air {
                            floating += 1;
                        }
                    }
                }
            }
        }
        assert!(heaped > 30, "guano heaped on the floors: {heaped} cells");
        assert!(floating * 20 <= heaped, "guano on something, not in the air: {floating} of {heaped}");
    }
}
