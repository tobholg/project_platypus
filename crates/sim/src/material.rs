//! Materials are data (`assets/data/materials.ron`). The simulation reads a
//! compact per-material table (`MatPhys`) built from the definitions.

use bytemuck::{Pod, Zeroable};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use crate::cell::Cell;
use crate::rng::Rng;

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Pod, Zeroable)]
pub struct MaterialId(pub u16);

impl MaterialId {
    /// Index 0 is always air.
    pub const AIR: MaterialId = MaterialId(0);
}

/// Behaviour class. Everything is simulated; the class decides how.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Empty,
    /// Holds position until converted (dug, burned, melted, blasted).
    Static,
    Powder,
    Liquid,
    Gas,
    Fire,
    /// Tall grass, leaves: stays put, doesn't block creatures, burns readily,
    /// is crushed by falling powder and flowing liquid, withers without support.
    Plant,
}

impl Kind {
    /// Can things of other kinds flow through / displace this?
    #[inline]
    pub const fn is_fluid(self) -> bool {
        matches!(self, Kind::Empty | Kind::Liquid | Kind::Gas | Kind::Fire)
    }
}

/// How light goes through a clear material (the light grid's rays: the sun,
/// beams). Rendering only.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Optics {
    /// Its refractive index: how much light bends going in or out (air 1,
    /// water 1.33, glass 1.5, ruby 1.77).
    #[serde(default = "Optics::air")]
    pub ior: f32,
    /// How far the index spreads by colour: red bends by `ior` less this
    /// share of `ior - 1`, violet by that much more (rainbows; real glass is
    /// about 0.02, a game's crystal much more).
    #[serde(default)]
    pub disperse: f32,
    /// Light mirrored off its face, at least (on top of what the index
    /// gives: more at a grazing angle).
    #[serde(default)]
    pub reflect: f32,
    /// The colour light comes out after `TINT_DEPTH` cells of it.
    #[serde(default = "Optics::clear")]
    pub tint: (u8, u8, u8),
    /// A beam of light (a cutting ray) glances off its face whole, as off
    /// a mirror, where through other clear things it goes on, bent
    /// (crystal, ice). The game's beams only.
    #[serde(default)]
    pub mirror: bool,
}

impl Optics {
    /// Cells of a clear material that tint light to its `tint`.
    pub const TINT_DEPTH: f32 = 24.0;

    fn air() -> f32 {
        1.0
    }

    fn clear() -> (u8, u8, u8) {
        (255, 255, 255)
    }
}

/// What a material is as loot (`MaterialDef::loot`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum Loot {
    #[default]
    Block,
    Ore,
    Gem,
    Wood,
}

/// The hardest ground that's soft (`MaterialTable::soft`): dirt's.
pub const SOFT: u8 = 20;

