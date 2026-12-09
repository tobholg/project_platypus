//! Trees and tall grass. Trees are planned once for the whole world (a list,
//! sorted by x) and rasterised into whichever chunks they overlap, so a tree
//! crossing a chunk border comes out whole. They live in the background
//! layer: you walk in front of them, chop them, burn them.
//!
//! A tree is a trunk (flared at the root, tapering, slightly leaning), a set
//! of branches with twigs, and clusters of foliage blobs around every branch
//! end. Parts come with a shade so bark reads as round (lit from the right)
//! and crowns are lighter on top.

use noise::{NoiseFn, Perlin};
use platypus_sim::rng::Rng;

/// Widest a tree reaches from its trunk, for chunk overlap tests.
pub const TREE_REACH: i32 = 210;
/// Deepest a trunk is rooted below the surface (anchors it in the ground).
const ROOTS: i32 = 9;

#[derive(Clone, Debug)]
pub struct Branch {
    pub from: (f32, f32),
    pub to: (f32, f32),
    /// Thickness at `from` and at `to`.
    pub thick: (f32, f32),
}

#[derive(Clone, Copy, Debug)]
pub struct Blob {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    /// How lit it is against the rest of its crown (about -0.3 under
    /// others … 0.2 on top, in the open).
    pub lit: f32,
    /// How near the eye it is against the others (0 back … 1 front): the
    /// nearest at a cell is the one seen, and the near ones hide limbs.
    pub near: f32,
    /// How flat it is: its height is its width over this (1.15 a leaf
    /// clump's; a bough's spray of needles is flatter, a spire taller).
    pub flat: f32,
}

#[derive(Clone, Debug)]
pub struct Tree {
    pub x: i32,
    /// First air cell above the ground at the trunk.
    pub base: i32,
    pub height: i32,
    /// Half-width of the trunk just above the flare.
    pub girth: f32,
    /// Sideways drift of the trunk at the top (cells).
    pub lean: f32,
    /// The share of its height that's bole: the trunk up to where it
    /// first forks (1: a trunk all the way up, a conifer's).
    pub stem: f32,
    pub branches: Vec<Branch>,
    pub blobs: Vec<Blob>,
    /// A conifer: where up it (y) its boughs begin; its trunk is bare
    /// under them and thin in them.
    pub bare: f32,
    pub species: Species,
    /// Snow lies on it (conifers where it freezes).
    pub snowy: bool,
    /// How big its kind grows here (1 usual; the deep forest's heart
    /// grows giants): a tree regrowing in its place grows as big.
    pub grow: f32,
    /// Which tree it is to the simulation (`marks::tree`, 1..=15: no two
    /// near each other alike; 0 until the forest says), on its wood's cells.
    pub tag: u8,
    /// Bounding box (min x, min y, max x, max y) for quick rejects.
    pub bbox: (i32, i32, i32, i32),
    /// Which branches and blobs reach each band of rows (`BAND` cells
    /// high, from the box's foot), in their order: a cell asks only those.
    bands: Vec<(Vec<u16>, Vec<u16>)>,
}

/// Nothing of a tree but its trunk comes nearer the ground than this
/// (cells over its foot).
const CLEAR: f32 = 12.0;

/// Rows a band (`Tree::bands`).
const BAND: i32 = 12;

/// What a tree puts at a cell, and a shade (0 dark … 255 light) for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreePart {
    Wood(u8),
    Leaves(Foliage, u8),
    /// Wood its leaves hide: wood, looking as those leaves do there.
    Hidden(Foliage, u8),
}

/// Kinds of tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Species {
    /// Round crowns on branches (temperate woods).
    Broadleaf,
    /// A straight trunk under tiers of needles (cold and high places);
    /// snow lies on the tiers where it freezes.
    Conifer,
    /// Old growth: broadleaf giants with dark, thick crowns (the deep forest).
    Elder,
    /// Forks low and spreads wide on thick crooked limbs.
    Oak,
    /// Slender and pale-barked, its crown narrow and airy; in groves.
    Birch,
    /// By water: a short thick bole, limbs arching out, curtains of
    /// leaves hanging from them.
    Willow,
    /// A tall bare bole under a flat crown of needle clumps (the cold,
    /// with the conifers).
    Pine,
}

impl Species {
    /// Bears needles (grows in the cold; snow lies on it).
    pub fn needled(self) -> bool {
        matches!(self, Species::Conifer | Species::Pine)
    }

    /// What it's in leaf with.
    pub fn foliage(self) -> Foliage {
        match self {
            Species::Conifer | Species::Pine => Foliage::Needles,
            Species::Elder => Foliage::Dark,
            Species::Birch => Foliage::Birch,
            Species::Broadleaf | Species::Oak | Species::Willow => Foliage::Leaves,
        }
    }
}

/// Which foliage material a tree grows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Foliage {
    Leaves = 0,
    Needles = 1,
    Dark = 2,
    Birch = 3,
}

fn unit(rng: &mut Rng) -> f32 {
    rng.next_u32() as f32 / u32::MAX as f32
}

fn range(rng: &mut Rng, lo: f32, hi: f32) -> f32 {
    lo + (hi - lo) * unit(rng)
}

