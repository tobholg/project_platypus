//! Caves, planned (DESIGN §3.2 step 4, v2). Noise caves came in every width,
//! so a lot of them were just too narrow for the player; these are laid out
//! when the world is planned, sized in player units, the way Terraria's
//! tile runners carve: chambers, and tunnels that wander between them.
//!
//! - Chambers: ragged ellipses, small in the underground (the first layer
//!   is easy), bigger in the caverns and the deep. Some hold a pool.
//! - Tunnels: every chamber is joined to its neighbours (a spanning tree of
//!   nearest links, so they all connect, and some more for loops), each a
//!   wandering line at least 1.4 player heights wide.
//! - Crevices: a few extra links are cracks too thin for the player (throw a
//!   glow stick in), never the only way through; and dead-end fissures off
//!   some chambers, going nowhere.
//! - Room for the big ones: a steep tunnel is wide (48–60), and its ledges
//!   leave `ROOM_PAST` beside them, so a cave spider climbs past where the
//!   player jumps from ledge to ledge.
//! - Mouths: tunnels down from the surface into the nearest chamber.
//!
//! - Perched pockets: here and there a lens of water or oil sealed in the
//!   rock a few cells over a tunnel's ceiling or a chamber's (dig up into
//!   one and it comes down on you; its drips, falling from the ceiling
//!   under it, give it away: `game::hazards`).
//! - Loose roofs: some underground chambers' ceilings are loose sand or
//!   gravel, a few cells of it, ore glinting in it; disturb it (dig it, a
//!   blast, a quake) and it comes down (it trickles first: `game::hazards`).
//! - Firedamp: some underground chambers hold a layer of firedamp gas under
//!   their ceilings, coal seams striped through the rock round them. A naked
//!   flame sets it off (`game::hazards`); a safety lamp's flame turns blue
//!   near it.
//!
//! Noise only roughens the walls. A chunk asks only the shapes binned to it.
//!
//! Underground biomes (regions in the caverns and the deep; the rest keeps
//! its plain rock): fungal hollows (giant glowing mushrooms in the chambers,
//! sprouts on the floors, fungal soil walls), crystal caves (glowing crystal
//! spikes growing into the chambers), toxic grottos (acid in every chamber,
//! glowing crust on the walls). The walls and floors are dressed as a chunk
//! is made (lib.rs); what's shaped by a chamber is planned here.

use std::collections::HashMap;

use noise::{NoiseFn, Perlin};
use platypus_sim::CHUNK;
use platypus_sim::rng::Rng;

/// The player is 29 cells tall (canon42: drawn 42): tunnels are at least
/// this wide (5 blocks; it was 33 for a 23-tall player).
pub const MIN_TUNNEL: f32 = 40.0;
/// Crevices: this wide at most.
pub const MAX_CREVICE: f32 = 10.5;
/// Beside a ledge in a steep tunnel, at least this much open (a cave
/// spider is 24 wide).
pub const ROOM_PAST: f32 = 27.0;
/// A link this steep (its rise over its length) is a steep tunnel: wide.
const STEEP: f32 = 0.55;
const STEEP_WIDTH: (f32, f32) = (48.0, 60.0);

/// A cave's mouth in a hillside: the ground rises at least this much over
/// 60 cells there; the cave runs in this far, falling this much a cell;
/// this much rock over its roof at least; no two nearer than this.
const MOUTH_STEEP: i32 = 30;
const MOUTH_LONG: (f32, f32) = (130.0, 240.0);
const MOUTH_FALL: f32 = 0.28;
const MOUTH_ROOF: f32 = 6.0;
const MOUTH_APART: i32 = 420;

/// What a chamber's bottom holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pool {
    Water,
    Oil,
    Lava,
    Acid,
}

/// An underground biome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Zone {
    Fungal,
    Crystal,
    Toxic,
}

impl Zone {
    pub const ALL: [Zone; 3] = [Zone::Fungal, Zone::Crystal, Zone::Toxic];

    pub fn name(self) -> &'static str {
        match self {
            Zone::Fungal => "fungal hollows",
            Zone::Crystal => "crystal caves",
            Zone::Toxic => "toxic grottos",
        }
    }
}

/// Where an underground biome is: an ellipse.
#[derive(Clone, Debug)]
pub struct Area {
    pub zone: Zone,
    pub x: f32,
    pub y: f32,
    pub rx: f32,
    pub ry: f32,
}

impl Area {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        ((x - self.x) / self.rx).powi(2) + ((y - self.y) / self.ry).powi(2) < 1.0
    }
}

/// A crystal cluster growing into a chamber (`crate::crystal::Cluster`).
pub type CrystalCluster = crate::crystal::Cluster;

/// A chamber's room, floor to ceiling, as its ellipse has it, that a
/// mushroom can count on: the real, ragged walls (0.68 to 1.32 of its
/// radius) close the ceiling in to about this share.
const ROOM_SURE: f32 = 0.85;

/// A kind of giant mushroom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Species {
    /// A wide flat cap, spotted, glowing gills under it and strands hanging
    /// from its rim, on a stem that leans and has a ring.
    Parasol,
    /// A thin stalk with a glowing bulb on top (they grow in clusters).
    Lantern,
}

/// A giant mushroom standing in a chamber (background).
#[derive(Clone, Copy, Debug)]
pub struct Mushroom {
    pub species: Species,
    pub x: f32,
    pub foot: f32,
    pub top: f32,
    pub stem: f32,
    /// Cap half width (a parasol) or bulb radius (a lantern).
    pub cap: f32,
    /// How far the stem leans by its top (cells).
    pub lean: f32,
}

/// What a giant mushroom has at a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shroom {
    Stem,
    /// The cap: its shade (lighter spots, darker rim).
    Cap(u8),
    Gills,
    /// A strand hanging from a cap's rim, or a lantern's bulb.
    Glow,
}

/// A bracket fungus on a chamber's wall: a shelf to stand on (a platform).
#[derive(Clone, Copy, Debug)]
pub struct Shelf {
    /// Where it meets the wall, and which way it grows (+1 right, -1 left).
    pub x: f32,
    pub y: f32,
    pub dir: f32,
    pub len: f32,
}

/// The start valley's caverns (reference world): how many, how deep under
/// the ground (cells, to their roofs), how big (half width, half height),
/// and none this near the spawn.
const START_CAVERNS: usize = 8;
const START_DEPTH: (f32, f32) = (40.0, 240.0);
const START_SIZE: ((f32, f32), (f32, f32)) = ((48.0, 84.0), (28.0, 42.0));
const START_CLEAR: f32 = 450.0;

#[derive(Clone, Debug)]
pub struct Chamber {
    pub x: f32,
    pub y: f32,
    /// Half width and half height (cells).
    pub rx: f32,
    pub ry: f32,
    /// Liquid up to this height, if any.
    pub pool: Option<(Pool, f32)>,
    /// The underground biome it's in, if any.
    pub zone: Option<Zone>,
    pub crystals: Vec<CrystalCluster>,
    pub mushrooms: Vec<Mushroom>,
    pub shelves: Vec<Shelf>,
    /// A great hollow (`hollows.rs`), and the rock ledges out from its walls.
    pub great: bool,
    pub ledges: Vec<Shelf>,
    /// One of the start valley's caverns (something's: `lairs`).
    pub start: bool,
    /// Its ceiling loose, if it is (`Loose`).
    pub roof: Option<Loose>,
    /// Firedamp from this height up, if any (coal seams round it).
    pub gas: Option<f32>,
}

/// What a loose ceiling is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loose {
    Sand,
    Gravel,
}

/// Loose roofs: the share of the underground's chambers with one; how thick
/// (cells, out from the ceiling); how far down the chamber's sides it comes
/// (from the top, in its half heights); one block of ore (`NUGGET` cells
/// square) in this many in it.
const ROOF_CHANCE: f32 = 0.2;
const ROOF: f32 = 7.0;
const ROOF_DOWN: f32 = 0.55;
const NUGGET: i32 = 3;
const NUGGET_ONE_IN: u64 = 9;

/// Firedamp: the share of the underground's chambers (with no loose roof)
/// with a layer of it, how deep (down from the top, in its half heights);
/// how far its coal seams reach into the rock round it (cells).
const GAS_CHANCE: f32 = 0.12;
const GAS_DEEP: (f32, f32) = (0.7, 1.1);
const SEAM: f32 = 6.0;

#[derive(Clone, Debug)]
pub struct Tunnel {
    pub points: Vec<(f32, f32)>,
    /// Length along it at each point.
    pub along: Vec<f32>,
    pub width: f32,
    /// The chambers it joins (a mouth: `None`, it comes from the surface).
    pub joins: Option<(u32, u32)>,
}

impl Tunnel {
    pub fn crevice(&self) -> bool {
        self.width <= MAX_CREVICE
    }
}

/// How caves go at a depth: chamber sizes (half width, half height ranges),
/// spacing between chambers, tunnel widths.
struct Layer {
    rx: (f32, f32),
    ry: (f32, f32),
    spacing: f32,
    width: (f32, f32),
}

/// A lens of liquid sealed in the rock over a cave's ceiling (an ellipse).
#[derive(Clone, Debug)]
pub struct Pocket {
    pub x: f32,
    pub y: f32,
    pub rx: f32,
    pub ry: f32,
    pub kind: Pool,
}

/// Perched pockets: the share of tunnel stretches (and of chambers) in the
/// underground with one over them; their size (half width, half height);
/// how much rock holds them up (cells); and the rock all round them besides
/// (cells: nothing else opens into them).
const POCKET_CHANCE: f32 = 0.12;
const POCKET_SIZE: ((f32, f32), (f32, f32)) = ((9.0, 21.0), (5.0, 10.0));
const POCKET_ROOF: (f32, f32) = (3.0, 5.0);
const POCKET_SEALED: f32 = 3.0;

/// Per chunk: the chambers and (tunnel, segment)s touching it.
type Bins = HashMap<(i32, i32), (Vec<u32>, Vec<(u32, u32)>)>;