#[derive(Clone, Debug, Deserialize)]
pub struct MaterialDef {
    pub name: String,
    pub kind: Kind,
    /// Heavier fluids and powders sink through lighter fluids.
    #[serde(default)]
    pub density: u16,
    /// Gradient stops (sRGB). Each cell picks a point on it via `Cell::shade`.
    pub colors: Vec<(u8, u8, u8)>,
    /// 0 = dug instantly … 255 = indestructible.
    #[serde(default)]
    pub hardness: u8,
    /// Liquids: cells travelled sideways per tick. Gases: sideways jitter.
    #[serde(default)]
    pub dispersion: u8,
    /// Chance (/256 per tick) to catch fire next to something hot.
    #[serde(default)]
    pub flammability: u8,
    /// Sets flammable neighbours alight (fire, lava).
    #[serde(default)]
    pub hot: bool,
    /// Gases and fire: life range in decay steps.
    #[serde(default)]
    pub lifetime: Option<(u8, u8)>,
    /// Ticks per decay step (life can then last up to 255 × this).
    #[serde(default = "one")]
    pub decay_every: u8,
    /// What a cell becomes when its life runs out (default: air).
    #[serde(default)]
    pub decays_into: Option<String>,
    /// Dries away where it's open to the air (blood, a slime's spilt goo):
    /// the chance (/256) a surface cell goes each time the sweep round the
    /// player passes (`World::sweep_specks`, every couple of seconds), so
    /// a puddle shrinks from the top. What a living thing holds stays.
    #[serde(default)]
    pub evaporates: u8,
    /// Flung, it bounces off what it strikes instead of landing at once
    /// (a slime's goo): the share of its speed it keeps each bounce
    /// (/256), till it's too slow to (`particles::BOUNCE_LEAST`). 0: none.
    #[serde(default)]
    pub bouncy: u8,
    /// Rain landing on it soaks in (earth, grass, sand): the chance (/256)
    /// a drop that would have stood as water is gone into it. Water lying
    /// on it also soaks away sooner where no one is (`TerrainGen`'s
    /// healing).
    #[serde(default)]
    pub soaks: u8,
    /// Chance /256 that `decays_into` is left rather than nothing. Steam that
    /// always condensed would drip back onto hot rock and cycle forever.
    #[serde(default = "always")]
    pub decays_into_chance: u8,
    /// Flash fire. Passes ignition to flammable gases only.
    #[serde(default)]
    pub ignites_gas: bool,
    /// Residue of a solid, or the flame a gas becomes on ignition (default fire).
    #[serde(default)]
    pub burns_into: Option<String>,
    /// Chance /256 that `burns_into` is left rather than nothing (ash from wood).
    #[serde(default = "always")]
    pub burns_into_chance: u8,
    /// How long it burns, in steps of 4 ticks (default 45 = 3 s).
    #[serde(default)]
    pub burn_time: Option<u8>,
    /// Share of its burn after which a burning solid is charred and no longer
    /// carries weight (default 0.5; 1 = holds until it's gone). A trunk burning
    /// at the base snaps before it has burned through.
    #[serde(default)]
    pub chars_at: Option<f32>,
    /// Damage per second it does to a body touching it (acid 30).
    #[serde(default)]
    pub corrosive: u8,
    /// Liquids: 0 (water) … 255 (barely moves). A viscous liquid moves on
    /// fewer ticks, pours slower and gives up sloshing sooner, so it heaps
    /// (lava mounds) where water goes flat.
    #[serde(default)]
    pub viscosity: u8,
    /// Latent heat (°C of heat, as this material warms: it takes this much
    /// to change at `above`, held at that temperature meanwhile, so boiling
    /// water stays at 100 °C soaking up heat until it's steam, and what it
    /// touches is cooled the while). Given back setting or freezing at
    /// `below` (`latent_below`, if that differs: water boils at 300, freezes
    /// at 60). 0: it changes at once.
    #[serde(default)]
    pub latent: u16,
    #[serde(default)]
    pub latent_below: Option<u16>,
    /// How much heat it holds for a degree, by volume (1: rock; water 2: it
    /// warms half as fast for the same heat, and cools what it's on twice as
    /// well). Things that burn, flames and gases keep heat's old rules.
    #[serde(default)]
    pub capacity: Option<f32>,
    /// Light it gives off (SPEC §4.1), as a colour: its brightness is the
    /// strength (lava (255, 110, 40), fire, glowing acid). Hot cells also glow
    /// by temperature, whatever this says.
    #[serde(default)]
    pub glow: Option<(u8, u8, u8)>,
    /// How much light it stops, 0..255 per cell. Default by kind: solids and
    /// powders nearly all, liquids some, gases and plants a little.
    #[serde(default)]
    pub opacity: Option<u8>,
    /// What it leaves on a creature that touches it: a coating named in
    /// `coatings.ron` (water: "wet", oil: "oily"). The game's business.
    #[serde(default)]
    pub coats: Option<String>,
    /// Playfield only (the background is heat-driven, SPEC §3.8): chance
    /// /4096 per tick that it catches from a burning neighbour (twice
    /// that from below, half from above). Default: flammability × 16, i.e.
    /// flammability /256. Together with how long a material burns this sets
    /// whether fire runs through it or dies out (SPEC §3.8).
    #[serde(default)]
    pub spread: Option<u16>,
    /// Chance /4096 per tick that a burning cell with fewer than two burning
    /// neighbours goes out: a spark on a log can fizzle, a blaze can't.
    #[serde(default)]
    pub fizzles: u16,
    /// Water vapour: when it fades into the air it feeds the clouds above
    /// (weather), so boiled water comes back as rain.
    #[serde(default)]
    pub vapour: bool,
    /// A gas heavier than air: it sinks and pools (in pits, down shafts)
    /// instead of rising.
    #[serde(default)]
    pub heavy: bool,
    /// Gases: neither rises nor sinks, but wanders and spreads where it was
    /// let out, thinning (a bloat toad's swamp gas hangs about it).
    #[serde(default)]
    pub drifts: bool,
    /// What a charred cell becomes when its fire is put out (wood: charcoal).
    /// Default: it just stops burning.
    #[serde(default)]
    pub chars_into: Option<String>,
    /// What a solid breaks into when shattered but not destroyed (e.g. by a
    /// blast's rim): loose rubble that then falls. Default: nothing.
    #[serde(default)]
    pub crumbles_into: Option<String>,
    /// A pattern of shades, anchored to the world grid, for materials that
    /// are laid rather than grown (bricks, planks): rows from the top, one
    /// hex digit (0 darkest … f lightest on `colors`) per cell. Cells placed
    /// or generated get their shade from it, so they tile cleanly. Default:
    /// a random shade per cell.
    #[serde(default)]
    pub pattern: Option<Vec<String>>,
    /// A building material: each block draws itself by what's round it
    /// (an outline where it's open, rounded corners, its art laid by world
    /// position: `look`). Takes over from `pattern` where it's built.
    #[serde(default)]
    pub tile: Option<crate::look::Tile>,
    /// A window (glass in a wall behind): daylight comes in through it from
    /// behind, coloured as its cells are (stained glass lights a room in
    /// its colours).
    #[serde(default)]
    pub window: bool,
    /// A plant that doesn't sway in the wind (an illusory wall: creatures
    /// walk through it, but it should look like masonry).
    #[serde(default)]
    pub still: bool,
    /// A plant that hangs from what's above it as well as standing on what's
    /// below (cobwebs, roots).
    #[serde(default)]
    pub hangs: bool,
    /// Held by its own pull (a slung web's silk): a cell of it stays while
    /// it's held from two sides, by its like or by rock, any of the eight
    /// ways; cut, a thread runs back to where another holds it.
    #[serde(default)]
    pub strung: bool,
    /// A plant that lives under water (kelp): liquids neither crush it nor
    /// flow into it as if it were open.
    #[serde(default)]
    pub aquatic: bool,
    /// One-way for creatures: solid underfoot, open from below and the
    /// sides, and open underfoot to one that wants to drop.
    #[serde(default)]
    pub platform: bool,
    /// Holds itself up (aerolite): a piece with any of it in, cut loose,
    /// doesn't fall but floats free (`World::take_freed`: the game makes
    /// it a drifter).
    #[serde(default)]
    pub lifts: bool,
    /// A spring (a sky island's waterfall): pours this liquid, this many
    /// cells a tick, into what's open beside or under it, for ever.
    #[serde(default)]
    pub springs: Option<(String, u8)>,
    /// A wall: built into the background (behind you), never the playfield
    /// (a house's back wall: the game's business).
    #[serde(default)]
    pub wall: bool,
    /// Creatures wading through it are held back (cobweb); some walk it
    /// freely (a spider: its creature file's `web_walker`).
    #[serde(default)]
    pub sticky: bool,
    /// Bodies standing on it slip: they get little grip to start, stop or
    /// turn (ice).
    #[serde(default)]
    pub slippery: bool,
    /// How much its glow breathes (0 steady … 255 from full to nothing),
    /// slowly, each patch out of step. Rendering only.
    #[serde(default)]
    pub pulse: u8,
    /// A growth (wood, a mushroom's stem): in the background it carries what
    /// grows on it, and comes down when it's cut off from what holds it.
    /// Background that doesn't grow (rock walls) stays where it is and holds
    /// nothing up.
    #[serde(default)]
    pub grows: bool,
    /// Alive and holding water (grass, leaves, needles, a living trunk): the
    /// wetter the land (`Climate::wet`), the hotter it has to get to catch
    /// and the less readily flames spread to it.
    #[serde(default)]
    pub living: bool,
    /// Counted, not carried (gold): the game keeps a tally of it and never
    /// makes it a block item; what's dug of it is added to the tally. The
    /// game's business.
    #[serde(default)]
    pub counted: bool,
    /// A blast throws it whole instead of destroying it, as it does a
    /// liquid (gold: nothing is lost).
    #[serde(default)]
    pub flung: bool,
    /// A piece of it is a thing, not ground (a log, a casting, a boulder):
    /// kicked or pushed by force, the piece (its connected cells, up to
    /// `OBJECT_MAX`) lifts out whole as a rigid body; losing its hold, it
    /// falls whole instead of crumbling. At rest it's cells again.
    #[serde(default)]
    pub object: bool,
    /// A body of it breaks when it hits hard (rock, a boulder): into pieces
    /// that fly apart, the smallest as rubble. Harder breaks harder.
    #[serde(default)]
    pub brittle: bool,
    /// Its block item is this item (a metal's bar: 16 cells of it), rather
    /// than a `block:` one. The game's business.
    #[serde(default)]
    pub item: Option<String>,
    /// Dug, it's picked: this item, one for each so many cells of it (a
    /// herb's sprig), rather than a block. The game's business.
    #[serde(default)]
    pub picks: Option<(String, u32)>,
    /// How deep its glow glimmers: small patches swell from nearly dark to
    /// full and back, each on its own quick cycle (gems, crystals).
    /// Rendering only.
    #[serde(default)]
    pub shimmer: u8,
    /// Glowing motes drift up off it (spores). Rendering only.
    #[serde(default)]
    pub motes: bool,
    /// How light goes through it (water, ice, glass, crystal, gems):
    /// bent, split by colour, mirrored, tinted (`Optics`). Rendering only.
    #[serde(default)]
    pub optics: Option<Optics>,
    /// It drinks light and glows with it after, in this colour, fading
    /// (phosphor). Rendering only (the light grid).
    #[serde(default)]
    pub phosphor: Option<(u8, u8, u8)>,
    /// It shines in this colour as light falls on it, as bright as the
    /// light, and not at all in the dark (gems, precious ore: easy to spot
    /// in a lamp's light, never through the black of the rock). Rendering
    /// only (the light grid).
    #[serde(default)]
    pub luster: Option<(u8, u8, u8)>,
    /// Its faces open to the air glint in any light (metal in an ore's
    /// rock, a gem): a sparkle, now and then, where it's lit. Rendering only.
    #[serde(default)]
    pub sparkle: bool,
    /// Laid in nuggets (ore): metal in clumps about `size` cells across,
    /// one every `spacing` or so, a dark rim round each, rock between (its
    /// `colors`: the rim's, the rock's two, the metal's two). Anchored to
    /// the world grid like `pattern`.
    #[serde(default)]
    pub nuggets: Option<Nuggets>,
    /// What it is as loot, for what a player chooses to pick up (an ore, a
    /// gem, wood; anything else a plain block). The game's only.
    #[serde(default)]
    pub loot: Loot,