/// Biggest cluster of foliage (radius, cells): its outer leaves stay within
/// the sim's `LEAF_REACH` of wood (a giant's crown reached 110).
const CLUSTER_MAX: f32 = 45.0;

/// A cluster of foliage: one big blob and several smaller ones around it.
fn foliage(blobs: &mut Vec<Blob>, rng: &mut Rng, cx: f32, cy: f32, r: f32) {
    let r = r.min(CLUSTER_MAX);
    let near = unit(rng) * 0.9;
    blobs.push(Blob { x: cx, y: cy, r, lit: 0.0, near, flat: 1.15 });
    for _ in 0..(3 + rng.next_u32() % 3) {
        let a = unit(rng) * std::f32::consts::TAU;
        let d = r * range(rng, 0.45, 0.8);
        blobs.push(Blob { x: cx + a.cos() * d, y: cy + a.sin() * d * 0.7 + r * 0.15, r: r * range(rng, 0.55, 0.8), lit: 0.0, near: near + unit(rng) * 0.1, flat: 1.15 });
    }
}

/// How much thinner a bole is at its top than at its foot.
const BOLE_TAPER: f32 = 0.38;
/// A limb this thin (cells across) or thinner ends in leaves.
const TWIG: f32 = 1.6;

/// A broadleaf's way of growing, its own: how wide its limbs fork
/// (radians), how crooked they are (radians a length), how hard they turn
/// up toward the light, and how far out from its foot its crown reaches
/// before its limbs turn up (cells).
#[derive(Clone, Copy)]
struct Habit {
    spread: f32,
    kink: f32,
    up: f32,
    wide: f32,
    /// How many times its limbs fork at the most.
    deep: u32,
}

/// A kind of tree's shape: how tall and thick against a plain broadleaf,
/// how much of it is bole, how far the bole leans, the ranges its trees'
/// habits are drawn from (`Habit`; `wide` and `first`, its first limbs'
/// length, as shares of its height), how big and how flat its clumps of
/// leaves are.
struct Form {
    tall: f32,
    thick: f32,
    stem: (f32, f32),
    lean: f32,
    spread: (f32, f32),
    kink: (f32, f32),
    up: (f32, f32),
    wide: (f32, f32),
    first: (f32, f32),
    clump: f32,
    flat: f32,
    deep: u32,
}

impl Form {
    fn of(species: Species) -> Form {
        let plain = Form { tall: 1.0, thick: 1.0, stem: (0.26, 0.55), lean: 0.16, spread: (0.45, 1.0), kink: (0.12, 0.38), up: (0.25, 0.6), wide: (0.42, 0.7), first: (0.22, 0.32), clump: 1.0, flat: 1.15, deep: 6 };
        match species {
            Species::Oak => Form { tall: 0.9, thick: 1.3, stem: (0.2, 0.36), lean: 0.12, spread: (0.75, 1.15), kink: (0.22, 0.42), up: (0.18, 0.4), wide: (0.6, 0.85), first: (0.26, 0.36), clump: 1.1, ..plain },
            Species::Birch => Form { tall: 1.15, thick: 0.55, stem: (0.4, 0.6), lean: 0.1, spread: (0.28, 0.5), kink: (0.08, 0.2), up: (0.6, 0.9), wide: (0.16, 0.26), first: (0.16, 0.24), clump: 0.7, ..plain },
            Species::Willow => Form { tall: 0.75, thick: 1.2, stem: (0.28, 0.42), spread: (0.8, 1.2), kink: (0.15, 0.3), up: (0.1, 0.25), wide: (0.55, 0.8), first: (0.22, 0.3), clump: 0.75, ..plain },
            Species::Pine => Form { tall: 1.3, thick: 0.8, stem: (0.45, 0.62), lean: 0.1, spread: (0.6, 0.95), kink: (0.18, 0.34), up: (0.3, 0.55), wide: (0.2, 0.32), first: (0.14, 0.22), clump: 0.8, flat: 1.45, deep: 4, ..plain },
            _ => plain,
        }
    }
}

struct Grower<'a> {
    rng: &'a mut Rng,
    branches: &'a mut Vec<Branch>,
    /// Where twigs end: x, y, how big a clump (about 1).
    tips: &'a mut Vec<(f32, f32, f32)>,
    habit: Habit,
    /// The tree's foot (x) and its height.
    root: f32,
    h: f32,
}