pub struct Caves {
    pub areas: Vec<Area>,
    /// The great lake halls (`Hall`).
    pub halls: Vec<Hall>,
    /// The underground seas (`Sea`).
    pub seas: Vec<Sea>,
    pub chambers: Vec<Chamber>,
    pub tunnels: Vec<Tunnel>,
    pub pockets: Vec<Pocket>,
    bins: Bins,
    /// Per chunk: the pockets touching it.
    pocket_bins: HashMap<(i32, i32), Vec<u32>>,
    rim: Perlin,
}

/// What grows out of a cave's wall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Growth {
    /// A faceted crystal prism hanging into or jutting out of a chamber (with
    /// its structural 3D facet shade).
    Crystal(u8),
    /// Dark fractured mineral root collar anchoring a crystal bouquet into rock.
    CrystalCollar,
    /// A bracket fungus (a platform).
    Shelf,
    /// A rock ledge in a steep tunnel.
    Ledge,
}

/// What a cave puts at a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    Air,
    Pool(Pool),
    /// Something grown from a wall: there only if `root` (a cell in that
    /// wall) is still rock once every cave is carved (another cave, or a
    /// cavern, may have taken the wall away: then it would float). `inside`:
    /// the cell is in the cave's open space (else in its rock).
    Grown { what: Growth, root: (i32, i32), inside: bool },
    /// The rock right round an acid pool (under it and beside it, up to
    /// just over its level): acid-proof crust, so the acid can't eat its
    /// way out and drain away.
    Lining,
    /// A loose ceiling's sand or gravel; `ore`: a nugget of ore in it.
    Loose { what: Loose, ore: bool },
    /// Firedamp, gathered under a chamber's ceiling.
    Gas,
    /// A coal seam in the rock round firedamp.
    Seam,
}

/// How thick an acid pool's lining is (cells).
const LINING: f32 = 4.5;
/// How far past a chamber's edge anything of it may be (cells: a lining, a
/// loose roof).
const EDGE: f32 = if LINING > ROOF { LINING } else { ROOF };

fn unit(rng: &mut Rng) -> f32 {
    rng.next_u32() as f32 / u32::MAX as f32
}

fn range(rng: &mut Rng, (lo, hi): (f32, f32)) -> f32 {
    lo + unit(rng) * (hi - lo)
}

/// Distance from p to the segment a–b.
fn to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) };
    let (qx, qy) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt()
}

/// What the plan tells caves about the world.
pub struct Ground<'a> {
    pub width: i32,
    /// Where caves may be: (lowest y, highest y).
    pub span: (i32, i32),
    /// First air above the ground per column; water surface per column (0:
    /// none).
    pub surface: &'a [i32],
    /// How mountainous each column is (0 … 1): there the ground as made
    /// strays from the planned (overhangs, ledges).
    pub rugged: &'a [f32],
    pub water: &'a [i32],
    /// The top of the caverns and of the deep (the layers change there).
    pub caverns_top: i32,
    pub deep_top: i32,
    /// How far the caverns' floor wanders up or down from `deep_top`, and
    /// how far from a stretch of the water table's end its dam reaches.
    pub floor_wave: i32,
    pub dam: i32,
    /// Keep mouths away from here (the spawn).
    pub spawn_x: i32,
    /// The start valley (from x, to x): its shallow caverns are put first.
    pub start: (i32, i32),
    /// The world's size against the reference world's (sizes, counts).
    pub scale: crate::plan::Scale,
    /// The caverns' stretches of one water table each (a great hall is set
    /// in one, so it cuts the hall where its lake's surface is; not in a
    /// sea's), and the seas.
    pub stretches: &'a [crate::plan::Stretch],
    pub seas: &'a [Sea],
}

/// Planned water chambers. Ordinary flooded tunnels have no basin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basin {
    Lake,
    Sea,
}

/// An underground sea: a vast basin in the lower caverns, three quarters
/// water (its stretch's table is its own), a ragged air gap under its
/// roof. A flatter floor with ribs of rock rising off it, a domed roof,
/// its sides swaying and ragged at every scale.
#[derive(Clone, Debug)]
pub struct Sea {
    pub x: f32,
    pub y: f32,
    pub rx: f32,
    pub ry: f32,
    /// Its water's level.
    pub table: i32,
}

impl Sea {
    /// Inside it?
    fn holds(&self, x: f32, y: f32, rim: &Perlin) -> bool {
        let (xf, yf) = (x as f64, y as f64);
        // (Swaying: its middle leans this way and that going up.)
        let sway = self.rx * 0.12 * rim.get([yf / 1_400.0, self.x as f64 / 977.0]) as f32;
        let (dx, dy) = ((x - self.x - sway) / self.rx, (y - self.y) / self.ry);
        if dx.abs() > 1.35 || dy.abs() > 1.35 {
            return false;
        }
        // A flatter floor, a dome over.
        let e = if dy < 0.0 { 3.0 } else { 2.2 };
        let r = (dx.abs().powf(e) + dy.abs().powf(e)).powf(1.0 / e);
        let ragged = 0.1 * rim.get([xf / 800.0, yf / 800.0 + 300.0]) as f32 + 0.05 * rim.get([xf / 180.0, yf / 180.0 + 310.0]) as f32 + 0.02 * rim.get([xf / 45.0, yf / 45.0 + 320.0]) as f32;
        // (Ribs of rock off its floor.)
        let ribs = if dy < 0.0 { 0.16 * (rim.get([xf / 520.0, 330.0]) as f32).max(0.0) * -dy } else { 0.0 };
        r < 1.0 + ragged - ribs
    }
}

/// A great lake hall: a huge chamber in the caverns, set where the water
/// table cuts it two thirds of the way up, so its lake fills most of it
/// and a vault of air stands over it (the tunnels into it share the
/// table, so its water's level with theirs and nothing pours). A domed
/// roof, a flatter bed, ragged walls; the roof studded with glowworms
/// (lib.rs). Its size is all it needs.
#[derive(Clone, Debug)]
pub struct Hall {
    pub x: f32,
    pub y: f32,
    pub rx: f32,
    pub ry: f32,
}

/// Great halls: so many a reference world's width, this big (half-width,
/// half-height: cells), their lake this share of their height up.
const HALLS: f64 = 2.0;
/// (Times the world's `grand`: a great hall's the greatest of its kind.)
const HALL_RX: (f32, f32) = (480.0, 780.0);
const HALL_RY: (f32, f32) = (220.0, 400.0);
const HALL_LAKE: f32 = 0.67;
/// Kept this far (cells) over the caverns' floor and under their top.
const HALL_ROOM: (f32, f32) = (90.0, 140.0);
/// A sea's branches: a tube for every so many cells of its half-width, and
/// as many bays; tubes this long (in a sea as tall as the greatest; shorter
/// in a shallower one) and wide, bays this deep and wide; this share of the
/// tubes climb past its level; kept this far from its stretch's dams and
/// the caverns' floor and top.
const SEA_TUBE_EVERY: f32 = 500.0;
const SEA_TUBE: ((f32, f32), (f32, f32)) = ((300.0, 1_500.0), (MIN_TUNNEL + 1.0, 52.0));
const SEA_BAY: ((f32, f32), (f32, f32)) = ((120.0, 320.0), (90.0, 170.0));
const SEA_CLIMBS: f32 = 0.25;
const SEA_EDGE: f32 = 160.0;

impl Hall {
    /// Inside it?
    fn holds(&self, x: f32, y: f32, rim: &Perlin) -> bool {
        let (dx, dy) = ((x - self.x) / self.rx, (y - self.y) / self.ry);
        if dx.abs() > 1.25 || dy.abs() > 1.25 {
            return false;
        }
        // A flatter bed (rounder going down), a dome over; ragged walls.
        let r = if dy < 0.0 { (dx.abs().powi(3) + dy.abs().powi(3)).cbrt() } else { (dx * dx + dy * dy).sqrt() };
        let ragged = 1.0 + 0.07 * rim.get([x as f64 / 95.0, y as f64 / 95.0]) as f32 + 0.03 * rim.get([x as f64 / 23.0, y as f64 / 23.0 + 50.0]) as f32;
        r < ragged
    }
}