    // ---- temperature (°C). See SPEC §3.6. --------------------------------
    /// Heat a fresh cell starts with, relative to ambient (lava 1200, ice -30).
    #[serde(default)]
    pub heat: i16,
    /// Holds `heat` forever instead of cooling (lava, fire while it burns).
    #[serde(default)]
    pub heat_source: bool,
    /// 0..255, how fast heat moves through it. Default depends on kind.
    #[serde(default)]
    pub conductivity: Option<u8>,
    /// Becomes another material at or above an absolute temperature (melt, boil).
    #[serde(default)]
    pub above: Option<(i16, String)>,
    /// Becomes another material at or below an absolute temperature (freeze).
    #[serde(default)]
    pub below: Option<(i16, String)>,
    /// Catches fire (becomes `burns_into`) at or above this absolute temperature.
    #[serde(default)]
    pub ignites_at: Option<i16>,
    /// When it catches fire, sometimes explodes instead (chained, merged per tick).
    #[serde(default)]
    pub explodes: Option<ExplosionDef>,
    /// Eats what it touches (acid); see `EatsDef`.
    #[serde(default)]
    pub eats: Option<EatsDef>,
    /// Nothing eats it (glass, gold): acid pools in it.
    #[serde(default)]
    pub inert: bool,
    /// Built to keep things out (brick, cut stone, metal): no creature digs
    /// it, claws or acid (`MatPhys::dig_hardness`); the player still can.
    #[serde(default)]
    pub fortified: bool,
    /// Carries electricity (water, acid, blood, metal ores): lightning into
    /// it charges everything of it that's connected.
    #[serde(default)]
    pub charges: bool,
}