impl Grower<'_> {
    /// A limb from `from`, heading `angle` (radians from straight up, to
    /// the right positive), `len` long, `thick` across where it starts:
    /// two or three kinked lengths, a shoot off its side now and then,
    /// and at its end a fork, or leaves.
    fn limb(&mut self, from: (f32, f32), mut angle: f32, len: f32, thick: f32, depth: u32) {
        let parts = if len > 22.0 { 3 } else { 2 };
        let end_thick = (thick * 0.86).max(1.3);
        let mut at = from;
        for k in 0..parts {
            // Crooked; turning up toward the light, harder the further it
            // leans over, and once it's as far out as this tree spreads.
            let out = ((at.0 - self.root).abs() / self.habit.wide).min(1.5);
            let turn = self.habit.up * (0.35 + out * out) * if depth == 0 { 1.4 } else { 1.0 };
            angle += range(self.rng, -self.habit.kink, self.habit.kink) - angle * turn * 0.45;
            // (Never down: a limb sags to level at the most.)
            angle = angle.clamp(-1.45, 1.45);
            let l = len / parts as f32 * range(self.rng, 0.8, 1.2);
            let mut to = (at.0 + angle.sin() * l, at.1 + angle.cos() * l);
            let most = (TREE_REACH - 30) as f32;
            to.0 = to.0.clamp(self.root - most, self.root + most);
            let t = |k: u32| thick + (end_thick - thick) * k as f32 / parts as f32;
            self.branches.push(Branch { from: at, to, thick: (t(k), t(k + 1)) });
            // A shoot off its side: thin, short, well out from it.
            if k + 1 < parts && thick > 2.6 && self.rng.chance(70) {
                let side = if self.rng.coin() { 1.0 } else { -1.0 };
                let a = (angle + side * range(self.rng, 0.6, 1.1)).clamp(-1.4, 1.4);
                let short = len * range(self.rng, 0.4, 0.6);
                self.limb(to, a, short, (thick * 0.42).max(1.4), depth + 2);
            }
            // (Leaves along a thin limb too, so a crown's a mass with gaps
            // in it, not tufts on sticks.)
            if thick < 3.4 && k + 1 < parts {
                self.tips.push((to.0, to.1, 0.75));
            }
            at = to;
        }
        if end_thick <= TWIG || depth >= self.habit.deep {
            self.tips.push((at.0, at.1, (0.8 + 0.12 * end_thick).min(1.3)));
            return;
        }
        let next = len * range(self.rng, 0.76, 0.92);
        self.fork(at, angle, next, end_thick, depth + 1);
    }

    /// A limb's end forks in two (now and then three): the wood shared
    /// out between them, the thicker keeping nearer the way it was going,
    /// the thinner the shorter.
    fn fork(&mut self, at: (f32, f32), angle: f32, len: f32, thick: f32, depth: u32) {
        let share = range(self.rng, 0.3, 0.5);
        let spread = self.habit.spread * range(self.rng, 0.75, 1.25);
        let side = if self.rng.coin() { 1.0 } else { -1.0 };
        // (A little more wood after a fork than before it, as trees have.)
        let (big, small) = (thick * (1.0 - share).powf(0.42), (thick * share.powf(0.42)).max(1.3));
        self.limb(at, angle - side * spread * share, len, big.max(1.3), depth);
        self.limb(at, angle + side * spread * (1.0 - share), len * (0.6 + share * 0.7), small, depth);
        if thick > 4.0 && self.rng.chance(60) {
            let a = angle + range(self.rng, -0.25, 0.25);
            self.limb(at, a, len * 0.7, (thick * 0.4).max(1.3), depth + 1);
        }
        let _ = self.h;
    }
}

impl Tree {
    /// A tree of `species` standing at `x` on ground `base`, `grow` times the
    /// usual size (the deep forest's heart grows giants).
    pub fn plan(x: i32, base: i32, rng: &mut Rng, species: Species, snowy: bool, grow: f32) -> Tree {
        match species {
            Species::Conifer => Tree::conifer(x, base, rng, snowy, grow),
            _ => Tree::broadleaf(x, base, rng, species, snowy, grow),
        }
    }