impl Caves {
    pub fn plan(seed: u64, g: &Ground) -> Caves {
        let mut rng = Rng::seeded(&[seed, 0xCA7E5]);
        let surface = |x: i32| g.surface[x.clamp(0, g.width - 1) as usize];
        let wet = |x: i32| g.water[x.clamp(0, g.width - 1) as usize] > 0;
        // (Under water, deep enough under the bed beside it too: the
        // ocean's bed drops steeply, and a chamber beside the slope would
        // drain it; `WorldPlan::by_the_sea` walls off the rest.)
        let seal = crate::plan::OCEAN_SEAL;
        let seabed = |x0: i32, x1: i32| (x0 - seal..=x1 + seal).step_by(12).filter(|&x| wet(x)).map(surface).min();
        let edge = 60.0;
        let layer = |y: f32| {
            if y >= g.caverns_top as f32 {
                // The underground (and inside the mountains): small, easy.
                Layer { rx: (39.0, 90.0), ry: (27.0, 51.0), spacing: 300.0, width: (43.0, 54.0) }
            } else if y >= g.deep_top as f32 {
                Layer { rx: (67.5, 210.0), ry: (42.0, 120.0), spacing: 495.0, width: (43.0, 60.0) }
            } else {
                Layer { rx: (82.5, 255.0), ry: (52.5, 150.0), spacing: 570.0, width: (47.0, 66.0) }
            }
        };

        let (lo, hi) = g.span;
        // Underground biomes: two of each (one in a small world), in the
        // caverns (toxic grottos in the deep too), apart from each other.
        let mut areas: Vec<Area> = Vec::new();
        let (sw, sh) = (g.scale.size.0 as f32, g.scale.size.1 as f32);
        // (Two of each in the reference world, one at the least.)
        let each = ((2.0 * g.scale.count).round() as usize).max(1);
        for zone in Zone::ALL {
            let mut placed = 0;
            for _ in 0..400 {
                if placed == each {
                    break;
                }
                let (rx, ry) = (range(&mut rng, (1_350.0, 2_250.0)) * sw.max(0.3), range(&mut rng, (675.0, 1_125.0)) * sh.max(0.3));
                let x = rx + 900.0 + unit(&mut rng) * (g.width as f32 - 2.0 * rx - 1_800.0);
                let (ylo, yhi) = if zone == Zone::Toxic { (lo as f32 + ry, g.caverns_top as f32 - ry) } else { (g.deep_top as f32 + ry * 0.5, g.caverns_top as f32 - ry * 0.7) };
                if yhi <= ylo {
                    continue;
                }
                let y = ylo + unit(&mut rng) * (yhi - ylo);
                if areas.iter().any(|a| ((a.x - x) / (a.rx + rx)).powi(2) + ((a.y - y) / (a.ry + ry)).powi(2) < 1.0) {
                    continue;
                }
                areas.push(Area { zone, x, y, rx, ry });
                placed += 1;
            }
        }
        let zone_at = |x: f32, y: f32| areas.iter().find(|a| a.contains(x, y)).map(|a| a.zone);

        // Chambers: tries spread over the span, kept apart by their layer's
        // spacing, under enough ground (more under lakes and the sea).
        let area = g.width as f64 * (hi - lo) as f64;
        let tries = (area / (225.0 * 225.0)) as usize;
        let mut chambers: Vec<Chamber> = Vec::new();
        let cell = 600.0;
        let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        let key = |x: f32, y: f32| ((x / cell).floor() as i32, (y / cell).floor() as i32);
        // The start valley's caverns first: shallow, across it (none right
        // under the spawn), dry, each something's (`lairs`).
        let starts = ((START_CAVERNS as f64 * g.scale.size.0).round() as usize).max(3);
        let (s0, s1) = (g.start.0 as f32 + 300.0, g.start.1 as f32 - 300.0);
        let mut srng = Rng::seeded(&[seed, 0x57A2]);
        for i in 0..starts {
            for _try in 0..40 {
                let x = s0 + (i as f32 + 0.2 + 0.6 * unit(&mut srng)) / starts as f32 * (s1 - s0);
                // (None under the meadow round the spawn: a 165th of the world
                // either side, ~1 200 cells of the large one.)
                if (x - g.spawn_x as f32).abs() < START_CLEAR.max(g.width as f32 / 165.0) || (x as i32 - 120..x as i32 + 120).step_by(15).any(wet) {
                    continue;
                }
                let (rx, ry) = (range(&mut srng, START_SIZE.0), range(&mut srng, START_SIZE.1));
                let top = ((x - rx) as i32..=(x + rx) as i32).step_by(12).map(surface).min().unwrap_or(0) as f32;
                let y = top - range(&mut srng, START_DEPTH) - ry;
                if y - ry < lo as f32 {
                    continue;
                }
                let (kx, ky) = key(x, y);
                grid.entry((kx, ky)).or_default().push(chambers.len());
                chambers.push(Chamber { x, y, rx, ry, pool: None, zone: None, crystals: Vec::new(), mushrooms: Vec::new(), shelves: Vec::new(), great: false, ledges: Vec::new(), start: true, roof: None, gas: None });
                break;
            }
        }
        for _ in 0..tries {
            let x = unit(&mut rng) * g.width as f32;
            let y = lo as f32 + unit(&mut rng) * (hi - lo) as f32;
            let l = layer(y);
            let (rx, ry) = (range(&mut rng, l.rx), range(&mut rng, l.ry));
            let cover = if wet(x as i32) { 210.0 } else { 67.5 };
            let top = ((x - rx) as i32..=(x + rx) as i32).step_by(12).map(surface).min().unwrap_or(0) as f32;
            if seabed((x - rx) as i32, (x + rx) as i32).is_some_and(|b| y + ry + 210.0 > b as f32) || y + ry + cover > top || y - ry < lo as f32 || x - rx < edge || x + rx > g.width as f32 - edge {
                continue;
            }
            let (kx, ky) = key(x, y);
            let near = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (kx + dx, ky + dy))).flat_map(|k| grid.get(&k).into_iter().flatten()).any(|&j| {
                let c: &Chamber = &chambers[j];
                ((c.x - x).powi(2) + (c.y - y).powi(2)).sqrt() < l.spacing.max(layer(c.y).spacing) * 0.5 + (rx + c.rx) * 0.5
            });
            if near {
                continue;
            }
            // Some hold a pool: water mostly, oil and acid often enough to
            // meet, lava deep down; in the toxic grottos, every one acid.
            let zone = zone_at(x, y);
            let pool = if zone == Some(Zone::Toxic) {
                Some((Pool::Acid, y - ry + 2.0 * ry * range(&mut rng, (0.25, 0.45))))
            } else if unit(&mut rng) < 0.3 {
                let kind = if y < g.deep_top as f32 && unit(&mut rng) < 0.5 {
                    Pool::Lava
                } else if unit(&mut rng) < 0.15 {
                    Pool::Oil
                } else {
                    Pool::Water
                };
                Some((kind, y - ry + 2.0 * ry * range(&mut rng, (0.2, 0.4))))
            } else {
                None
            };
            // More oil and acid (the acid in an acid-proof lining), by a
            // roll of its own (so the rest of the plan comes out as it did):
            // a few dry chambers get a pool of one, and some water pools
            // are one instead.
            let roll = |salt: u64| (platypus_sim::rng::hash(&[seed, salt, x.to_bits() as u64, y.to_bits() as u64]) % 10_000) as f32 / 10_000.0;
            let pool = match pool {
                None if roll(0x0A11) < 0.18 => Some((if roll(0x0A12) < 0.5 { Pool::Oil } else { Pool::Acid }, y - ry + 2.0 * ry * (0.2 + 0.2 * roll(0x0A13)))),
                Some((Pool::Water, level)) if roll(0x0A14) < 0.45 => Some((if roll(0x0A15) < 0.45 { Pool::Oil } else { Pool::Acid }, level)),
                p => p,
            };
            grid.entry((kx, ky)).or_default().push(chambers.len());
            chambers.push(Chamber { x, y, rx, ry, pool, zone, crystals: Vec::new(), mushrooms: Vec::new(), shelves: Vec::new(), great: false, ledges: Vec::new(), start: false, roof: None, gas: None });
        }

        // Great lake halls, each inside one stretch of the water table (one
        // level across its lake), cut by it two thirds of the way up, room
        // left over the caverns' floor and under their top; apart, away
        // from the start valley.
        let mut halls: Vec<Hall> = Vec::new();
        let mut hrng = Rng::seeded(&[seed, 0x4A11]);
        let want = ((HALLS * g.scale.count).round() as usize).max(1);
        let grand = g.scale.grand() as f32;
        for _ in 0..want * 40 {
            if halls.len() >= want {
                break;
            }
            let st = g.stretches[(unit(&mut hrng) * g.stretches.len() as f32) as usize % g.stretches.len().max(1)];
            if st.sea {
                continue;
            }
            let table = st.table as f32;
            let rx = range(&mut hrng, HALL_RX) * sw.max(0.3) * grand;
            let edge = rx + 120.0 + g.dam as f32;
            let (s0, s1) = (st.x0 as f32 + edge, st.x1.min(g.width) as f32 - edge);
            if s1 <= s0 {
                continue;
            }
            let x = s0 + unit(&mut hrng) * (s1 - s0);
            if x + rx > g.start.0 as f32 - 600.0 && x - rx < g.start.1 as f32 + 600.0 {
                continue;
            }
            // (As tall as it can be, up to its pick: its bed over the
            // caverns' floor, its roof under their top.)
            let lake = 2.0 * HALL_LAKE;
            let most = ((table - (g.deep_top + g.floor_wave) as f32 - HALL_ROOM.0) / lake).min((g.caverns_top as f32 - HALL_ROOM.1 - table) / (2.0 - lake));
            let ry = (range(&mut hrng, HALL_RY) * sh.max(0.3) * grand).min(most);
            if ry < HALL_RY.0 * 0.6 * sh.max(0.3) * grand {
                continue;
            }
            // (Its bed `lake` of its half-height under the table.)
            let y = table + ry - lake * ry;
            if halls.iter().any(|h| (h.x - x).abs() < (h.rx + rx) * 1.3 + 400.0) {
                continue;
            }
            halls.push(Hall { x, y, rx, ry });
        }

        // Links: each chamber to its nearest few; a spanning tree of them
        // (shortest first) so every chamber connects, then some more for
        // loops, a few of those as crevices.
        let mut links: Vec<(f32, usize, usize)> = Vec::new();
        for (i, c) in chambers.iter().enumerate() {
            let (kx, ky) = key(c.x, c.y);
            let mut near: Vec<(f32, usize)> = (-2..=2)
                .flat_map(|dy| (-2..=2).map(move |dx| (kx + dx, ky + dy)))
                .flat_map(|k| grid.get(&k).into_iter().flatten())
                .filter(|&&j| j != i)
                .map(|&j| (((chambers[j].x - c.x).powi(2) + (chambers[j].y - c.y).powi(2)).sqrt(), j))
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            for &(d, j) in near.iter().take(4) {
                if i < j {
                    links.push((d, i, j));
                }
            }
        }
        links.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut parent: Vec<usize> = (0..chambers.len()).collect();
        fn root(p: &mut [usize], mut i: usize) -> usize {
            while p[i] != i {
                p[i] = p[p[i]];
                i = p[i];
            }
            i
        }
        let mut tunnels = Vec::new();
        let noise = Perlin::new((seed as u32).wrapping_mul(2654435761) ^ 0x7E1);
        for (n, &(d, i, j)) in links.iter().enumerate() {
            let (ri, rj) = (root(&mut parent, i), root(&mut parent, j));
            let tree = ri != rj;
            if tree {
                parent[ri] = rj;
            } else if unit(&mut rng) > 0.3 {
                continue;
            }
            let (a, b) = (&chambers[i], &chambers[j]);
            let l = layer(a.y.min(b.y));
            let width = if !tree && unit(&mut rng) < 0.2 { range(&mut rng, (4.5, MAX_CREVICE)) } else { range(&mut rng, l.width) };
            // (Steep: wide, room past its ledges. In the underground, now
            // and then a gallery. By rolls of their own, so the rest of the
            // plan comes out as it did.)
            let roll = |salt: u64| (platypus_sim::rng::hash(&[seed, salt, i as u64, j as u64]) % 10_000) as f32 / 10_000.0;
            let width = if width <= MAX_CREVICE {
                width
            } else if (b.y - a.y).abs() / d.max(1.0) > STEEP {
                width.max(STEEP_WIDTH.0 + (STEEP_WIDTH.1 - STEEP_WIDTH.0) * roll(0x57E3))
            } else if a.y.min(b.y) >= g.caverns_top as f32 && roll(0x6A11) < 0.1 {
                60.0 + 18.0 * roll(0x6A12)
            } else {
                width
            };
            let mut t = wander((a.x, a.y), (b.x, b.y), width, d, &noise, n as f64);
            t.joins = Some((i as u32, j as u32));
            tunnels.push(t);
        }

        // Fissures: from about a third of the chambers, a crack going off
        // into the rock and ending there (a glow stick's worth of mystery;
        // never a way anywhere).
        for (i, c) in chambers.iter().enumerate() {
            let roll = |salt: u64| (platypus_sim::rng::hash(&[seed, salt, i as u64]) % 10_000) as f32 / 10_000.0;
            if roll(0xF155) >= 0.35 || c.pool.is_some() {
                continue;
            }
            let a = roll(0xF156) * std::f32::consts::TAU;
            let (ux, uy) = (a.cos(), a.sin() * 0.6);
            let from = (c.x + ux * c.rx * 0.8, c.y + uy * c.ry * 0.8);
            let len = 80.0 + 140.0 * roll(0xF157);
            let to = (from.0 + ux * len, from.1 + uy * len);
            if to.0 < edge || to.0 > g.width as f32 - edge || to.1 < lo as f32 || to.1 > surface(to.0 as i32) as f32 - 60.0 {
                continue;
            }
            let w = 3.0 + 5.0 * roll(0xF158);
            tunnels.push(wander(from, to, w, len, &noise, 20_000.0 + i as f64));
        }

        // Mouths: caves in the hillsides. Where a bank, a scarp or a
        // mountain's side stands steep and high enough to roof one, a cave
        // opens at its foot and runs in under the hill, falling a little,
        // then winds down to the nearest chamber: a way to walk into the
        // underground (no pit in flat ground). On dry land, away from the
        // spawn, apart from each other.
        let want = (40.0 * g.scale.count).round().max(4.0) as usize;
        let clear = (g.width / 130).max(375);
        // Index the same samples tested below by horizontal reach. Include
        // one extra cell for roundoff on the endpoints. Each new mouth is
        // a tunnel too, and must participate in all later tests.
        const STRIP: i32 = 256;
        let mut strips = vec![Vec::new(); (g.width / STRIP + 1) as usize];
        let strip = |x: i32| (x.clamp(0, g.width) / STRIP) as usize;
        let index_tunnel = |strips: &mut [Vec<usize>], i: usize, t: &Tunnel| {
            let (lo, hi) = t.points.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &(x, _)| (lo.min(x), hi.max(x)));
            let reach = 46.0 + t.width / 2.0;
            for ids in &mut strips[strip((lo - reach) as i32)..=strip((hi + reach) as i32)] {
                ids.push(i);
            }
        };
        for (i, t) in tunnels.iter().enumerate() {
            index_tunnel(&mut strips, i, t);
        }
        let mut made = 0;
        let mut x = 450;
        while x < g.width - 450 && made < want * 2 {
            let rise = surface(x + 30) - surface(x - 30);
            let dir = if rise > 0 { 1 } else { -1 };
            if rise.abs() < MOUTH_STEEP || (x - g.spawn_x).abs() < clear {
                x += 20;
                continue;
            }
            // Down to where the steep of it starts: its mouth's there.
            // (A foot to walk in from: not half way up a mountain's face.)
            let mut xm = x;
            let mut foot = false;
            for _ in 0..60 {
                if (surface(xm) - surface(xm - dir * 12)) * 5 < 12 * 3 {
                    foot = true;
                    break;
                }
                xm -= dir * 6;
            }
            let hm = surface(xm);
            let long = range(&mut rng, MOUTH_LONG);
            let w = range(&mut rng, (MIN_TUNNEL, 46.0));
            let at = |d: f32| (xm as f32 + dir as f32 * d, hm as f32 + w / 2.0 - 2.0 - MOUTH_FALL * d.max(0.0));
            // (Roofed all the way in, from a little inside its mouth; dry.)
            let roofed = (60..=long as i32 + 40).step_by(4).all(|d| {
                let (cx, cy) = at(d as f32);
                surface(cx as i32) as f32 >= cy + w / 2.0 + MOUTH_ROOF
            });
            if !foot || !roofed || (xm - 260..=xm + 260).step_by(20).any(|x| g.rugged[x.clamp(0, g.width - 1) as usize] > 0.25) || (xm - 150..xm + 150).step_by(15).any(wet) || xm < 450 || xm > g.width - 450 {
                x += 20;
                continue;
            }
            // (Nor over another cave's way down: a pit at its door.)
            let pit = strips[strip(xm)].iter().any(|&i| {
                let t = &tunnels[i];
                t.points.windows(2).any(|q| {
                    (0..=8).any(|k| {
                        let f = k as f32 / 8.0;
                        let (qx, qy) = (q[0].0 + (q[1].0 - q[0].0) * f, q[0].1 + (q[1].1 - q[0].1) * f);
                        (qx - xm as f32).abs() < 45.0 + t.width / 2.0 && qy > hm as f32 - 60.0 - t.width / 2.0 && qy < hm as f32 + 60.0
                    })
                })
            });
            // (Nor over a chamber that lies shallow under its door.)
            let pit = pit || chambers.iter().any(|c| (c.x - xm as f32).abs() < c.rx + 70.0 && c.y > hm as f32 - 190.0);
            if pit {
                x += 20;
                continue;
            }
            let (out, inner) = (at(-12.0), at(long));
            let mut points = vec![out, at(long * 0.5), inner];
            // On down to the nearest chamber under it, if one's in reach
            // (else it's a cave in the hill, and that's all).
            // (One further in under the hill: not back under its own door.)
            let near = chambers.iter().filter(|c| c.y < inner.1 - 90.0 && (c.x - inner.0) * dir as f32 > -(long * 0.45)).min_by(|a, b| {
                let da = (a.x - inner.0).powi(2) + (a.y - inner.1).powi(2);
                let db = (b.x - inner.0).powi(2) + (b.y - inner.1).powi(2);
                da.total_cmp(&db)
            });
            if let Some(c) = near {
                let d = ((c.x - inner.0).powi(2) + (c.y - inner.1).powi(2)).sqrt();
                if d <= 1_050.0 {
                    points.extend(wander(inner, (c.x, c.y), w, d, &noise, 10_000.0 + made as f64).points.into_iter().skip(1));
                }
            }
            let mut along = vec![0.0];
            for p in points.windows(2) {
                along.push(along.last().expect("starts at 0") + ((p[1].0 - p[0].0).powi(2) + (p[1].1 - p[0].1).powi(2)).sqrt());
            }
            tunnels.push(Tunnel { points, along, width: w, joins: None });
            let i = tunnels.len() - 1;
            index_tunnel(&mut strips, i, &tunnels[i]);
            made += 1;
            x = xm.max(x) + MOUTH_APART;
        }

        // Half the start caverns open to the surface (a way in from the
        // valley), from beside them.
        for (i, c) in chambers.iter().enumerate().filter(|(_, c)| c.start) {
            if !(platypus_sim::rng::hash(&[seed, 0x0B0C, i as u64]) % 100 < 55) {
                continue;
            }
            let side = if platypus_sim::rng::hash(&[seed, 0x0B0D, i as u64]).is_multiple_of(2) { 1.0 } else { -1.0 };
            let x = c.x + side * (c.rx + 70.0);
            let top = (x, surface(x as i32) as f32 + 6.0);
            let d = ((c.x - top.0).powi(2) + (c.y - top.1).powi(2)).sqrt();
            tunnels.push(wander(top, (c.x, c.y), MIN_TUNNEL + 1.0, d, &noise, 30_000.0 + i as f64));
        }

        // Each sea's branches: tubes off its walls and floor winding out into
        // the rock (some climbing past its level into dry air, an air
        // pocket at their end), and sea caves: short wide bays in its
        // walls. All in its stretch, short of the dams at its ends.
        for (si, sea) in g.seas.iter().enumerate() {
            // Neighbouring seas share a height. Select the rock around this
            // sea by its horizontal extent so its bays stay local.
            let x = sea.x as i32;
            let Some(st) = g.stretches.iter().find(|st| st.sea && (st.x0..st.x1).contains(&x)) else { continue };
            let (x0, x1) = (st.x0 as f32 + g.dam as f32 + SEA_EDGE, st.x1 as f32 - g.dam as f32 - SEA_EDGE);
            let floor = (g.deep_top + g.floor_wave) as f32 + SEA_EDGE;
            let table = sea.table as f32;
            let size = (sea.ry / 2_000.0).clamp(0.3, 1.0);
            let mut trng = Rng::seeded(&[seed, 0x70BE, si as u64]);
            let n = ((sea.rx / SEA_TUBE_EVERY) as usize).max(3);
            for k in 0..n * 2 {
                let bay = k >= n;
                let climbs = !bay && unit(&mut trng) < SEA_CLIMBS;
                // (On its wall or floor, under its level (its water's up to
                // half its half-height over its middle): a climbing one high
                // on a wall.)
                let lo = if climbs { 0.03 } else { -0.5 };
                let a = std::f32::consts::PI * if unit(&mut trng) < 0.5 { range(&mut trng, (lo, 0.14)) } else { 1.0 - range(&mut trng, (lo, 0.14)) };
                let (c, s) = (a.cos(), a.sin());
                let at = (sea.x + sea.rx * c * 0.97, sea.y + sea.ry * s * 0.97);
                let out = (c * sea.rx, s * sea.ry);
                let turn = range(&mut trng, (-0.7, 0.7));
                let l = (out.0 * out.0 + out.1 * out.1).sqrt().max(1.0);
                let dir = ((out.0 * turn.cos() - out.1 * turn.sin()) / l, (out.0 * turn.sin() + out.1 * turn.cos()) / l);
                let (len, width) = if bay { (range(&mut trng, SEA_BAY.0), range(&mut trng, SEA_BAY.1)) } else { (range(&mut trng, SEA_TUBE.0) * size, range(&mut trng, SEA_TUBE.1)) };
                let mut end = (at.0 + dir.0 * len, at.1 + dir.1 * len);
                if climbs {
                    end.1 = table + range(&mut trng, (80.0, 350.0)) * size;
                }
                end = (end.0.clamp(x0, x1), end.1.clamp(floor, g.caverns_top as f32 - SEA_EDGE));
                let d = ((end.0 - at.0).powi(2) + (end.1 - at.1).powi(2)).sqrt();
                if d < 40.0 {
                    continue;
                }
                tunnels.push(wander(at, end, width, d, &noise, 50_000.0 + (si * 1_000 + k) as f64));
            }
        }

        // A pool stays below where any tunnel comes into its chamber, or it
        // would run out into the tunnel (no pool if that leaves too little).
        for tun in &tunnels {
            for &(px, py) in &tun.points {
                let (kx, ky) = key(px, py);
                let near: Vec<usize> = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (kx + dx, ky + dy))).flat_map(|k| grid.get(&k).into_iter().flatten().copied()).collect();
                for i in near {
                    let c = &mut chambers[i];
                    if c.pool.is_none() {
                        continue;
                    }
                    let (dx, dy) = ((px - c.x) / c.rx, (py - c.y) / c.ry);
                    if dx * dx + dy * dy < 1.6 {
                        let entry = py - tun.width * 0.65 - 3.0;
                        if let Some((_, level)) = &mut c.pool {
                            *level = level.min(entry);
                        }
                    }
                }
            }
        }
        for c in &mut chambers {
            if c.pool.is_some_and(|(_, level)| level < c.y - c.ry * 0.8) {
                c.pool = None;
            }
        }

        // What grows in the biomes' chambers: crystals from the walls (not
        // where a tunnel comes in), giant mushrooms on the floors.
        let mut ways: Vec<Vec<f32>> = vec![Vec::new(); chambers.len()];
        for t in &tunnels {
            if let Some((a, b)) = t.joins {
                let n = t.points.len();
                let (p0, p1) = (t.points[0], t.points[1.min(n - 1)]);
                let (q0, q1) = (t.points[n - 1], t.points[n.saturating_sub(2)]);
                ways[a as usize].push((p1.1 - p0.1).atan2(p1.0 - p0.0));
                ways[b as usize].push((q1.1 - q0.1).atan2(q1.0 - q0.0));
            }
        }
        let rim = Perlin::new((seed as u32) ^ 0xC0FE);
        for (ci, (c, ways)) in chambers.iter_mut().zip(&ways).enumerate() {
            match c.zone {
                Some(Zone::Crystal) => {
                    // Radiating hexagonal quartz bouquets sprouting organically
                    // from ceilings (~52%), side walls (~30%), and floors (~18%),
                    // anchored directly on the chamber's ragged rim!
                    let clusters = (4.0 + (c.rx + c.ry) / 26.0) as usize;
                    let k = ((c.rx + c.ry) as f64 / 2.0 / 90.0).max(0.8);
                    for _ in 0..clusters {
                        let pick = unit(&mut rng);
                        let ang = if pick < 0.52 {
                            // Ceiling chandelier arc
                            range(&mut rng, (0.35, std::f32::consts::PI - 0.35))
                        } else if pick < 0.82 {
                            // Splayed side wall prism fan (left or right)
                            if unit(&mut rng) < 0.5 {
                                range(&mut rng, (-0.32, 0.32))
                            } else {
                                std::f32::consts::PI + range(&mut rng, (-0.32, 0.32))
                            }
                        } else {
                            // Compact floor crystal rosette
                            -std::f32::consts::FRAC_PI_2 + range(&mut rng, (-0.75, 0.75))
                        };
                        let clear = ways.iter().all(|w| {
                            let d = (ang - w).rem_euclid(std::f32::consts::TAU);
                            d.min(std::f32::consts::TAU - d) > 0.42
                        });
                        if !clear {
                            continue;
                        }
                        let (dx, dy) = (ang.cos(), ang.sin());
                        let a64 = ang as f64;
                        let n = rim.get([a64.cos() * k, a64.sin() * k, ci as f64 * 0.37]) * 0.85
                            + rim.get([a64.cos() * k * 2.5, a64.sin() * k * 2.5, ci as f64 * 0.37 + 9.1]) * 0.15;
                        let rim_r = 1.0 + 0.32 * n as f32;
                        let wx = c.x + c.rx * dx * rim_r;
                        let wy = c.y + c.ry * dy * rim_r;
                        // Inward normal pointing into the open chamber.
                        let (ix, iy) = (-dx / c.rx.max(1.0), -dy / c.ry.max(1.0));
                        let ilen = ix.hypot(iy).max(1e-4);
                        let axis = (ix / ilen, iy / ilen);
                        let room = (c.rx.min(c.ry) * 1.65).max(24.0);
                        let (main_len, main_half, sec, back) = if pick < 0.52 {
                            // Hanging ceiling chandelier
                            (
                                (room * range(&mut rng, (0.24, 0.48))).clamp(18.0, 56.0),
                                range(&mut rng, (4.2, 8.8)),
                                2 + (rng.next_u32() % 3) as usize,
                                2 + (rng.next_u32() % 3) as usize,
                            )
                        } else if pick < 0.82 {
                            // Wall-mounted splayed prism fan
                            (
                                (room * range(&mut rng, (0.18, 0.36))).clamp(15.0, 38.0),
                                range(&mut rng, (3.4, 6.8)),
                                2 + (rng.next_u32() % 2) as usize,
                                2 + (rng.next_u32() % 2) as usize,
                            )
                        } else {
                            // Floor crystal rosette (compact so movement stays smooth)
                            (
                                (room * range(&mut rng, (0.12, 0.24))).clamp(11.0, 24.0),
                                range(&mut rng, (3.0, 5.6)),
                                2 + (rng.next_u32() % 2) as usize,
                                2 + (rng.next_u32() % 2) as usize,
                            )
                        };
                        let anchor = (wx - axis.0 * 2.0, wy - axis.1 * 2.0);
                        let root_cell = ((wx - axis.0 * 5.0) as i32, (wy - axis.1 * 5.0) as i32);
                        let collar_rx = main_half * 1.9 + 2.5;
                        let collar_ry = main_half * 1.3 + 2.0;
                        c.crystals.push(CrystalCluster::build_bouquet(
                            &mut rng,
                            anchor,
                            root_cell,
                            axis,
                            main_len,
                            main_half,
                            collar_rx,
                            collar_ry,
                            sec,
                            back,
                            false,
                        ));
                    }
                }
                Some(Zone::Fungal) => {
                    // Parasols spread along the floor, clusters of lanterns
                    // between them.
                    for _ in 0..(1.0 + c.rx / 75.0) as usize {
                        let u = range(&mut rng, (-0.7, 0.7));
                        let x = c.x + c.rx * u;
                        let floor = c.y - c.ry * (1.0 - u * u).sqrt();
                        let room = c.y + c.ry * (1.0 - u * u).sqrt() - floor;
                        // (The chamber's real walls are ragged, 0.7 to 1.3 of
                        // its radius: sized to the room the lowest ceiling
                        // leaves, a mushroom never grows into the rock, where
                        // the ceiling would hold it up; too short to be a
                        // giant, it isn't one.)
                        let room = room * ROOM_SURE;
                        if unit(&mut rng) < 0.55 {
                            let h = (room * range(&mut rng, (0.45, 0.75))).min(165.0);
                            let cap = (h * range(&mut rng, (0.35, 0.55))).clamp(15.0, 63.0);
                            let lean = range(&mut rng, (-0.25, 0.25)) * h;
                            // Room to itself: its cap clear of the others' (so
                            // they don't grow together and hold each other up).
                            if h < 36.0 || c.mushrooms.iter().any(|o| (o.x - x).abs() < cap + o.cap.max(12.0) + 9.0) {
                                continue;
                            }
                            c.mushrooms.push(Mushroom { species: Species::Parasol, x, foot: floor - 18.0, top: floor + h, stem: (cap / 6.0).clamp(3.0, 7.5), cap, lean });
                        } else {
                            for _ in 0..3 + (rng.next_u32() % 3) as usize {
                                let x = x + range(&mut rng, (-21.0, 21.0));
                                let h = (room * range(&mut rng, (0.2, 0.55))).min(105.0);
                                let lean = range(&mut rng, (-0.15, 0.15)) * h;
                                let cap = range(&mut rng, (3.75, 7.5));
                                if h >= 21.0 {
                                    c.mushrooms.push(Mushroom { species: Species::Lantern, x, foot: floor - 18.0, top: floor + h, stem: 2.25, cap, lean });
                                }
                            }
                        }
                    }
                    // Bracket shelves on the walls now and then (three
                    // places in ten up the wall, either side: one every
                    // jump, left and right in turn, was a staircase in every
                    // fungal cavern).
                    let mut y = c.y - c.ry * 0.75;
                    while y < c.y + c.ry * 0.7 {
                        let side = if unit(&mut rng) < 0.5 { 1.0 } else { -1.0 };
                        let h = (1.0 - ((y - c.y) / c.ry).powi(2)).max(0.0).sqrt();
                        let wall = c.x - side * c.rx * h;
                        let len = range(&mut rng, (15.0, 33.0)).min(c.rx * h);
                        if unit(&mut rng) < SHELF_CHANCE {
                            c.shelves.push(Shelf { x: wall, y, dir: side, len });
                        }
                        y += range(&mut rng, (30.0, 45.0));
                    }
                }
                _ => {}
            }
        }

        // Loose roofs, in the underground (by rolls of their own: the rest
        // of the plan comes out as it did).
        for (i, c) in chambers.iter_mut().enumerate() {
            let roll = |salt: u64| (platypus_sim::rng::hash(&[seed, salt, i as u64]) % 10_000) as f32 / 10_000.0;
            if c.y >= g.caverns_top as f32 && roll(0x2005) < ROOF_CHANCE {
                c.roof = Some(if roll(0x2006) < 0.5 { Loose::Sand } else { Loose::Gravel });
            } else if c.y >= g.caverns_top as f32 && !c.start && roll(0x2007) < GAS_CHANCE {
                let deep = GAS_DEEP.0 + roll(0x2008) * (GAS_DEEP.1 - GAS_DEEP.0);
                c.gas = Some(c.y + c.ry * (1.0 - deep));
            }
        }

        crate::hollows::open(seed, g, &mut chambers);

        // Bins: every chunk a shape's box touches.
        let mut bins: Bins = HashMap::new();
        let chunks = |x0: f32, y0: f32, x1: f32, y1: f32| {
            let (cx0, cy0, cx1, cy1) = ((x0 as i32).div_euclid(CHUNK), (y0 as i32).div_euclid(CHUNK), (x1 as i32).div_euclid(CHUNK), (y1 as i32).div_euclid(CHUNK));
            (cy0..=cy1).flat_map(move |cy| (cx0..=cx1).map(move |cx| (cx, cy)))
        };
        for (i, c) in chambers.iter().enumerate() {
            // (The rim can reach 30% past the ellipse; an acid pool's lining,
            // a loose roof a little further.)
            let (ex, ey) = (c.rx * 1.35 + EDGE + 1.5, c.ry * 1.35 + EDGE + 1.5);
            for k in chunks(c.x - ex, c.y - ey, c.x + ex, c.y + ey) {
                bins.entry(k).or_default().0.push(i as u32);
            }
        }
        for (t, tun) in tunnels.iter().enumerate() {
            let r = tun.width * 0.6 + 3.0;
            for (s, w) in tun.points.windows(2).enumerate() {
                let (a, b) = (w[0], w[1]);
                for k in chunks(a.0.min(b.0) - r, a.1.min(b.1) - r, a.0.max(b.0) + r, a.1.max(b.1) + r) {
                    bins.entry(k).or_default().1.push((t as u32, s as u32));
                }
            }
        }
        let mut caves = Caves { areas, halls, seas: g.seas.to_vec(), chambers, tunnels, pockets: Vec::new(), bins, pocket_bins: HashMap::new(), rim };
        caves.settle();
        caves.perch(seed, g);
        caves
    }

    /// Perched pockets (`Pocket`): over some of the underground's tunnel
    /// stretches (the gentle ones) and chambers, a lens of water (oil now
    /// and then) a few cells up in the rock, where the rock all round it is
    /// sound (no other cave near it). By rolls of their own: the rest of
    /// the plan comes out as it did.
    fn perch(&mut self, seed: u64, g: &Ground) {
        let surface = |x: i32| g.surface[x.clamp(0, g.width - 1) as usize];
        let roll = |a: u64, b: u64, salt: u64| (platypus_sim::rng::hash(&[seed, 0x9E7C, a, b, salt]) % 10_000) as f32 / 10_000.0;
        let between = |r: f32, (lo, hi): (f32, f32)| lo + r * (hi - lo);
        // Where over: the middle of each gentle stretch, each chamber.
        let mut spots: Vec<(f32, f32, u64, u64)> = Vec::new();
        for (t, tun) in self.tunnels.iter().enumerate() {
            if tun.crevice() {
                continue;
            }
            for (s, w) in tun.points.windows(2).enumerate() {
                let (a, b) = (w[0], w[1]);
                if (b.1 - a.1).abs() > 0.5 * (b.0 - a.0).abs() {
                    continue;
                }
                spots.push(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0, t as u64, s as u64));
            }
        }
        for (i, c) in self.chambers.iter().enumerate() {
            spots.push((c.x, c.y, u64::MAX, i as u64));
        }
        let mut pockets: Vec<Pocket> = Vec::new();
        for (x, y, a, b) in spots {
            if y < g.caverns_top as f32 || roll(a, b, 0) >= POCKET_CHANCE {
                continue;
            }
            let (xi, mut ceiling) = (x as i32, y as i32);
            if self.at(xi, ceiling) != Some(Open::Air) {
                continue;
            }
            while ceiling < y as i32 + 200 && self.at(xi, ceiling) == Some(Open::Air) {
                ceiling += 1;
            }
            let (rx, ry) = (between(roll(a, b, 1), POCKET_SIZE.0), between(roll(a, b, 2), POCKET_SIZE.1));
            let bottom = ceiling as f32 + between(roll(a, b, 3), POCKET_ROOF);
            let p = Pocket { x, y: bottom + ry, rx, ry, kind: if roll(a, b, 4) < 0.3 { Pool::Oil } else { Pool::Water } };
            // Well under the ground, clear of the others, and sealed: rock
            // all round it (another cave's, a ledge's, a crystal's cells
            // all count as open).
            let (sx, sy) = (p.rx + POCKET_SEALED, p.ry + POCKET_SEALED);
            if ((p.x - sx) as i32..=(p.x + sx) as i32).step_by(6).any(|x| surface(x) as f32 - (p.y + p.ry) < 60.0) {
                continue;
            }
            if pockets.iter().any(|o| (o.x - p.x).abs() < o.rx + p.rx + 9.0 && (o.y - p.y).abs() < o.ry + p.ry + 9.0) {
                continue;
            }
            let sealed = ((p.y - sy) as i32..=(p.y + sy) as i32).all(|cy| {
                ((p.x - sx) as i32..=(p.x + sx) as i32).all(|cx| {
                    let (dx, dy) = ((cx as f32 - p.x) / sx, (cy as f32 - p.y) / sy);
                    dx * dx + dy * dy > 1.0 || self.at(cx, cy).is_none()
                })
            });
            if sealed {
                pockets.push(p);
            }
        }
        self.pockets = pockets;
        self.keep_pockets(|_| true);
    }

    /// Keep only the perched pockets `keep` says to (what the caves don't
    /// know of, the plan does: chasms, structures).
    pub fn keep_pockets(&mut self, keep: impl Fn(&Pocket) -> bool) {
        self.pockets.retain(|p| keep(p));
        self.pocket_bins.clear();
        for (i, p) in self.pockets.iter().enumerate() {
            let (x0, y0, x1, y1) = (((p.x - p.rx) as i32 - 1).div_euclid(CHUNK), ((p.y - p.ry) as i32 - 1).div_euclid(CHUNK), ((p.x + p.rx) as i32 + 1).div_euclid(CHUNK), ((p.y + p.ry) as i32 + 1).div_euclid(CHUNK));
            for cy in y0..=y1 {
                for cx in x0..=x1 {
                    self.pocket_bins.entry((cx, cy)).or_default().push(i as u32);
                }
            }
        }
    }

    /// The perched pocket at a cell, if one's there.
    fn pocket_at(&self, x: i32, y: i32) -> Option<Pool> {
        let near = self.pocket_bins.get(&(x.div_euclid(CHUNK), y.div_euclid(CHUNK)))?;
        near.iter().map(|&i| &self.pockets[i as usize]).find(|p| ((x as f32 + 0.5 - p.x) / p.rx).powi(2) + ((y as f32 + 0.5 - p.y) / p.ry).powi(2) < 1.0).map(|p| p.kind)
    }

    /// Put what grows in a chamber against its real (ragged) walls: shelves
    /// out from the wall at their height, mushrooms on the floor under them
    /// and under the ceiling (dropped if there's no room, or they'd stand in
    /// a pool).
    fn settle(&mut self) {
        let open = |c: &Caves, x: f32, y: f32| c.at(x as i32, y as i32) == Some(Open::Air);
        for ci in 0..self.chambers.len() {
            if self.chambers[ci].great {
                self.settle_ledges(ci);
            }
            if self.chambers[ci].shelves.is_empty() && self.chambers[ci].mushrooms.is_empty() {
                continue;
            }
            let shelves = std::mem::take(&mut self.chambers[ci].shelves);
            let mushrooms = std::mem::take(&mut self.chambers[ci].mushrooms);
            let c = self.chambers[ci].clone();
            let mut placed = Vec::new();
            for mut sh in shelves {
                // Out from the middle to the wall behind it.
                let mut x = c.x;
                if !open(self, x, sh.y) {
                    continue;
                }
                while (x - c.x).abs() < c.rx * 1.4 && open(self, x - sh.dir, sh.y) {
                    x -= sh.dir;
                }
                sh.x = x - sh.dir;
                placed.push(sh);
            }
            let mut stand = Vec::new();
            for mut m in mushrooms {
                if !open(self, m.x, c.y) {
                    continue;
                }
                let (mut floor, mut ceiling) = (c.y, c.y);
                while floor > c.y - c.ry * 1.4 && open(self, m.x, floor - 1.0) {
                    floor -= 1.0;
                }
                while ceiling < c.y + c.ry * 1.4 && open(self, m.x, ceiling + 1.0) {
                    ceiling += 1.0;
                }
                if matches!(self.at(m.x as i32, floor as i32 - 1), Some(Open::Pool(_))) {
                    continue;
                }
                let tall = m.top - m.foot - 18.0;
                let clear = if m.species == Species::Parasol { m.cap * 0.45 + 6.0 } else { m.cap * 1.7 + 3.0 };
                let h = tall.min(ceiling - floor - clear);
                if h < 21.0 {
                    continue;
                }
                m.foot = floor - 15.0;
                m.top = floor + h;
                // A lean that would take it into the wall: it stands straight.
                let clear_way = [0.4, 0.7, 1.0].iter().all(|&t: &f32| {
                    let (x, y) = (m.x + m.lean * t * t, floor + h * t);
                    (-1..=1).all(|k| open(self, x + k as f32 * (m.stem + 3.0), y))
                });
                if !clear_way {
                    m.lean = 0.0;
                }
                stand.push(m);
            }
            self.chambers[ci].shelves = placed;
            self.chambers[ci].mushrooms = stand;
        }
    }

    /// A great hollow's ledges, each from the real wall behind it (dropped
    /// where a tunnel's come in).
    fn settle_ledges(&mut self, ci: usize) {
        let ledges = std::mem::take(&mut self.chambers[ci].ledges);
        let (cx, rx) = (self.chambers[ci].x, self.chambers[ci].rx);
        let open = |c: &Caves, x: f32, y: f32| c.at(x as i32, y as i32) == Some(Open::Air);
        let mut placed = Vec::new();
        for mut l in ledges {
            let mut x = cx;
            while (x - cx).abs() < rx * 1.4 && open(self, x, l.y) {
                x -= l.dir;
            }
            // (Rock behind it, over and under where it starts too.)
            let wall = [0.0, -8.0, -16.0].iter().all(|d| !open(self, x - l.dir * 10.0, l.y + d));
            if (x - cx).abs() < rx * 0.3 || !wall {
                continue;
            }
            l.x = x;
            placed.push(l);
        }
        self.chambers[ci].ledges = placed;
    }

    /// In a great hollow (or its walls)?
    pub(crate) fn in_hollow(&self, x: i32, y: i32) -> bool {
        self.chambers_in(x.div_euclid(CHUNK), y.div_euclid(CHUNK)).iter().map(|&i| &self.chambers[i as usize]).any(|c| c.great && ((x as f32 - c.x) / c.rx).hypot((y as f32 - c.y) / c.ry) < 1.4)
    }

    /// The chambers touching a chunk (by index).
    pub fn chambers_in(&self, cx: i32, cy: i32) -> &[u32] {
        self.bins.get(&(cx, cy)).map_or(&[], |b| b.0.as_slice())
    }

    /// The underground biome at a cell, if any.
    pub fn zone_at(&self, x: i32, y: i32) -> Option<Zone> {
        self.areas.iter().find(|a| a.contains(x as f32, y as f32)).map(|a| a.zone)
    }

    /// A giant mushroom at a cell (background), if one stands there.
    pub fn mushroom_at(&self, x: i32, y: i32) -> Option<(Shroom, (i32, i32))> {
        let (chambers, _) = self.bins.get(&(x.div_euclid(CHUNK), y.div_euclid(CHUNK)))?;
        let (px, py) = (x as f32, y as f32);
        let spot = |x: f32, y: f32| platypus_sim::rng::hash(&[0x5907, (x as i32).div_euclid(6) as u64, (y as i32).div_euclid(6) as u64]);
        for &i in chambers {
            for m in &self.chambers[i as usize].mushrooms {
                // The stem leans more the higher it goes.
                let t = ((py - m.foot) / (m.top - m.foot)).clamp(0.0, 1.0);
                let cx = m.x + m.lean * t * t;
                let dx = px - cx;
                // (The cell under its floor: it stands only where that's rock.)
                let foot = (m.x as i32, m.foot as i32 + 14);
                match m.species {
                    Species::Parasol => {
                        let (u, v) = (dx / m.cap, (py - m.top) / (m.cap * 0.38));
                        // A flat dome, spotted, darker at the rim.
                        if (0.0..1.0).contains(&v) && u * u + v * v < 1.0 {
                            let rim = u * u + v * v;
                            let spotted = spot(px, py) % 7 == 0 && rim < 0.7;
                            return Some((Shroom::Cap(if spotted { 250 } else { (200.0 - rim * 150.0) as u8 }), foot));
                        }
                        // Gills under it, then strands hanging from its edge.
                        if (-4.5..0.0).contains(&(py - m.top)) && dx.abs() < m.cap * 0.95 {
                            return Some((if (px as i32).rem_euclid(4) == 0 { Shroom::Gills } else { Shroom::Cap(40) }, foot));
                        }
                        let strand = (dx.abs() - m.cap * 0.8).abs() < 0.6 || spot(px, 0.0) % 9 == 0 && dx.abs() < m.cap * 0.9;
                        let hang = 6.0 + (spot(px, 1.0) % 21) as f32;
                        if strand && py < m.top - 4.5 && py > m.top - 4.5 - hang && dx.abs() < m.cap {
                            return Some((Shroom::Glow, foot));
                        }
                        // A ring two thirds up the stem.
                        let ring = (t - 0.62).abs() < 0.015 && dx.abs() <= m.stem;
                        if (dx.abs() <= m.stem / 2.0 || ring) && py >= m.foot && py < m.top {
                            return Some((Shroom::Stem, foot));
                        }
                    }
                    Species::Lantern => {
                        let dy = py - (m.top + m.cap * 0.6);
                        if dx * dx + dy * dy < m.cap * m.cap {
                            return Some((Shroom::Glow, foot));
                        }
                        if dx.abs() <= m.stem / 2.0 && py >= m.foot && py < m.top {
                            return Some((Shroom::Stem, foot));
                        }
                    }
                }
            }
        }
        None
    }

    /// What the caves put at a cell, if they reach it.
    pub fn at(&self, x: i32, y: i32) -> Option<Open> {
        // (A great hall's or a sea's open space, whatever else is planned
        // there.)
        if self.basin_at(x as f32, y as f32).is_some() {
            return Some(Open::Air);
        }
        let (cx, cy) = (x.div_euclid(CHUNK), y.div_euclid(CHUNK));
        let Some((chambers, segments)) = self.bins.get(&(cx, cy)) else {
            return self.pocket_at(x, y).map(Open::Pool);
        };
        let p = (x as f32, y as f32);
        let mut lining = false;
        let mut loose = None;
        let mut seam = false;
        for &i in chambers {
            let c = &self.chambers[i as usize];
            let (dx, dy) = ((p.0 - c.x) / c.rx, (p.1 - c.y) / c.ry);
            let r = (dx * dx + dy * dy).sqrt();
            if r > 1.35 + EDGE / c.rx.min(c.ry) {
                continue;
            }
            let rim = self.rim_at(i as usize, dx, dy);
            let inside = r < rim;
            // (Round an acid pool, below its level and a little over: its
            // lining, unless something else opens it.)
            if !inside
                && let Some((Pool::Acid, level)) = c.pool
                && p.1 < level + 3.0
                && r < rim + LINING / c.rx.min(c.ry)
            {
                lining = true;
            }
            // (Over its upper part, out from its edge: its loose roof,
            // unless something else opens it.)
            if !inside
                && let Some(what) = c.roof
                && dy > 1.0 - 2.0 * ROOF_DOWN
                && (r - rim) * c.ry < ROOF
            {
                let block = |v: i32| v.div_euclid(NUGGET) as u64;
                let ore = platypus_sim::rng::hash(&[0x9066, block(x), block(y)]).is_multiple_of(NUGGET_ONE_IN) && (r - rim) * c.ry < ROOF * 0.5;
                loose = Some(Open::Loose { what, ore });
            }
            // (In the rock round firedamp: coal seams, in bands.)
            if !inside
                && c.gas.is_some()
                && (r - rim) * c.rx.min(c.ry) < SEAM
                && self.rim.get([p.0 as f64 / 40.0, p.1 as f64 / 6.0, 31.0 + i as f64 * 0.7]) > 0.05
            {
                seam = true;
            }
            for cl in &c.crystals {
                if let Some(hit) = cl.sample_fg(p.0, p.1) {
                    let what = match hit {
                        crate::crystal::ClusterHit::Crystal(shade) => Growth::Crystal(shade),
                        crate::crystal::ClusterHit::Collar => Growth::CrystalCollar,
                    };
                    return Some(Open::Grown { what, root: cl.root, inside });
                }
            }
            if !inside {
                continue;
            }
            // A shelf: from the wall out `len`, four and a half cells thick
            // at the wall, thinning to one and a half, flat on top.
            if let Some(s) = c.shelves.iter().find(|s| {
                let out = (p.0 - s.x) * s.dir;
                let thick = 4.5 - 3.0 * (out / s.len).max(0.0);
                out > -45.0 && out < s.len && p.1 <= s.y && p.1 > s.y - thick
            }) {
                return Some(Open::Grown { what: Growth::Shelf, root: ((s.x - s.dir * 3.0) as i32, s.y as i32 - 1), inside: true });
            }
            // A great hollow's ledge: rock, thick at the wall, its underside
            // rough, tapering to its end.
            if let Some(l) = c.ledges.iter().find(|l| {
                let out = (p.0 - l.x) * l.dir;
                if !(-60.0..l.len).contains(&out) || p.1 > l.y || p.1 < l.y - crate::hollows::LEDGE_THICK * 1.5 {
                    return false;
                }
                let u = (out / l.len).max(0.0);
                let rough = self.rim.get([p.0 as f64 / 13.0, l.y as f64 / 7.0, 3.3]) as f32;
                p.1 > l.y - (crate::hollows::LEDGE_THICK * (1.0 - u).powf(0.7) + 2.5) * (1.0 + 0.45 * rough)
            }) {
                return Some(Open::Grown { what: Growth::Ledge, root: ((l.x - l.dir * 10.0) as i32, l.y as i32 - 4), inside: true });
            }
            return Some(match (c.pool, c.gas) {
                (Some((kind, level)), _) if p.1 < level => Open::Pool(kind),
                (_, Some(level)) if p.1 >= level => Open::Gas,
                _ => Open::Air,
            });
        }
        for &(t, s) in segments {
            let tun = &self.tunnels[t as usize];
            let (a, b) = (tun.points[s as usize], tun.points[s as usize + 1]);
            let half = tun.width / 2.0;
            let d = to_segment(p, a, b);
            if d > half * 1.3 {
                continue;
            }
            // Each wall wobbles along the tunnel's length (so across it the
            // open part is one stretch: no rock left floating in it).
            let wob = if tun.crevice() {
                0.0
            } else {
                let (sx, sy) = (b.0 - a.0, b.1 - a.1);
                let len = (sx * sx + sy * sy).sqrt().max(1.0);
                let u = (((p.0 - a.0) * sx + (p.1 - a.1) * sy) / len).clamp(0.0, len);
                let side = if sx * (p.1 - a.1) - sy * (p.0 - a.0) >= 0.0 { 1.0 } else { -1.0 };
                self.rim.get([(tun.along[s as usize] + u) as f64 / 21.0, side * 7.3, 50.0 + t as f64 * 0.11]) as f32 * 0.25
            };
            if d < half * (1.0 + wob) {
                if !tun.crevice()
                    && let Some(root) = ledge(p, a, b, half)
                {
                    return Some(Open::Grown { what: Growth::Ledge, root, inside: true });
                }
                return Some(Open::Air);
            }
        }
        if let Some(kind) = self.pocket_at(x, y) {
            return Some(Open::Pool(kind));
        }
        loose.or(seam.then_some(Open::Seam)).or(lining.then_some(Open::Lining))
    }

    /// Recessed background crystal prisms behind cave crystal bouquets: returns
    /// `(facet_shade, root_cell)` so `background_of` can render 3D geode depth.
    pub fn crystal_bg_at(&self, x: i32, y: i32) -> Option<(u8, (i32, i32))> {
        let (chambers, _) = self.bins.get(&(x.div_euclid(CHUNK), y.div_euclid(CHUNK)))?;
        let (xf, yf) = (x as f32 + 0.5, y as f32 + 0.5);
        for &i in chambers {
            let c = &self.chambers[i as usize];
            if c.crystals.is_empty() {
                continue;
            }
            for cl in &c.crystals {
                if let Some(shade) = cl.sample_bg(xf, yf) {
                    return Some((shade, cl.root));
                }
            }
        }
        None
    }

    pub(crate) fn basin_at(&self, x: f32, y: f32) -> Option<Basin> {
        if self.halls.iter().any(|h| h.holds(x, y, &self.rim)) {
            Some(Basin::Lake)
        } else if self.seas.iter().any(|s| (s.x - x).abs() < 1.6 * s.rx && s.holds(x, y, &self.rim)) {
            Some(Basin::Sea)
        } else {
            None
        }
    }

    /// Share the outline with the playable room. The small overlap
    /// carries the cut through the irregular silhouette at tunnel mouths.
    pub(crate) fn rear_opening(&self, x: i32, y: i32, open_rooms: &[bool]) -> bool {
        let (u, v) = (x as f32, y as f32);
        if self.basin_at(u, v).is_some() {
            return true;
        }
        self.chambers_in(x.div_euclid(CHUNK), y.div_euclid(CHUNK)).iter().any(|&i| {
            if !open_rooms[i as usize] {
                return false;
            }
            let c = &self.chambers[i as usize];
            let (dx, dy) = ((u - c.x) / c.rx, (v - c.y) / c.ry);
            let r2 = dx * dx + dy * dy;
            r2 < 1.35 * 1.35 && r2 < (self.rim_at(i as usize, dx, dy) + 0.035).powi(2)
        })
    }

    /// A chamber's ragged edge in the direction (dx, dy) from its middle (in
    /// its radii): 0.7 … 1.3. Measured around the outline, so a chamber is
    /// open all the way from its middle to its edge: no rock inside it.
    fn rim_at(&self, i: usize, dx: f32, dy: f32) -> f32 {
        let c = &self.chambers[i];
        let a = dy.atan2(dx) as f64;
        // A few broad lumps around the edge, a little roughness on them
        // (more, finer ones read as spikes radiating from the middle).
        let k = ((c.rx + c.ry) as f64 / 2.0 / 90.0).max(0.8);
        let n = self.rim.get([a.cos() * k, a.sin() * k, i as f64 * 0.37]) * 0.85 + self.rim.get([a.cos() * k * 2.5, a.sin() * k * 2.5, i as f64 * 0.37 + 9.1]) * 0.15;
        1.0 + 0.32 * n as f32
    }
}