/// A material that eats solids, powders and plants up to `hardness` (not
/// `inert` ones), softer ones faster: `chance` /256 a tick against the
/// softest, falling to almost nothing at `hardness`. Each cell of it takes
/// `bites` (liquids; gases take one) before it's spent and becomes
/// `spent_into` (default: air); now and then what it ate puffs into that
/// too.
#[derive(Clone, Debug, Deserialize)]
pub struct EatsDef {
    pub hardness: u8,
    pub bites: u8,
    pub chance: u8,
    #[serde(default)]
    pub spent_into: Option<String>,
}

/// `EatsDef`, resolved.
#[derive(Clone, Copy, Debug)]
pub struct Eats {
    pub hardness: u8,
    pub bites: u8,
    pub chance: u8,
    pub spent_into: MaterialId,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct ExplosionDef {
    pub radius: i32,
    pub power: u8,
    /// Chance /256 that an igniting cell explodes rather than just burning.
    pub chance: u8,
}

fn one() -> u8 {
    1
}

fn always() -> u8 {
    255
}

#[derive(Clone, Debug, Deserialize)]
pub struct ReactionDef {
    pub a: String,
    pub b: String,
    pub a_into: String,
    pub b_into: String,
    /// Chance per tick (/256) while touching...
    #[serde(default)]
    pub chance: u8,
    /// ... or, for slow ones, per 4096 (instead).
    #[serde(default)]
    pub chance_4096: Option<u16>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MaterialsFile {
    pub materials: Vec<MaterialDef>,
    #[serde(default)]
    pub reactions: Vec<ReactionDef>,
}

/// Hot per-material data read by the stepping rules.
#[derive(Clone, Copy, Debug)]
pub struct MatPhys {
    pub kind: Kind,
    pub density: u16,
    pub hardness: u8,
    pub dispersion: u8,
    pub flammability: u8,
    pub hot: bool,
    pub life_min: u8,
    pub life_max: u8,
    pub decay_every: u8,
    pub decays_into: MaterialId,
    pub decays_into_chance: u8,
    /// (`MaterialDef::evaporates`.)
    pub evaporates: u8,
    /// (`MaterialDef::soaks`.)
    pub soaks: u8,
    /// (`MaterialDef::bouncy`.)
    pub bouncy: u8,
    pub ignites_gas: bool,
    /// Residue or custom gas flame. AIR selects the default.
    pub burns_into: MaterialId,
    pub burns_into_chance: u8,
    /// Burn duration in steps of 4 ticks.
    pub burn_time: u8,
    /// A burning cell with less `life` than this is charred: it no longer
    /// carries weight (0 = never).
    pub charred_life: u8,
    /// `AIR` = stays itself when put out.
    pub chars_into: MaterialId,
    /// Damage per second to a body touching it.
    pub corrosive: u8,
    pub spread: u16,
    pub fizzles: u16,
    /// See `MaterialDef::hangs`.
    pub hangs: bool,
    /// See `MaterialDef::strung`.
    pub strung: bool,
    /// See `MaterialDef::aquatic`.
    pub aquatic: bool,
    /// See `MaterialDef::grows`.
    pub grows: bool,
    /// What a growth is once it's charred or burnt (charcoal, ash; worked
    /// out from `chars_into` and `burns_into` of what `grows`, and of what
    /// those turn into): in the background it's still the thing it was, not
    /// a wall: it needs holding up as wood does, and comes down when it's
    /// cut off from what holds it.
    pub remains: bool,
    /// See `MaterialDef::living`.
    pub living: bool,
    /// A blast throws it whole (`MaterialDef::flung`).
    pub flung: bool,
    /// A piece of it is a thing (`MaterialDef::object`).
    pub object: bool,
    /// Breaks when it hits hard (`MaterialDef::brittle`).
    pub brittle: bool,
    /// See `MaterialDef::platform`.
    pub platform: bool,
    /// See `MaterialDef::lifts`.
    pub lifts: bool,
    /// See `MaterialDef::springs`.
    pub springs: Option<(MaterialId, u8)>,
    /// See `MaterialDef::sticky`.
    pub sticky: bool,
    /// See `MaterialDef::slippery`.
    pub slippery: bool,
    /// See `MaterialDef::latent`: at `above`, and at `below`.
    pub latent: u16,
    pub latent_below: u16,
    /// See `MaterialDef::capacity`, in sixteenths (16: rock's).
    pub capacity: u16,
    pub viscosity: u8,
    /// Sloshes allowed before a still liquid rests (fewer when viscous).
    pub rest_limit: u8,
    /// Light given off (linear-ish 0..255 per channel; 0 = none).
    pub glow: [u8; 3],
    /// Light stopped per cell, 0..255.
    pub opacity: u8,
    pub vapour: bool,
    pub heavy: bool,
    /// See `MaterialDef::drifts`.
    pub drifts: bool,
    /// `AIR` when the material doesn't crumble.
    pub crumbles_into: MaterialId,
    pub heat: i16,
    pub heat_source: bool,
    pub conductivity: u8,
    /// Absolute °C; `i16::MAX` = never.
    pub above_at: i16,
    pub above_into: MaterialId,
    /// Absolute °C; `i16::MIN` = never.
    pub below_at: i16,
    pub below_into: MaterialId,
    /// Absolute °C; `i16::MAX` = never.
    pub ignites_at: i16,
    pub explodes: Option<ExplosionDef>,
    /// Has a temperature transition that ordinary climates can reach
    /// (ice, snow, water), so it must be checked even at ambient.
    pub climate_sensitive: bool,
    /// Needs the neighbour check (hot or part of a reaction).
    pub interacts: bool,
    pub eats: Option<Eats>,
    pub inert: bool,
    pub fortified: bool,
    pub charges: bool,
    /// Can ever change on its own; `false` lets the stepper skip the cell.
    pub active: bool,
}

impl MatPhys {
    /// How hard it is to a creature digging: as hard as it is, or past any
    /// claw or acid if it's fortified.
    pub fn dig_hardness(&self) -> u8 {
        if self.fortified { u8::MAX } else { self.hardness }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Reaction {
    pub partner: MaterialId,
    pub self_into: MaterialId,
    pub partner_into: MaterialId,
    pub chance: u8,
    /// Per 4096 instead of `chance`, when not 0 (slow reactions).
    pub fine: u16,
}

/// Number of colours precomputed per material.
pub const PALETTE_SIZE: usize = 16;

#[derive(Debug)]
pub enum MaterialError {
    Parse(String),
    Invalid(String),
}

impl std::fmt::Display for MaterialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MaterialError::Parse(e) => write!(f, "materials: parse error: {e}"),
            MaterialError::Invalid(e) => write!(f, "materials: {e}"),
        }
    }
}

impl std::error::Error for MaterialError {}

pub struct MaterialTable {
    /// The flame material (`fire`), or air if the content has none.
    fire: MaterialId,
    defs: Vec<MaterialDef>,
    phys: Vec<MatPhys>,
    reactions: Vec<Vec<Reaction>>,
    palette: Vec<[u8; 4]>,
    by_name: FxHashMap<String, MaterialId>,
}

impl MaterialTable {
    pub fn from_ron(src: &str) -> Result<Self, MaterialError> {
        let file = parse(src)?;
        Self::build(file.materials, file.reactions)
    }