    fn conifer(x: i32, base: i32, rng: &mut Rng, snowy: bool, grow: f32) -> Tree {
        // Taller and slimmer than a broadleaf; some saplings, some giants.
        let size = ((0.55 + 1.3 * unit(rng).powf(1.5)) * grow).min(2.3);
        let height = (range(rng, 87.0, 126.0) * size) as i32;
        let h = height as f32;
        let girth = (range(rng, 3.3, 4.8) * size.powf(0.8)).max(2.4);
        let lean = range(rng, -0.05, 0.05) * h;
        let trunk_x = |y: f32| x as f32 + 0.5 + lean * ((y - base as f32) / h).clamp(0.0, 1.0).powi(2);
        // Boughs, not tiers: whorl on whorl up the trunk from where it's
        // bare to under its tip, shorter the higher, the low ones sagging,
        // the high ones reaching up; here and there one's missing, or
        // short. Along each, flat sprays of needles; a spire at the top.
        let bare = base as f32 + h * if rng.chance(50) { range(rng, 0.34, 0.5) } else { range(rng, 0.12, 0.26) };
        let top = base as f32 + h;
        let widest = h * range(rng, 0.2, 0.3);
        let whorls = 7 + (size * 6.0) as usize;
        let mut branches = Vec::new();
        let mut blobs = Vec::new();
        for k in 0..whorls {
            let t = (k as f32 + range(rng, -0.25, 0.25)).max(0.0) / whorls as f32;
            let y = bare + (top - bare) * t * 0.94;
            for side in [-1.0f32, 1.0] {
                if k + 2 < whorls && k > 0 && rng.chance(34) {
                    continue;
                }
                let len = (widest * (1.0 - t).powf(0.85) * range(rng, 0.7, 1.15)).max(4.5);
                // (Radians over level: the low ones sag.)
                let a = range(rng, -0.1, 0.3) - 0.45 * (1.0 - t);
                let from = (trunk_x(y), y);
                let mid = (from.0 + side * len * 0.55 * a.cos(), from.1 + len * 0.55 * a.sin());
                let a2 = a - range(rng, 0.1, 0.4);
                let to = (mid.0 + side * len * 0.45 * a2.cos(), mid.1 + len * 0.45 * a2.sin());
                let thick = 1.5 + girth * 0.22 * (1.0 - t);
                branches.push(Branch { from, to: mid, thick: (thick, thick * 0.8) });
                branches.push(Branch { from: mid, to, thick: (thick * 0.8, 1.2) });
                // (The higher boughs' sprays hang over the lower ones'.)
                let near = t * 0.8 + unit(rng) * 0.15;
                let r = (len * 0.4).clamp(4.5, CLUSTER_MAX);
                for (along, big) in [(0.0, 0.85), (0.3, 0.9), (0.68, 1.0), (1.0, 0.7)] {
                    let (px, py) = if along < 0.55 { (from.0 + (mid.0 - from.0) * along / 0.55, from.1 + (mid.1 - from.1) * along / 0.55) } else { (mid.0 + (to.0 - mid.0) * (along - 0.55) / 0.45, mid.1 + (to.1 - mid.1) * (along - 0.55) / 0.45) };
                    blobs.push(Blob { x: px, y: py - r * 0.12, r: r * big * range(rng, 0.85, 1.15), lit: 0.0, near: near + unit(rng) * 0.04, flat: range(rng, 1.5, 2.0) });
                }
            }
        }
        // (Its tip: a spire.)
        let tip = (h * 0.028).clamp(3.0, 5.0);
        blobs.push(Blob { x: trunk_x(top), y: top - tip * 0.6, r: tip * 1.4, lit: 0.05, near: 0.98, flat: 0.7 });
        blobs.push(Blob { x: trunk_x(top), y: top + tip, r: tip, lit: 0.1, near: 1.0, flat: 0.45 });
        Tree::built(Tree { x, base, height, girth, lean, stem: 1.0, bare, branches, blobs, species: Species::Conifer, snowy, grow, tag: 0, bbox: (0, 0, 0, 0), bands: Vec::new() })
    }

    /// Its box and its bands, from what it's made of.
    fn built(mut self) -> Tree {
        let (x, girth) = (self.x, self.girth);
        // (Kept in its reach: `TREE_REACH`.)
        let most = (TREE_REACH - 4) as f32;
        // (And off the ground: a bough lying on it would hold a felled
        // tree up, and no slope is known here, so well off it.)
        let floor = self.base as f32 + CLEAR;
        for b in &mut self.blobs {
            let room = most - b.r * 1.3;
            b.x = b.x.clamp(x as f32 - room, x as f32 + room);
            b.y = b.y.max(floor + b.r * 1.3 / b.flat.min(1.15));
        }
        for b in &mut self.branches {
            b.from.1 = b.from.1.max(floor);
            b.to.1 = b.to.1.max(floor);
        }
        let mut bbox = (x - (girth * 2.0) as i32 - 3, self.base - ROOTS, x + (girth * 2.0) as i32 + 3, self.base + self.height);
        for b in &self.blobs {
            bbox.0 = bbox.0.min((b.x - b.r * 1.3) as i32);
            bbox.2 = bbox.2.max((b.x + b.r * 1.3) as i32 + 1);
            bbox.3 = bbox.3.max((b.y + b.r * 1.3) as i32 + 1);
        }
        for b in &self.branches {
            bbox.0 = bbox.0.min(b.from.0.min(b.to.0) as i32 - 4);
            bbox.2 = bbox.2.max(b.from.0.max(b.to.0) as i32 + 4);
            bbox.3 = bbox.3.max(b.from.1.max(b.to.1) as i32 + 4);
        }
        let mut bands = vec![(Vec::new(), Vec::new()); ((bbox.3 - bbox.1) / BAND + 1) as usize];
        let band = |y: f32| (((y.floor() as i32).clamp(bbox.1, bbox.3) - bbox.1) / BAND) as usize;
        for (i, b) in self.branches.iter().enumerate() {
            let reach = b.thick.0 * 0.5 + 1.5;
            for k in band(b.from.1.min(b.to.1) - reach)..=band(b.from.1.max(b.to.1) + reach) {
                bands[k].0.push(i as u16);
            }
        }
        for (i, b) in self.blobs.iter().enumerate() {
            let reach = b.r * 1.25 / b.flat.min(1.0) + 1.5;
            for k in band(b.y - reach)..=band(b.y + reach) {
                bands[k].1.push(i as u16);
            }
        }
        self.bbox = bbox;
        self.bands = bands;
        self
    }