/// Steep tunnels get a ledge now and then: in each `LEDGE_EVERY` cells up
/// one, a `LEDGE_CHANCE` in a hundred, somewhere in it, out from either
/// wall, a shelf of rock `LEDGE` thick out to halfway across or to
/// `ROOM_PAST` from the far wall, whichever's shorter (a cave spider climbs
/// past). Not a ladder: a shelf every 45 cells, one wall then the other,
/// made every shaft an easy climb.
const LEDGE_EVERY: i32 = 45;
const LEDGE: i32 = 6;
const LEDGE_CHANCE: u64 = 30;
/// A fungal cavern's bracket shelves: this share of the places up its walls.
const SHELF_CHANCE: f32 = 0.3;

/// If p is on a ledge, the cell in the wall it grows from.
fn ledge(p: (f32, f32), a: (f32, f32), b: (f32, f32), half: f32) -> Option<(i32, i32)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    if dy.abs() / len < 0.75 {
        return None;
    }
    let y = p.1 as i32;
    // This stretch of the shaft: a ledge or not, how far up it, which wall.
    let slot = y.div_euclid(LEDGE_EVERY);
    let h = platypus_sim::rng::hash(&[a.0 as i64 as u64, a.1 as i64 as u64, b.0 as i64 as u64, b.1 as i64 as u64, slot as i64 as u64, 0x1ED6E]);
    if h % 100 >= LEDGE_CHANCE {
        return None;
    }
    let up = ((h >> 8) % (LEDGE_EVERY - LEDGE) as u64) as i32;
    if !(up..up + LEDGE).contains(&y.rem_euclid(LEDGE_EVERY)) {
        return None;
    }
    // Which wall it grows from, and is p on that side of the tunnel's middle?
    let side = if (h >> 24) & 1 == 0 { 1.0 } else { -1.0 };
    let cross = (dx * (p.1 - a.1) - dy * (p.0 - a.0)) / len * dy.signum();
    if cross * side <= (ROOM_PAST - half).max(0.0) {
        return None;
    }
    // (Straight across from p, past the wall.)
    let out = (half * 1.35 - cross.abs()).max(0.0);
    let (nx, ny) = (-dy / len * dy.signum() * side, dx / len * dy.signum() * side);
    Some(((p.0 + nx * out) as i32, (p.1 + ny * out) as i32))
}