    /// Re-read definitions while keeping every existing name on its old id,
    /// so cells already in the world keep their meaning. New names are appended.
    pub fn reload_from_ron(&self, src: &str) -> Result<Self, MaterialError> {
        let file = parse(src)?;
        let mut incoming: FxHashMap<String, MaterialDef> =
            file.materials.into_iter().map(|d| (d.name.clone(), d)).collect();
        let mut ordered = Vec::with_capacity(self.defs.len() + incoming.len());
        for old in &self.defs {
            // A removed material keeps its slot (with its old definition) so ids stay stable.
            ordered.push(incoming.remove(&old.name).unwrap_or_else(|| old.clone()));
        }
        let mut new: Vec<_> = incoming.into_values().collect();
        new.sort_by(|a, b| a.name.cmp(&b.name));
        ordered.extend(new);
        Self::build(ordered, file.reactions)
    }

    fn build(defs: Vec<MaterialDef>, reaction_defs: Vec<ReactionDef>) -> Result<Self, MaterialError> {
        if defs.first().map(|d| (d.name.as_str(), d.kind)) != Some(("air", Kind::Empty)) {
            return Err(MaterialError::Invalid("the first material must be `air` with kind Empty".into()));
        }
        if defs.len() > u16::MAX as usize {
            return Err(MaterialError::Invalid("too many materials".into()));
        }
        let mut by_name = FxHashMap::default();
        for (i, d) in defs.iter().enumerate() {
            if let Some(rows) = &d.pattern {
                let w = rows.first().map_or(0, |r| r.len());
                if w == 0 || rows.iter().any(|r| r.len() != w || !r.chars().all(|c| c.is_ascii_hexdigit())) {
                    return Err(MaterialError::Invalid(format!("`{}`: a pattern is rows of equal length, hex digits only", d.name)));
                }
            }
            if d.colors.is_empty() && d.kind != Kind::Empty {
                return Err(MaterialError::Invalid(format!("`{}` has no colors", d.name)));
            }
            if by_name.insert(d.name.clone(), MaterialId(i as u16)).is_some() {
                return Err(MaterialError::Invalid(format!("duplicate material `{}`", d.name)));
            }
        }
        let lookup = |name: &str, ctx: &str| {
            by_name
                .get(name)
                .copied()
                .ok_or_else(|| MaterialError::Invalid(format!("{ctx}: unknown material `{name}`")))
        };

        let fire = by_name.get("fire").copied();
        let mut phys = Vec::with_capacity(defs.len());
        for d in &defs {
            let decays_into = match &d.decays_into {
                Some(n) => lookup(n, &format!("{}.decays_into", d.name))?,
                None => MaterialId::AIR,
            };
            let burns_into = match &d.burns_into {
                Some(n) => lookup(n, &format!("{}.burns_into", d.name))?,
                None => MaterialId::AIR,
            };
            let chars_into = match &d.chars_into {
                Some(n) => lookup(n, &format!("{}.chars_into", d.name))?,
                None => MaterialId::AIR,
            };
            let eats = match &d.eats {
                Some(e) => Some(Eats {
                    hardness: e.hardness,
                    bites: e.bites.max(1),
                    chance: e.chance,
                    spent_into: match &e.spent_into {
                        Some(n) => lookup(n, &format!("{}.eats.spent_into", d.name))?,
                        None => MaterialId::AIR,
                    },
                }),
                None => None,
            };
            let crumbles_into = match &d.crumbles_into {
                Some(n) => lookup(n, &format!("{}.crumbles_into", d.name))?,
                None => MaterialId::AIR,
            };
            let (above_at, above_into) = match &d.above {
                Some((t, n)) => (*t, lookup(n, &format!("{}.above", d.name))?),
                None => (i16::MAX, MaterialId::AIR),
            };
            let springs = match &d.springs {
                Some((n, chance)) => Some((lookup(n, &format!("{}.springs", d.name))?, *chance)),
                None => None,
            };
            let (below_at, below_into) = match &d.below {
                Some((t, n)) => (*t, lookup(n, &format!("{}.below", d.name))?),
                None => (i16::MIN, MaterialId::AIR),
            };
            let conductivity = d.conductivity.unwrap_or(match d.kind {
                Kind::Empty => 0,
                Kind::Static => 40,
                Kind::Powder => 30,
                Kind::Liquid => 50,
                Kind::Gas => 8,
                Kind::Fire => 60,
                Kind::Plant => 10,
            });
            let climate_sensitive = (-150..=150).contains(&above_at) || (-150..=150).contains(&below_at);
            let (life_min, life_max) = d.lifetime.unwrap_or((0, 0));
            phys.push(MatPhys {
                kind: d.kind,
                density: d.density,
                hardness: d.hardness,
                dispersion: d.dispersion,
                flammability: d.flammability,
                hot: d.hot,
                life_min,
                life_max: life_max.max(life_min),
                decay_every: d.decay_every.max(1),
                decays_into,
                decays_into_chance: d.decays_into_chance,
                evaporates: d.evaporates,
                soaks: d.soaks,
                bouncy: d.bouncy,
                burns_into,
                burns_into_chance: d.burns_into_chance,
                burn_time: d.burn_time.unwrap_or(45),
                charred_life: {
                    let burn = d.burn_time.unwrap_or(45) as f32;
                    (burn * (1.0 - d.chars_at.unwrap_or(0.5).clamp(0.0, 1.0))).round() as u8
                },
                chars_into,
                corrosive: d.corrosive,
                spread: d.spread.unwrap_or(d.flammability as u16 * 16),
                fizzles: d.fizzles,
                hangs: d.hangs,
                strung: d.strung,
                aquatic: d.aquatic,
                grows: d.grows,
                remains: false,
                living: d.living,
                flung: d.flung,
                object: d.object,
                brittle: d.brittle,
                platform: d.platform,
                lifts: d.lifts,
                springs,
                sticky: d.sticky,
                slippery: d.slippery,
                latent: d.latent,
                latent_below: d.latent_below.unwrap_or(d.latent),
                capacity: ((d.capacity.unwrap_or(1.0) * 16.0).round() as u16).max(1),
                viscosity: d.viscosity,
                rest_limit: ((crate::cell::flags::REST_LIMIT as u32 * (256 - d.viscosity as u32)) / 256).max(1) as u8,
                glow: d.glow.map_or([0; 3], |(r, g, b)| [r, g, b]),
                opacity: d.opacity.unwrap_or(match d.kind {
                    Kind::Empty | Kind::Fire => 0,
                    // Smoke and steam haze, they don't cast shadows.
                    Kind::Gas => 6,
                    Kind::Plant => 60,
                    Kind::Liquid => 45,
                    // A few cells of a lit rock face show, then it's dark.
                    Kind::Powder | Kind::Static => 175,
                }),
                vapour: d.vapour,
                heavy: d.heavy,
                drifts: d.drifts,
                crumbles_into,
                heat: d.heat,
                heat_source: d.heat_source,
                conductivity: if d.kind == Kind::Empty { 0 } else { conductivity },
                above_at,
                above_into,
                below_at,
                below_into,
                ignites_at: d.ignites_at.unwrap_or(i16::MAX),
                explodes: d.explodes,
                climate_sensitive,
                ignites_gas: d.ignites_gas,
                interacts: d.hot || d.ignites_gas || eats.is_some(),
                eats,
                inert: d.inert,
                fortified: d.fortified,
                charges: d.charges,
                active: false,
            });
        }

        let mut reactions = vec![Vec::new(); defs.len()];
        for r in &reaction_defs {
            let ctx = format!("reaction {}+{}", r.a, r.b);
            let (a, b) = (lookup(&r.a, &ctx)?, lookup(&r.b, &ctx)?);
            let (ai, bi) = (lookup(&r.a_into, &ctx)?, lookup(&r.b_into, &ctx)?);
            let fine = r.chance_4096.unwrap_or(0);
            reactions[a.0 as usize].push(Reaction { partner: b, self_into: ai, partner_into: bi, chance: r.chance, fine });
            if a != b {
                reactions[b.0 as usize].push(Reaction { partner: a, self_into: bi, partner_into: ai, chance: r.chance, fine });
            }
        }
        for (p, rs) in phys.iter_mut().zip(&reactions) {
            p.interacts |= !rs.is_empty();
            p.active = p.interacts
                || p.springs.is_some()
                || p.climate_sensitive
                || p.heat_source
                || matches!(p.kind, Kind::Powder | Kind::Liquid | Kind::Gas | Kind::Fire | Kind::Plant);
        }

        // What growths leave (`MatPhys::remains`): followed through, so a
        // trunk charred to charcoal and then burnt to ash is still one.
        loop {
            let from: Vec<MaterialId> = phys.iter().filter(|p| p.grows || p.remains).flat_map(|p| [p.chars_into, p.burns_into]).collect();
            let mut more = false;
            for m in from {
                let p = &mut phys[m.0 as usize];
                if m != MaterialId::AIR && !p.grows && !p.remains && matches!(p.kind, Kind::Static | Kind::Powder) {
                    p.remains = true;
                    more = true;
                }
            }
            if !more {
                break;
            }
        }

        let mut palette = Vec::with_capacity(defs.len() * PALETTE_SIZE);
        for d in &defs {
            for i in 0..PALETTE_SIZE {
                palette.push(gradient(&d.colors, i as f32 / (PALETTE_SIZE - 1) as f32, d.kind == Kind::Empty));
            }
        }

        Ok(MaterialTable { fire: fire.unwrap_or(MaterialId::AIR), defs, phys, reactions, palette, by_name })
    }