    fn broadleaf(x: i32, base: i32, rng: &mut Rng, species: Species, snowy: bool, grow: f32) -> Tree {
        let form = Form::of(species);
        // Mostly medium trees, some saplings, big ones, and one in eight a
        // giant (up to ~240 cells tall); elders run bigger.
        let size = if species == Species::Elder {
            (range(rng, 1.4, 2.4) * grow).min(2.75)
        } else if rng.chance(32) {
            (range(rng, 1.9, 2.5) * grow).min(2.75)
        } else {
            ((0.55 + 1.35 * unit(rng).powf(1.7)) * grow).min(2.75)
        };
        let height = (range(rng, 69.0, 99.0) * size * form.tall).min(268.0) as i32;
        let h = height as f32;
        let girth = (range(rng, 4.5, 6.6) * size.powf(0.9) * form.thick).max(2.2);
        // Grown, not assembled. A bole, leaning, up to where it first
        // forks; from there limbs, each a few kinked lengths reaching up
        // and out, forking in turn into thinner ones (the thicker child
        // keeps nearer the way it was going) till they're twigs; a clump
        // of leaves at each twig's end. Its habit is its own: how low it
        // forks, how wide it spreads, how crooked it is.
        let habit = Habit {
            spread: range(rng, form.spread.0, form.spread.1),
            kink: range(rng, form.kink.0, form.kink.1),
            up: range(rng, form.up.0, form.up.1),
            wide: h * range(rng, form.wide.0, form.wide.1),
            deep: form.deep,
        };
        let stem = range(rng, form.stem.0, form.stem.1);
        let lean = range(rng, -form.lean, form.lean) * h * stem;
        let top = (x as f32 + 0.5 + lean, base as f32 + h * stem);
        let width = (girth * (1.0 - BOLE_TAPER) * 2.0).max(2.4);

        let mut branches = Vec::new();
        let mut tips: Vec<(f32, f32, f32)> = Vec::new();
        // (The bole runs on the way it leans as it ends.)
        let heading = (2.0 * lean / (h * stem)).atan() + range(rng, -0.12, 0.12);
        let first = h * range(rng, form.first.0, form.first.1);
        Grower { rng, branches: &mut branches, tips: &mut tips, habit, root: x as f32 + 0.5, h }.fork(top, heading, first, width, 0);

        // Leaves: a clump at each tip, bigger on a big tree. Lit by where
        // it is in the crown: the top ones and the ones with nothing over
        // them bright, the ones under others dark.
        let mut blobs = Vec::new();
        let clump = (h * 0.105).clamp(10.0, 30.0) * form.clump;
        let crown_top = tips.iter().map(|t| t.1).fold(top.1, f32::max);
        let crown_low = tips.iter().map(|t| t.1).fold(crown_top, f32::min);
        for k in 0..tips.len() {
            let (tx, ty, big) = tips[k];
            let r = clump * big * range(rng, 0.85, 1.25);
            let over = tips.iter().filter(|o| o.1 > ty + r * 0.6 && (o.0 - tx).abs() < r * 1.4).count() as f32;
            let high = (ty - crown_low) / (crown_top - crown_low).max(1.0);
            let lit = (0.16 * high - 0.06 * over.min(3.0)).clamp(-0.2, 0.16);
            let first = blobs.len();
            foliage(&mut blobs, rng, tx, ty + r * 0.25, r);
            for b in &mut blobs[first..] {
                b.lit = lit;
                b.flat = form.flat;
            }
        }
        // A willow: from each limb's end, curtains of leaves hanging, the
        // longer the bigger the tree, swaying off a little as they fall.
        if species == Species::Willow {
            for k in 0..tips.len() {
                let (tx, ty, _) = tips[k];
                for _ in 0..2 {
                    let mut sx = tx + range(rng, -clump, clump);
                    let long = h * range(rng, 0.22, 0.5);
                    let r = range(rng, 3.2, 4.8);
                    let near = unit(rng);
                    let mut down = 0.0;
                    while down < long {
                        sx += range(rng, -1.2, 1.2);
                        blobs.push(Blob { x: sx, y: ty - down, r, lit: -0.12 * down / long, near, flat: 0.42 });
                        down += r * 1.7;
                    }
                }
            }
        }

        Tree::built(Tree { x, base, height, girth, lean, stem, bare: 0.0, branches, blobs, species, snowy: snowy && species.needled(), grow, tag: 0, bbox: (0, 0, 0, 0), bands: Vec::new() })
    }

    fn bark(&self, u: f32, x: i32, y: i32) -> u8 {
        if self.species == Species::Birch { birch_bark(u, x, y) } else { bark(u, x, y) }
    }

    /// The same tree, known to the simulation as `tag`.
    pub fn tagged(mut self, tag: u8) -> Tree {
        self.tag = tag;
        self
    }

    /// Horizontal extent.
    pub fn span(&self) -> (i32, i32) {
        (self.bbox.0, self.bbox.2)
    }

    /// Wood or leaves at a cell, with a shade. `edge` is noise for ragged crowns.
    pub fn part_at(&self, x: i32, y: i32, edge: &Perlin) -> Option<TreePart> {
        self.part_and_girth(x, y, edge).map(|(part, _)| part)
    }