/// A line from a to b that wanders sideways (up to a fifth of its length,
/// at most 210 cells), a point every ~45 cells.
fn wander(a: (f32, f32), b: (f32, f32), width: f32, len: f32, noise: &Perlin, salt: f64) -> Tunnel {
    let n = (len / 45.0).ceil().max(2.0) as usize;
    let (dx, dy) = ((b.0 - a.0) / len.max(1.0), (b.1 - a.1) / len.max(1.0));
    let (px, py) = (-dy, dx);
    let amp = (len * 0.2).min(210.0);
    let points: Vec<(f32, f32)> = (0..=n)
        .map(|k| {
            let t = k as f32 / n as f32;
            // Pinned at both ends.
            let off = noise.get([t as f64 * 2.3, salt]) as f32 * amp * (std::f32::consts::PI * t).sin();
            (a.0 + (b.0 - a.0) * t + px * off, a.1 + (b.1 - a.1) * t + py * off)
        })
        .collect();
    let mut along = vec![0.0];
    for w in points.windows(2) {
        let (a, b): ((f32, f32), (f32, f32)) = (w[0], w[1]);
        along.push(along.last().expect("starts at 0") + ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt());
    }
    Tunnel { points, along, width, joins: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{Preset, WorldPlan};

    #[test]
    fn caves_connect_without_crevices_and_tunnels_fit_the_player() {
        let p = WorldPlan::new(1, Preset::Large);
        let c = &p.caves;
        assert!(c.chambers.len() > 500, "{} chambers", c.chambers.len());
        let links: Vec<&Tunnel> = c.tunnels.iter().filter(|t| t.joins.is_some()).collect();
        let crevices = links.iter().filter(|t| t.crevice()).count();
        assert!(c.tunnels.iter().all(|t| t.crevice() || t.width >= MIN_TUNNEL), "every tunnel fits the player, or is clearly a crack");
        assert!(crevices * 100 > links.len() && crevices * 10 < links.len(), "a few crevices among the links: {crevices} of {}", links.len());
        let fissures = c.tunnels.iter().filter(|t| t.joins.is_none() && t.crevice()).count();
        assert!(fissures * 10 > c.chambers.len(), "dead-end fissures off some chambers: {fissures} for {} chambers", c.chambers.len());
        // Steep links are wide.
        for t in links.iter().filter(|t| !t.crevice()) {
            let (a, b) = (t.points[0], t.points[t.points.len() - 1]);
            let d = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            if (b.1 - a.1).abs() / d.max(1.0) > STEEP {
                assert!(t.width >= STEEP_WIDTH.0, "a steep link {:.0} wide", t.width);
            }
        }
        // Joined by tunnels the player fits (crevices don't count): nearly
        // every chamber in one network.
        let mut parent: Vec<usize> = (0..c.chambers.len()).collect();
        fn root(p: &mut [usize], mut i: usize) -> usize {
            while p[i] != i {
                p[i] = p[p[i]];
                i = p[i];
            }
            i
        }
        for t in c.tunnels.iter().filter(|t| !t.crevice()) {
            if let Some((a, b)) = t.joins {
                let (ra, rb) = (root(&mut parent, a as usize), root(&mut parent, b as usize));
                parent[ra] = rb;
            }
        }
        let mut sizes: HashMap<usize, usize> = HashMap::new();
        for i in 0..c.chambers.len() {
            *sizes.entry(root(&mut parent, i)).or_default() += 1;
        }
        let biggest = sizes.values().max().copied().unwrap_or(0);
        assert!(biggest * 100 >= c.chambers.len() * 95, "one network holds {biggest} of {} chambers", c.chambers.len());
    }

    #[test]
    fn ledges_leave_room_for_a_cave_spider_to_climb_past() {
        // A straight shaft up, of each width a tunnel comes in: at a ledge's
        // rows, the open span across is at least `ROOM_PAST`, and the ledge
        // is something to stand on (at least 6 across). And they're now and
        // then, not a ladder: some stretches have one, most don't.
        for width in [MIN_TUNNEL, 45.0, STEEP_WIDTH.0, STEEP_WIDTH.1] {
            let half = width / 2.0;
            let (a, b) = ((0.0, 0.0), (0.0, 4_500.0));
            let mut stretches = std::collections::BTreeSet::new();
            for row in 0..4_500 {
                let shelf = (-(half as i32)..=half as i32).filter(|&x| ledge((x as f32, row as f32 + 0.5), a, b, half).is_some()).count() as f32;
                if shelf == 0.0 {
                    continue;
                }
                stretches.insert(row / LEDGE_EVERY);
                assert!(width - shelf >= ROOM_PAST - 1.0, "{width} wide: {shelf} of it shelf at row {row}");
                assert!(shelf >= 6.0, "{width} wide: a {shelf} shelf to stand on");
            }
            let share = stretches.len() as f32 / (4_500 / LEDGE_EVERY) as f32;
            assert!((0.15..0.45).contains(&share), "{width} wide: a ledge in {share:.2} of the stretches");
        }
    }
}