    /// Soft ground: natural (not built, not part of a thing), no harder
    /// than `SOFT`: dirt, grass, sand, gravel, snow, ash. Setting a station
    /// or a chest down levels it (`WorldEdit::Level`); rock it won't.
    pub fn soft(&self, id: MaterialId) -> bool {
        let p = self.phys(id);
        let d = &self.defs[id.0 as usize];
        matches!(p.kind, Kind::Static | Kind::Powder) && p.hardness <= SOFT && d.tile.is_none() && !p.object && !p.living
    }

    /// How a building material draws itself, block by block (`tile`).
    pub fn tile(&self, id: MaterialId) -> Option<&crate::look::Tile> {
        self.defs[id.0 as usize].tile.as_ref()
    }

    /// The shade a patterned material has at a world cell (`pattern`), or
    /// `None` if it has no pattern.
    pub fn pattern_shade(&self, id: MaterialId, x: i32, y: i32) -> Option<u8> {
        let rows = self.defs[id.0 as usize].pattern.as_ref()?;
        let (w, h) = (rows[0].len() as i32, rows.len() as i32);
        // Rows are written top first; world y points up.
        let row = rows[(h - 1 - y.rem_euclid(h)) as usize].as_bytes();
        let digit = (row[x.rem_euclid(w) as usize] as char).to_digit(16).unwrap_or(8) as u8;
        Some(digit * 16 + 8)
    }