    /// The same, and how thick its wood is there (half its width, cells;
    /// 0 for leaves): where two trees' wood crosses, the thicker is seen
    /// (and is whose the cells are: a limb doesn't cut a trunk in two).
    pub fn part_and_girth(&self, x: i32, y: i32, edge: &Perlin) -> Option<(TreePart, f32)> {
        let (x0, y0, x1, y1) = self.bbox;
        if x < x0 || x > x1 || y < y0 || y > y1 {
            return None;
        }
        let (xf, yf) = (x as f32 + 0.5, y as f32 + 0.5);

        // Trunk: flared roots, taper, a gentle lean.
        let mut stem_bark = None;
        // (Of the wood found here so far.)
        let mut girth = 0.75f32;
        let bole = self.height as f32 * self.stem;
        if yf <= self.base as f32 + bole + 0.5 {
            let t = ((yf - self.base as f32) / bole).clamp(0.0, 1.0);
            // (As far up it as a whole trunk's flare went.)
            let low = t * self.stem;
            let flare = if low < 0.1 { 1.0 + 0.9 * (1.0 - low / 0.1).powi(2) } else { 1.0 };
            let taper = if self.stem < 1.0 { BOLE_TAPER } else { 0.55 };
            let mut half = (self.girth * (1.0 - taper * t) * flare).max(1.35);
            // A conifer's trunk thins away through its boughs.
            if self.species == Species::Conifer && yf > self.bare {
                half = half.min(1.0 + self.girth * 0.45 * (1.0 - (yf - self.bare) / (self.base as f32 + self.height as f32 - self.bare).max(1.0)));
            }
            let cx = self.x as f32 + 0.5 + self.lean * t * t;
            let u = (xf - cx) / half; // -1 … 1 across the trunk
            if u.abs() <= 1.0 {
                // (In a conifer's boughs its needles hide it, where they're near.)
                if self.species != Species::Conifer || yf <= self.bare {
                    return Some((TreePart::Wood(self.bark(u, x, y)), half));
                }
                stem_bark = Some(self.bark(u, x, y));
                girth = half;
            }
        }
        // (A twig in the leaves is hidden by them: `twig`.)
        let mut twig = false;
        let (mut limb, mut limb_bark) = (stem_bark.is_some(), stem_bark.unwrap_or(0));
        let band = self.bands.get(((y - y0) / BAND) as usize);
        for b in band.iter().flat_map(|b| &b.0).map(|&i| &self.branches[i as usize]) {
            let reach = b.thick.0 * 0.5 + 1.0;
            if xf < b.from.0.min(b.to.0) - reach || xf > b.from.0.max(b.to.0) + reach || yf < b.from.1.min(b.to.1) - reach || yf > b.from.1.max(b.to.1) + reach {
                continue;
            }
            let (d, t) = segment_distance((xf, yf), b.from, b.to);
            // At least ~0.75 so a diagonal branch stays edge-connected
            // (corner-only pixels break off as floating specks).
            let half = ((b.thick.0 + (b.thick.1 - b.thick.0) * t) * 0.5 + 0.15).max(0.75);
            if d <= half {
                if half < TWIG_HIDDEN {
                    twig = true;
                    continue;
                }
                // Branches: lit from above.
                let u = ((yf - (b.from.1 + (b.to.1 - b.from.1) * t)) / half).clamp(-1.0, 1.0);
                // (The thick ones are never hidden.)
                if half >= LIMB_SHOWN {
                    return Some((TreePart::Wood(self.bark(u, x, y)), half));
                }
                girth = girth.max(half);
                limb = true;
                limb_bark = self.bark(u, x, y);
                break;
            }
        }
        // Leaves: the clump nearest the eye here is the one seen, lit from
        // above: bright on its top, dark under, so each clump reads as one.
        let mut best: Option<(f32, f32, f32)> = None; // (near, depth, light)
        for b in band.iter().flat_map(|b| &b.1).map(|&i| &self.blobs[i as usize]) {
            let (dx, dy) = (xf - b.x, (yf - b.y) * b.flat);
            let d2 = dx * dx + dy * dy;
            let outer = b.r * 1.25;
            if d2 > outer * outer {
                continue;
            }
            // Ragged by direction from the blob's centre, not per cell: every
            // leaf then has a straight run of leaves back to the centre, so
            // no islands float just outside the edge.
            let d = d2.sqrt().max(1e-3);
            let dir = [(dx / d) as f64 * 1.6 + b.x as f64 * 0.37, (dy / d) as f64 * 1.6 + b.y as f64 * 0.37];
            let ragged = b.r * (1.0 + 0.25 * edge.get(dir) as f32);
            if d <= ragged && best.is_none_or(|(near, ..)| b.near > near) {
                let depth = 1.0 - d / ragged;
                let light = (0.5 + 0.62 * dy / b.r + 0.14 * dx / b.r + b.lit).clamp(0.0, 1.0);
                best = Some((b.near, depth, light));
            }
        }
        let best = best.map(|(near, depth, light)| (depth, light, near));
        // (A limb behind a near clump is hidden by it.)
        if limb && best.is_some_and(|(depth, _, near)| near > 0.3 && depth > 0.12) {
            limb = false;
            twig = true;
        }
        if limb {
            return Some((TreePart::Wood(limb_bark), girth));
        }
        let best = best.map(|(depth, light, _)| (depth, light));
        // (A twig shows where its leaves are thin, and where there are none.)
        if twig && best.is_none_or(|(depth, _)| depth < 0.3) {
            return Some((TreePart::Wood(self.bark(0.0, x, y)), girth));
        }
        let leaves = best.map(|(_, light)| {
            let jitter = edge.get([x as f64 * 0.9, y as f64 * 0.9]) as f32 * 0.12;
            match self.species {
                // Snow lies on the top of each spray where it freezes (the
                // needles' greens are the lower part of their ramp; its top
                // is snow).
                s if s.needled() && self.snowy && light > 0.8 => TreePart::Leaves(Foliage::Needles, 245),
                s if s.needled() => TreePart::Leaves(Foliage::Needles, ((light * 0.9 + jitter).clamp(0.0, 1.0) * 150.0) as u8),
                s => TreePart::Leaves(s.foliage(), ((light + jitter).clamp(0.0, 1.0) * 255.0) as u8),
            }
        });
        // (Wood hidden in them is still wood: a tree's limbs join up from
        // its foot to every twig, or felled, bits of it would be left in
        // the air.)
        match leaves {
            Some(TreePart::Leaves(kind, shade)) if twig => Some((TreePart::Hidden(kind, shade), girth)),
            part => part.map(|p| (p, 0.0)),
        }
    }
}