    /// The shade a nuggety material (`nuggets`: ore) has at a world cell:
    /// the metal's (bright) in a nugget, its rim's (darkest) round one, the
    /// rock's between, `roll` (a random byte) to vary it. `None` if it isn't.
    pub fn nugget_shade(&self, id: MaterialId, x: i32, y: i32, roll: u8) -> Option<u8> {
        self.defs[id.0 as usize].nuggets.map(|n| n.shade(id, x, y, roll))
    }

    /// A natural cell's shade: laid in a pattern, in nuggets, or `roll`.
    pub fn natural_shade(&self, id: MaterialId, x: i32, y: i32, roll: u8) -> u8 {
        self.pattern_shade(id, x, y).or_else(|| self.nugget_shade(id, x, y, roll)).unwrap_or(roll)
    }

    /// Burned far enough that it no longer carries weight (SPEC §3.7).
    #[inline]
    pub fn is_charred(&self, c: Cell) -> bool {
        c.flags & crate::cell::flags::BURNING != 0 && c.life < self.phys(c.material).charred_life
    }

    /// Does this cell hold up what rests on it? Every ground check asks this.
    #[inline]
    pub fn bears_load(&self, c: Cell) -> bool {
        !self.is_charred(c)
    }

    #[inline]
    pub fn phys(&self, id: MaterialId) -> &MatPhys {
        &self.phys[id.0 as usize]
    }

    /// Both edit-side and simulated ignition must produce the same flame.
    pub(crate) fn flame_for(&self, p: &MatPhys) -> MaterialId {
        if p.kind == Kind::Gas && p.burns_into != MaterialId::AIR { p.burns_into } else { self.fire }
    }

    /// The default flame material: what gases turn into when lit, and what burning
    /// things put out into the air around them.
    #[inline]
    pub fn fire(&self) -> MaterialId {
        self.fire
    }

    #[inline]
    pub fn reactions(&self, id: MaterialId) -> &[Reaction] {
        &self.reactions[id.0 as usize]
    }

    pub fn def(&self, id: MaterialId) -> &MaterialDef {
        &self.defs[id.0 as usize]
    }

    pub fn id(&self, name: &str) -> Option<MaterialId> {
        self.by_name.get(name).copied()
    }

    /// For code paths where a missing material is a content bug.
    pub fn expect_id(&self, name: &str) -> MaterialId {
        self.id(name).unwrap_or_else(|| panic!("material `{name}` is not defined in materials.ron"))
    }