/// A branch thinner than this (half its width, cells) is hidden by the
/// leaves it's in.
const TWIG_HIDDEN: f32 = 1.7;
/// One this thick (half its width) or thicker shows through any leaves.
const LIMB_SHOWN: f32 = 3.4;

/// A birch's bark: pale, lit from the right, with dark dashes across it.
fn birch_bark(u: f32, x: i32, y: i32) -> u8 {
    let dash = (x.div_euclid(3).wrapping_mul(7919) ^ y.wrapping_mul(104_729)).rem_euclid(13) == 0;
    if dash { 20 } else { ((0.6 + 0.36 * u).clamp(0.3, 1.0) * 255.0) as u8 }
}

/// Bark shade across a trunk or branch: dark on the left/bottom, lit on the
/// right/top, with vertical grain.
fn bark(u: f32, x: i32, y: i32) -> u8 {
    let grain = ((x.wrapping_mul(7919) ^ (y / 5).wrapping_mul(104_729)) & 31) as f32 / 31.0 - 0.5;
    ((0.5 + 0.42 * u + 0.18 * grain).clamp(0.0, 1.0) * 255.0) as u8
}

/// Distance from `p` to segment a–b, and where along it (0..1).
fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let len2 = (abx * abx + aby * aby).max(1e-6);
    let t = (((p.0 - a.0) * abx + (p.1 - a.1) * aby) / len2).clamp(0.0, 1.0);
    let (qx, qy) = (a.0 + abx * t, a.1 + aby * t);
    (((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt(), t)
}

/// Trees sorted by the left edge of their extent, for fast lookup by chunk.
pub struct Forest {
    trees: Vec<Tree>,
}

impl Forest {
    /// `surface(x)` gives the first air cell above ground; `lush(x)` (about
    /// −1 … 1) pushes toward dense woods (+) or meadow (−); `growable(x)` says
    /// whether a tree may stand there (not snow, not a cliff).
    /// `kind(x)`: which species grows there, whether it's snowy, how big it
    /// grows (1 usual).
    pub fn plan(
        seed: u64,
        width: i32,
        surface: impl Fn(i32) -> i32,
        lush: impl Fn(i32) -> f64,
        growable: impl Fn(i32) -> bool,
        kind: impl Fn(i32) -> (Species, bool, f32),
    ) -> Forest {
        let density = Perlin::new((seed ^ 0xF0_4E57) as u32);
        let clump = Perlin::new((seed ^ 0xC1_0E57) as u32);
        let mut rng = Rng::seeded(&[seed, 0x7EE5]);
        let mut trees: Vec<Tree> = Vec::new();
        let mut x = TREE_REACH;
        let mut room = 26;
        while x < width - TREE_REACH {
            let l = lush(x);
            let d = density.get([x as f64 / 1_650.0, 0.5]) + l * 0.6;
            // Meadow.
            if d <= -0.22 {
                x += 90;
                continue;
            }
            // Woods thicken from their edge (a tree here and there) to
            // their heart, and aren't even: here a grove, its trees close,
            // there a clearing (not where woods were asked for outright,
            // as round the spawn).
            let thick = ((d + 0.22) / 0.5).clamp(0.0, 1.0) as f32;
            let c = clump.get([x as f64 / 240.0, 7.3]);
            if l < 1.5 && thick > 0.4 && c < -0.4 {
                x += 40;
                continue;
            }
            let gap = (150.0 - 104.0 * thick) * if c > 0.2 { 0.72 } else { 1.0 };
            // (No nearer the last than its trunk leaves room for: giants
            // stand apart.)
            x += ((gap * range(&mut rng, 0.55, 1.5)) as i32).max(room);
            if x >= width - TREE_REACH || !growable(x) {
                continue;
            }
            let (species, snowy, grow) = kind(x);
            // (Each grown from its own seed: how one grows doesn't turn on
            // how many twigs the last one had.)
            trees.push(Tree::plan(x, surface(x), &mut Rng::seeded(&[seed, 0x7EE7, x as u64]), species, snowy, grow));
            room = 14 + (trees.last().unwrap().girth * 4.5) as i32;
        }
        // (As they stand, left to right: fifteen in a row all differ.)
        for (k, t) in trees.iter_mut().enumerate() {
            t.tag = (k % platypus_sim::cell::marks::TREES as usize) as u8 + 1;
        }
        trees.sort_by_key(|t| t.span().0);
        Forest { trees }
    }

    /// Trees whose extent overlaps `x0..=x1`.
    pub fn near(&self, x0: i32, x1: i32) -> Vec<&Tree> {
        // Sorted by left edge; no tree is wider than 2 × TREE_REACH.
        let lo = self.trees.partition_point(|t| t.span().0 < x0 - 2 * TREE_REACH);
        let hi = self.trees.partition_point(|t| t.span().0 <= x1);
        self.trees[lo..hi.max(lo)].iter().filter(|t| t.span().1 >= x0).collect()
    }

    pub fn len(&self) -> usize {
        self.trees.len()
    }

    pub fn is_empty(&self) -> bool {
        self.trees.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `PLATYPUS_TREE_SHEET=file.ppm` (and `PLATYPUS_TREE_SEED`): a sheet of
    /// trees as they'd stand in the world, to look at.
    #[test]
    fn a_sheet_of_trees() {
        let Ok(path) = std::env::var("PLATYPUS_TREE_SHEET") else { return };
        let seed = std::env::var("PLATYPUS_TREE_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1u64);
        let species = match std::env::var("PLATYPUS_TREE_KIND").as_deref() {
            Ok("elder") => Species::Elder,
            Ok("conifer") => Species::Conifer,
            Ok("oak") => Species::Oak,
            Ok("birch") => Species::Birch,
            Ok("willow") => Species::Willow,
            Ok("pine") => Species::Pine,
            _ => Species::Broadleaf,
        };
        let edge = Perlin::new(7);
        let mut rng = Rng::seeded(&[seed, 0x7EE5]);
        let (cols, rows, cw, ch) = (5, 3, 400, 340);
        let (w, h) = (cols * cw, rows * ch);
        let mut px = vec![[0u8; 3]; (w * h) as usize];
        let wood = if species == Species::Birch { [(52, 48, 44), (168, 166, 156), (212, 212, 202), (238, 238, 230)] } else { [(58, 36, 20), (88, 58, 30), (118, 80, 42), (138, 96, 54)] };
        let leaves: &[(u8, u8, u8)] = match species {
            Species::Elder => &[(10, 30, 22), (16, 44, 30), (24, 60, 38), (34, 76, 46)],
            Species::Birch => &[(58, 96, 30), (86, 128, 40), (118, 160, 52), (156, 190, 70)],
            Species::Conifer | Species::Pine => &[(12, 30, 20), (20, 46, 28), (28, 60, 34), (36, 74, 40), (42, 84, 46), (206, 218, 230), (238, 242, 248)],
            _ => &[(24, 64, 26), (36, 92, 34), (52, 122, 42), (76, 150, 54)],
        };
        let snowy = std::env::var("PLATYPUS_TREE_SNOW").is_ok();
        for r in 0..rows {
            for c in 0..cols {
                let t = Tree::plan(0, 0, &mut rng, species, snowy, 1.0);
                for y in 0..ch {
                    for x in 0..cw {
                        let (wx, wy) = (x - cw / 2, ch - 22 - y);
                        let sky = (150 - (y * 40 / ch) as u8, 190 - (y * 30 / ch) as u8, 235);
                        let col = if wy < 0 {
                            (70, 52, 36)
                        } else {
                            match t.part_at(wx, wy, &edge) {
                                Some(TreePart::Wood(s)) => wood[(s as usize * 4 / 256).min(3)],
                                Some(TreePart::Leaves(_, s)) => leaves[(s as usize * leaves.len() / 256).min(leaves.len() - 1)],
                                Some(TreePart::Hidden(_, s)) if std::env::var("PLATYPUS_TREE_BONES").is_ok() => (200 + s / 8, 60, 200),
                    Some(TreePart::Hidden(_, s)) => leaves[(s as usize * leaves.len() / 256).min(leaves.len() - 1)],
                    None => sky,
                            }
                        };
                        px[((r * ch + y) * w + c * cw + x) as usize] = [col.0, col.1, col.2];
                    }
                }
            }
        }
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        out.extend(px.iter().flatten());
        std::fs::write(path, out).expect("the sheet");
    }

    /// `Forest::near` relies on this bound; giants are the ones that test it.
    #[test]
    fn every_tree_fits_its_reach_and_some_are_giants() {
        let mut rng = Rng::seeded(&[9, 9]);
        let mut tallest = 0;
        for k in 0..8000 {
            let kind = [Species::Broadleaf, Species::Oak, Species::Birch, Species::Willow, Species::Pine, Species::Elder, Species::Conifer][k % 7];
            let t = Tree::plan(0, 0, &mut rng, if k < 4000 { Species::Broadleaf } else { kind }, false, if k < 4000 { 1.0 } else { 1.6 });
            let (l, r) = t.span();
            assert!(-l <= TREE_REACH && r <= TREE_REACH, "tree {} tall spans {l}..{r}", t.height);
            tallest = tallest.max(t.height);
        }
        assert!(tallest >= 210, "giants grow ({tallest})");
    }
}