    pub fn len(&self) -> usize {
        self.defs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (MaterialId, &MaterialDef)> {
        self.defs.iter().enumerate().map(|(i, d)| (MaterialId(i as u16), d))
    }

    /// sRGBA colour of a cell.
    #[inline]
    pub fn color(&self, cell: Cell) -> [u8; 4] {
        self.palette[cell.material.0 as usize * PALETTE_SIZE + (cell.shade as usize >> 4)]
    }

    /// A fresh cell of `id` with random shade and, for gases/fire, a random life.
    #[inline]
    pub fn spawn(&self, id: MaterialId, rng: &mut Rng) -> Cell {
        let p = self.phys(id);
        let mut c = Cell::new(id, rng.next_u8());
        c.heat = p.heat;
        if p.life_max > 0 {
            c.life = rng.range_u8(p.life_min, p.life_max);
        }
        c
    }
}

/// An ore's nuggets (`MaterialDef::nuggets`).
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Nuggets {
    pub spacing: u8,
    pub size: f32,
    /// The share of places that hold a nugget (0..1).
    #[serde(default = "most_nuggets")]
    pub fill: f32,
}

fn most_nuggets() -> f32 {
    0.8
}

impl Nuggets {
    /// The shade at a world cell (`MaterialTable::nugget_shade`).
    pub fn shade(&self, id: MaterialId, x: i32, y: i32, roll: u8) -> u8 {
        let s = self.spacing.max(2) as i32;
        let (gx, gy) = (x.div_euclid(s), y.div_euclid(s));
        let mut best = f32::MAX;
        for cy in gy - 1..=gy + 1 {
            for cx in gx - 1..=gx + 1 {
                let h = crate::rng::hash(&[0x9066E7, cx as u64, cy as u64, id.0 as u64]);
                if (h % 1000) as f32 >= self.fill * 1000.0 {
                    continue;
                }
                let px = (cx * s) as f32 + ((h >> 12) % 1000) as f32 / 1000.0 * s as f32;
                let py = (cy * s) as f32 + ((h >> 24) % 1000) as f32 / 1000.0 * s as f32;
                let (dx, dy) = (x as f32 + 0.5 - px, y as f32 + 0.5 - py);
                best = best.min((dx * dx + dy * dy).sqrt());
            }
        }
        let r = self.size * 0.5;
        if best <= r {
            // (The metal: brightest toward its middle.)
            0xc8 + ((1.0 - best / r.max(0.01)) * 40.0) as u8 + roll % 8
        } else if best <= r + 0.9 {
            roll % 12
        } else {
            0x48 + roll % 0x38
        }
    }
}

/// Content files may write `lifetime: (1, 2)` rather than `lifetime: Some((1, 2))`.
fn parse(src: &str) -> Result<MaterialsFile, MaterialError> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(src)
        .map_err(|e| MaterialError::Parse(e.to_string()))
}

fn gradient(stops: &[(u8, u8, u8)], t: f32, empty: bool) -> [u8; 4] {
    if empty || stops.is_empty() {
        return [0, 0, 0, 0];
    }
    if stops.len() == 1 {
        let (r, g, b) = stops[0];
        return [r, g, b, 255];
    }
    let f = t * (stops.len() - 1) as f32;
    let i = (f as usize).min(stops.len() - 2);
    let k = f - i as f32;
    let lerp = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k).round() as u8;
    let (a, b) = (stops[i], stops[i + 1]);
    [lerp(a.0, b.0), lerp(a.1, b.1), lerp(a.2, b.2), 255]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const TEST_MATERIALS: &str = r#"(
        materials: [
            (name: "air",   kind: Empty, colors: []),
            (name: "stone", kind: Static, density: 3000, hardness: 60, colors: [(120,120,120)]),
            (name: "sand",  kind: Powder, density: 1600, colors: [(200,170,100), (220,190,120)]),
            (name: "water", kind: Liquid, density: 1000, dispersion: 5, colors: [(40,90,200)]),
            (name: "oil",   kind: Liquid, density: 800, dispersion: 3, flammability: 80, colors: [(60,40,20)]),
            (name: "lava",  kind: Liquid, density: 2500, dispersion: 1, hot: true, colors: [(255,90,0)]),
            (name: "steam", kind: Gas, density: 1, dispersion: 2, lifetime: (60, 120), colors: [(220,220,230)]),
            (name: "smoke", kind: Gas, density: 2, dispersion: 1, lifetime: (20, 60), colors: [(60,60,60)]),
            (name: "fire",  kind: Fire, hot: true, lifetime: (10, 30), decays_into: "smoke", colors: [(255,200,0)]),
            (name: "wood",  kind: Static, density: 700, flammability: 40, colors: [(110,70,30)]),
        ],
        reactions: [
            (a: "lava", b: "water", a_into: "stone", b_into: "steam", chance: 255),
            (a: "fire", b: "water", a_into: "smoke", b_into: "water", chance: 200),
        ],
    )"#;

    #[test]
    fn loads_and_links_names() {
        let t = MaterialTable::from_ron(TEST_MATERIALS).unwrap();
        let fire = t.expect_id("fire");
        assert_eq!(t.fire(), fire);
        assert_eq!(t.phys(t.expect_id("wood")).burns_into, MaterialId::AIR, "burns to nothing by default");
        assert_eq!(t.phys(fire).decays_into, t.expect_id("smoke"));
        assert!(t.phys(t.expect_id("water")).interacts, "water reacts with lava");
        assert!(!t.phys(t.expect_id("stone")).active);
        assert_eq!(t.reactions(t.expect_id("water")).len(), 2);
    }

    #[test]
    fn reload_keeps_ids_stable() {
        let t = MaterialTable::from_ron(TEST_MATERIALS).unwrap();
        let water = t.expect_id("water");
        // Reordered, one new material, water now more dispersive.
        let edited = TEST_MATERIALS
            .replace(r#"(name: "sand","#, r#"(name: "gravel", kind: Powder, density: 1800, colors: [(90,90,90)]),
            (name: "sand","#)
            .replace("dispersion: 5", "dispersion: 9");
        let t2 = t.reload_from_ron(&edited).unwrap();
        assert_eq!(t2.expect_id("water"), water);
        assert_eq!(t2.phys(water).dispersion, 9);
        assert_eq!(t2.expect_id("gravel").0 as usize, t.len());
    }

    #[test]
    fn rejects_unknown_names() {
        let bad = TEST_MATERIALS.replace(r#"decays_into: "smoke""#, r#"decays_into: "smok""#);
        assert!(MaterialTable::from_ron(&bad).is_err());
    }
}
