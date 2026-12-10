//! Rigid pixel bodies (SPEC §3.11). A big piece that breaks off whole (a
//! felled tree, a severed branch) leaves the grid, flies as one rotating
//! object, and becomes cells again when it comes to rest.
//!
//! The body keeps its cells in a local grid and is drawn and queried by
//! mapping world cells back into it, so it stays pixel-crisp at any angle.
//! Orientation is a unit complex number turned by a short Taylor series
//! rather than `sin`/`cos`, so stepping is the same on every machine (co-op).
//!
//! Contacts are the body's boundary cells that end up inside solid world
//! cells, resolved with sequential impulses (normal + friction). Leaves
//! (plants) don't collide: when the crown hits the ground they are shed as a
//! flurry.

use crate::cell::Cell;
use crate::coords::CellPos;
use crate::material::{Kind, MaterialTable};

/// Detached pieces at least this big become bodies; smaller ones crumble.
pub const BODY_MIN_CELLS: usize = 144;
/// Objects (`MaterialDef::object`) as small as this still come away whole.
pub const OBJECT_MIN_CELLS: usize = 9;
/// Biggest piece that lifts out as an object (bigger is ground: a kick
/// into a mountain does nothing).
pub const OBJECT_MAX: usize = 5_625;
/// Cells per tick²; the same as particles and creatures.
const GRAVITY: f32 = crate::particles::GRAVITY;
/// Fastest a boundary cell may move per substep (cells), so it can't skip
/// through a thin floor.
const MAX_SUBSTEP_TRAVEL: f32 = 0.6;
const MAX_SUBSTEPS: u32 = 36;
const MAX_SPEED: f32 = 18.0;
const MAX_SPIN: f32 = 0.25;
const FRICTION: f32 = 0.7;
const SOLVER_ITERATIONS: usize = 6;
/// Share of the deepest penetration corrected per substep. (A fixed push
/// lifted a resting log clear of the ground every few ticks, so it bounced
/// forever and never settled.)
const PUSH_OUT: f32 = 0.8;
/// Slower than this (cells/tick at the fastest point) counts as still.
const REST_SPEED: f32 = 0.06;
const REST_TICKS: u32 = 15;
/// Gives up and settles wherever it is (wedged, or balanced on a point).
const MAX_AGE: u32 = 600;
/// Under this much gravity (a share) it's weightless (`climate::WEIGHTLESS`).
const WEIGHTLESS_G: f32 = crate::climate::WEIGHTLESS as f32 / 256.0;
/// In a liquid: the share of its speed there it loses a tick (drag), and
/// the most points of it that are tried for being under.
const DRAG: f32 = 0.08;
/// More of it the faster it goes (a share more per cell a tick): it
/// plunges in a little way, not to the bottom.
const DRAG_FAST: f32 = 0.08;
const BULK_SAMPLES: usize = 160;
/// Leaves weigh this much relative to wood.
const LEAF_WEIGHT: f32 = 0.15;

/// What a body bumps into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// Solid playfield: ground, rock, logs.
    Front,
    /// Solid background: a stump, another tree's trunk.
    Back,
}

pub struct Body {
    pub id: u32,
    w: i32,
    h: i32,
    /// `w * h`, row-major from the bottom; `Cell::AIR` is empty.
    cells: Vec<Cell>,
    /// Centre of mass in local grid coordinates.
    com: [f32; 2],
    /// World position of the centre of mass (cells).
    pub pos: [f32; 2],
    /// Orientation as (cos, sin).
    pub rot: [f32; 2],
    /// Cells per tick.
    pub vel: [f32; 2],
    /// Radians per tick, counter-clockwise.
    pub omega: f32,
    inv_mass: f32,
    inv_inertia: f32,
    /// Colliding boundary cells (centres), relative to the centre of mass.
    hull: Vec<[f32; 2]>,
    /// Outer leaf cells, relative to the centre of mass: touching ground sheds.
    foliage: Vec<[f32; 2]>,
    /// Some of its solid cells, evenly through it (relative to the centre
    /// of mass): where liquid bears it up and drags on it.
    bulk: Vec<[f32; 2]>,
    /// What it's made of weighs, on average (its solid cells' density).
    pub density: f32,
    /// Ticks since any of it was in a liquid.
    dry: u32,
    /// Farthest cell from the centre of mass.
    pub radius: f32,
    pub age: u32,
    still: u32,
    /// Ticks since it last touched anything.
    airborne: u32,
    /// Last contact was with the playfield: it settles there, as a log.
    pub(crate) rests_on_front: bool,
    /// Where it broke off (centre, half-size): the only background it collides with.
    pub(crate) hinge: Option<(CellPos, i32)>,
    /// A felled tree's log: when it comes to rest (or is touched) it's
    /// loot (`World::take_logged`), not cells again.
    pub log: bool,
    /// A felled tree cracking into logs, up from its cut (`World::crack`).
    pub(crate) crack: Option<Crack>,
    /// Most of what's solid in it is growth (a tree's wood).
    pub(crate) wood: bool,
    /// It fell off a standing growth (a tree, a limb of one; or snapped
    /// off one that did): a knock snaps its limbs (`Body::snap`). Not a
    /// log lying in the playfield, kicked or dug out: that lands whole.
    pub(crate) limbs: bool,
    /// A limb's hold on the body it grew from (`parts`, `step_group`): it
    /// bends there, and past what it bears it snaps off.
    pub(crate) joint: Option<Joint>,
}

/// Where a limb is joined to the body it grew from: a pin at its neck, and
/// a spring that holds it at the angle it grew at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Joint {
    /// The body it's joined to (its id).
    pub parent: u32,
    /// The neck, in that body's grid (cells) and in its own.
    pub at: [f32; 2],
    pub own: [f32; 2],
    /// The turning force it answers a radian of bend with, and what it
    /// takes out of a radian a tick of bending.
    pub stiff: f32,
    pub damp: f32,
    /// The most turning force it bears: asked more, it folds (its `rest`
    /// goes with it).
    pub bears: f32,
    /// The bend it's at rest at (radians): as it grew it bore its own
    /// weight, so standing as it stood it hangs unbent. And that as it
    /// grew (`grew`): folded `FOLD_MOST` from it, it snaps.
    pub rest: f32,
    pub grew: f32,
}

/// A falling tree's wood is looked at in bands this many cells deep, up
/// from its foot: where a band's cells part in two, a limb leaves.
const LIMB_BAND: u32 = 4;
/// A limb is jointed if it has this much wood, runs this far (cells, along
/// it); the biggest so many of a tree, limbs of limbs this deep.
const LIMB_MIN: u32 = 120;
const LIMB_LONG: u32 = 20;
const LIMBS_MOST: usize = 8;
const LIMB_DEEP: u8 = 2;
/// A limb's joint is a spring: stiff enough that the limb's own weight,
/// held out level, bends it `BEND_SAG` (radians), losing this share of
/// critical damping. It bears a turning force of `NECK_BEARS` for each
/// cell across its neck, cubed (a beam), or `BEARS_OWN` times what its
/// own weight asks held out level, if that's more (it grew to carry
/// itself). Asked more it folds, green wood, and stays folded; folded
/// `FOLD_MOST` (radians) from how it grew, it snaps off.
const BEND_SAG: f32 = 0.07;
const BEND_DAMP: f32 = 0.8;
const NECK_BEARS: f32 = 60.0;
const BEARS_OWN: f32 = 2.5;
const FOLD_MOST: f32 = 0.9;
/// Leaves this near another piece's cells (cells, straight across or up)
/// are that piece's too: where a limb bends away, its crown opens on
/// leaves, not on sky. (They weigh next to nothing, and are shed, never
/// set down: twice is no more.)
const LEAF_LAP: i32 = 3;
/// A jointed tree is at rest when no part of it moves faster than this
/// (its joints keep it creeping a little where a lone body lies dead still).
const GROUP_REST_SPEED: f32 = REST_SPEED * 3.0;
/// Rounds of impulses a substep for a jointed tree (more than a lone
/// body's: its weight goes to the ground through its joints).
const GROUP_ITERATIONS: usize = 10;

/// A piece of a falling tree (`parts`): its cells, the piece it grew from
/// (an index; the first is the stem, of nothing), and its neck (world,
/// cells; how many across).
pub(crate) struct Part {
    pub cells: Vec<(CellPos, Cell)>,
    pub parent: usize,
    pub at: [f32; 2],
    pub wide: u32,
}

/// A tree's cells (world positions, as it stood) as its stem and its
/// larger limbs, each with the leaves nearest it. Out from its foot
/// through its wood, a band of cells at a time: a band in two pieces is a
/// fork, the heavier side the stem going on, the other a limb if there's
/// enough of it (`LIMB_MIN`, `LIMB_LONG`).
pub(crate) fn parts(cells: &[(CellPos, Cell)], mats: &MaterialTable) -> Vec<Part> {
    const NONE: u32 = u32::MAX;
    let whole = |cells: &[(CellPos, Cell)]| vec![Part { cells: cells.to_vec(), parent: 0, at: [0.0; 2], wide: 0 }];
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for (p, _) in cells {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    if cells.is_empty() {
        return whole(cells);
    }
    let (w, h) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let at = |p: CellPos| (p.y - y0) as usize * w + (p.x - x0) as usize;
    // 0: nothing, 1: leaves, 2: wood.
    let mut what = vec![0u8; w * h];
    for &(p, c) in cells {
        what[at(p)] = if Body::collides(mats, c) { 2 } else { 1 };
    }
    let around = |i: usize| {
        let (x, y) = (i % w, i / w);
        [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)].into_iter().flatten()
    };
    // How far each cell of wood is from the foot, through the wood, and
    // the cell it was reached from.
    let Some(low) = (0..w * h).find(|&i| what[i] == 2).map(|i| i / w) else { return whole(cells) };
    let mut far = vec![NONE; w * h];
    let mut from = vec![NONE; w * h];
    let mut order: Vec<usize> = (low * w..((low + 2).min(h)) * w).filter(|&i| what[i] == 2).collect();
    for &i in &order {
        far[i] = 0;
    }
    let mut k = 0;
    while k < order.len() {
        let i = order[k];
        k += 1;
        for q in around(i) {
            if what[q] == 2 && far[q] == NONE {
                far[q] = far[i] + 1;
                from[q] = i as u32;
                order.push(q);
            }
        }
    }
    // The pieces of each band (`nodes`): the band, the node it grew from,
    // the wood on it and beyond, how far that runs, its first cells.
    struct Node {
        band: u32,
        parent: u32,
        mass: u32,
        reach: u32,
        neck: Vec<usize>,
    }
    let mut node = vec![NONE; w * h];
    let mut nodes: Vec<Node> = Vec::new();
    let mut flood: Vec<usize> = Vec::new();
    for &start in &order {
        if node[start] != NONE {
            continue;
        }
        let band = far[start] / LIMB_BAND;
        let id = nodes.len() as u32;
        let mut n = Node { band, parent: NONE, mass: 0, reach: 0, neck: Vec::new() };
        node[start] = id;
        flood.clear();
        flood.push(start);
        while let Some(i) = flood.pop() {
            n.mass += 1;
            n.reach = n.reach.max(far[i]);
            if far[i] == band * LIMB_BAND {
                n.neck.push(i);
                if n.parent == NONE && from[i] != NONE {
                    n.parent = node[from[i] as usize];
                }
            }
            for q in around(i) {
                if what[q] == 2 && node[q] == NONE && far[q] != NONE && far[q] / LIMB_BAND == band {
                    node[q] = id;
                    flood.push(q);
                }
            }
        }
        nodes.push(n);
    }
    // (A node's parent is of the band before: made before it.)
    for i in (0..nodes.len()).rev() {
        let p = nodes[i].parent;
        if p != NONE {
            let (mass, reach) = (nodes[i].mass, nodes[i].reach);
            nodes[p as usize].mass += mass;
            nodes[p as usize].reach = nodes[p as usize].reach.max(reach);
        }
    }
    // At each fork the heaviest goes on as what forked; the others are limbs.
    let mut heaviest = vec![NONE; nodes.len()];
    for i in 0..nodes.len() {
        let p = nodes[i].parent;
        if p != NONE && (heaviest[p as usize] == NONE || nodes[i].mass > nodes[heaviest[p as usize] as usize].mass) {
            heaviest[p as usize] = i as u32;
        }
    }
    let mut limbs: Vec<usize> = (0..nodes.len())
        .filter(|&i| {
            let n = &nodes[i];
            n.parent != NONE && heaviest[n.parent as usize] != i as u32 && n.mass >= LIMB_MIN && n.reach - n.band * LIMB_BAND >= LIMB_LONG && !n.neck.is_empty()
        })
        .collect();
    limbs.sort_by_key(|&i| (std::cmp::Reverse(nodes[i].mass), i));
    limbs.truncate(LIMBS_MOST);
    limbs.sort();
    if limbs.is_empty() {
        return whole(cells);
    }
    // Which part each node is of: its own if it's a limb's first, else
    // what it grew from is of.
    let mut part_of = vec![0usize; nodes.len()];
    let mut deep = vec![0u8];
    let mut out = vec![Part { cells: Vec::new(), parent: 0, at: [0.0; 2], wide: 0 }];
    for i in 0..nodes.len() {
        let grew = if nodes[i].parent == NONE { 0 } else { part_of[nodes[i].parent as usize] };
        if limbs.binary_search(&i).is_ok() && deep[grew] < LIMB_DEEP {
            let neck = &nodes[i].neck;
            let sum = neck.iter().fold([0.0f32; 2], |a, &c| [a[0] + (c % w) as f32 + 0.5, a[1] + (c / w) as f32 + 0.5]);
            let n = neck.len() as f32;
            part_of[i] = out.len();
            deep.push(deep[grew] + 1);
            out.push(Part { cells: Vec::new(), parent: grew, at: [x0 as f32 + sum[0] / n, y0 as f32 + sum[1] / n], wide: neck.len() as u32 });
        } else {
            part_of[i] = grew;
        }
    }
    // Each cell to its part: wood by its node, leaves by the wood nearest
    // (through leaves).
    let mut of = vec![NONE; w * h];
    let mut reached: Vec<usize> = Vec::new();
    for i in 0..w * h {
        if what[i] == 2 {
            of[i] = if node[i] == NONE { 0 } else { part_of[node[i] as usize] as u32 };
            reached.push(i);
        }
    }
    let mut k = 0;
    while k < reached.len() {
        let i = reached[k];
        k += 1;
        for q in around(i) {
            if what[q] == 1 && of[q] == NONE {
                of[q] = of[i];
                reached.push(q);
            }
        }
    }
    for &(p, c) in cells {
        let i = at(p);
        let part = if of[i] == NONE { 0 } else { of[i] as usize };
        out[part].cells.push((p, c));
        if what[i] != 1 {
            continue;
        }
        let mut also = [usize::MAX; 4];
        for (k, (dx, dy)) in [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().enumerate() {
            for d in 1..=LEAF_LAP {
                let (x, y) = (p.x - x0 + dx * d, p.y - y0 + dy * d);
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                    break;
                }
                let q = y as usize * w + x as usize;
                if what[q] != 0 && of[q] != NONE && of[q] as usize != part {
                    also[k] = of[q] as usize;
                    break;
                }
            }
        }
        for k in 0..4 {
            if also[k] != usize::MAX && !also[..k].contains(&also[k]) {
                out[also[k]].cells.push((p, c));
            }
        }
    }
    out
}

/// A felled tree cracking into logs: the next row of its grid to break
/// off (from its bottom, the cut), how many rows a band, how wide a log.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Crack {
    pub next: i32,
    pub band: i32,
    pub tile: i32,
}

/// A log rests this many ticks before it's loot (it tumbles, stops, lies
/// there a moment).
const LOG_REST_TICKS: u32 = 40;
/// A log's band of cells this small (or smaller) goes in with its
/// neighbour.
const LOG_MIN_CELLS: usize = 12;

/// What happened to a body this tick.
#[derive(Default)]
pub(crate) struct BodyEvents {
    /// Its crown touched the ground: shed the leaves.
    pub shed: bool,
    /// Came to rest (or timed out): turn it back into cells.
    pub settled: bool,
    /// The hardest knock it took this tick: the speed (cells/tick) the ground
    /// took out of it in one substep. A brittle body breaks past its limit.
    pub impact: f32,
    /// The hardest knock the playfield gave one spot of it this tick: the
    /// cell of its grid there, and the push (mass × cells/tick; with what
    /// landed close by it).
    pub knock: Option<([i32; 2], f32)>,
}

/// A limb snapped off a body (`Body::snap`).
pub(crate) struct Snap {
    /// What came off, if it's big enough to fly on whole.
    pub piece: Option<Body>,
    /// Too small for that: its cells (where, what, how fast).
    pub crumbs: Vec<([f32; 2], Cell, [f32; 2])>,
    /// The break itself: splinters.
    pub chips: Vec<([f32; 2], Cell, [f32; 2])>,
}

/// A knock no nearer than this to where the limb gives (cells along it)
/// snaps it: nearer, it only bruises (no end of crumbs off every corner).
const SNAP_LEVER: usize = 3;
/// Knocks landing within this of the hardest (cells) push with it.
const KNOCK_NEAR: f32 = 6.0;

#[inline]
fn cross(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

#[inline]
fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

#[inline]
fn len(a: [f32; 2]) -> f32 {
    dot(a, a).sqrt()
}

/// Turn a (cos, sin) orientation by a small angle, without libm.
fn turn(rot: [f32; 2], a: f32) -> [f32; 2] {
    let a2 = a * a;
    let c = 1.0 - a2 * 0.5 + a2 * a2 / 24.0;
    let s = a * (1.0 - a2 / 6.0 + a2 * a2 / 120.0);
    let r = [rot[0] * c - rot[1] * s, rot[0] * s + rot[1] * c];
    let n = len(r);
    [r[0] / n, r[1] / n]
}

#[inline]
fn rotate(rot: [f32; 2], v: [f32; 2]) -> [f32; 2] {
    [rot[0] * v[0] - rot[1] * v[1], rot[1] * v[0] + rot[0] * v[1]]
}

#[inline]
fn floor_cell(p: [f32; 2]) -> CellPos {
    CellPos::new(p[0].floor() as i32, p[1].floor() as i32)
}

impl Body {
    /// Lift `cells` (world positions) out of the world into a body at rest.
    pub(crate) fn new(id: u32, cells: &[(CellPos, Cell)], mats: &MaterialTable) -> Body {
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for (p, _) in cells {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
        let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
        let mut grid = vec![Cell::AIR; (w * h) as usize];
        for &(p, c) in cells {
            grid[((p.y - y0) * w + (p.x - x0)) as usize] = c;
        }
        let mut body = Body {
            id,
            w,
            h,
            cells: grid,
            com: [0.0; 2],
            pos: [0.0; 2],
            rot: [1.0, 0.0],
            vel: [0.0; 2],
            omega: 0.0,
            inv_mass: 0.0,
            inv_inertia: 0.0,
            hull: Vec::new(),
            foliage: Vec::new(),
            bulk: Vec::new(),
            density: 1000.0,
            dry: u32::MAX / 2,
            radius: 0.0,
            age: 0,
            still: 0,
            airborne: 0,
            rests_on_front: false,
            hinge: None,
            log: false,
            crack: None,
            wood: false,
            limbs: false,
            joint: None,
        };
        body.recompute(mats);
        // Unrotated: the local grid's origin sits at (x0, y0).
        body.pos = [x0 as f32 + body.com[0], y0 as f32 + body.com[1]];
        body
    }

    #[inline]
    fn local(&self, lx: i32, ly: i32) -> Option<Cell> {
        (lx >= 0 && ly >= 0 && lx < self.w && ly < self.h)
            .then(|| self.cells[(ly * self.w + lx) as usize])
            .filter(|c| !c.is_air())
    }

    fn collides(mats: &MaterialTable, c: Cell) -> bool {
        !c.is_air() && mats.phys(c.material).kind != Kind::Plant
    }

    /// Mass, centre of mass, inertia and the contact samples, from the cells.
    /// Keeps the body where it is in the world.
    fn recompute(&mut self, mats: &MaterialTable) {
        let old_com = self.com;
        let (mut m, mut mx, mut my) = (0.0f32, 0.0f32, 0.0f32);
        let weight = |c: Cell| if Self::collides(mats, c) { 1.0 } else { LEAF_WEIGHT };
        for ly in 0..self.h {
            for lx in 0..self.w {
                if let Some(c) = self.local(lx, ly) {
                    let k = weight(c);
                    m += k;
                    mx += k * (lx as f32 + 0.5);
                    my += k * (ly as f32 + 0.5);
                }
            }
        }
        let m = m.max(1e-3);
        self.com = [mx / m, my / m];
        // Where the new centre of mass is in the world, before `pos` moves to it.
        if self.inv_mass > 0.0 {
            let shift = rotate(self.rot, [self.com[0] - old_com[0], self.com[1] - old_com[1]]);
            self.pos = [self.pos[0] + shift[0], self.pos[1] + shift[1]];
        }
        let mut inertia = 0.0f32;
        self.hull.clear();
        self.foliage.clear();
        self.radius = 1.0;
        for ly in 0..self.h {
            for lx in 0..self.w {
                let Some(c) = self.local(lx, ly) else { continue };
                let r = [lx as f32 + 0.5 - self.com[0], ly as f32 + 0.5 - self.com[1]];
                inertia += weight(c) * (dot(r, r) + 1.0 / 6.0);
                self.radius = self.radius.max(len(r) + 0.71);
                let solid = Self::collides(mats, c);
                let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| match self.local(lx + dx, ly + dy) {
                    None => true,
                    Some(n) => solid && !Self::collides(mats, n),
                });
                if edge {
                    if solid { self.hull.push(r) } else { self.foliage.push(r) }
                }
            }
        }
        self.inv_mass = 1.0 / m;
        self.inv_inertia = 1.0 / inertia.max(1e-3);
        let solid: Vec<(i32, i32, Cell)> = (0..self.h).flat_map(|ly| (0..self.w).map(move |lx| (lx, ly))).filter_map(|(lx, ly)| self.local(lx, ly).filter(|&c| Self::collides(mats, c)).map(|c| (lx, ly, c))).collect();
        let every = solid.len().div_ceil(BULK_SAMPLES).max(1);
        self.bulk = solid.iter().step_by(every).map(|&(lx, ly, _)| [lx as f32 + 0.5 - self.com[0], ly as f32 + 0.5 - self.com[1]]).collect();
        self.wood = solid.iter().filter(|&&(_, _, c)| mats.phys(c.material).grows).count() * 2 > solid.len();
        self.density = if solid.is_empty() { 1000.0 } else { solid.iter().map(|&(_, _, c)| mats.phys(c.material).density as f32).sum::<f32>() / solid.len() as f32 };
    }

    /// World point of a point given relative to the centre of mass.
    #[inline]
    fn world_of(&self, r: [f32; 2]) -> [f32; 2] {
        let v = rotate(self.rot, r);
        [self.pos[0] + v[0], self.pos[1] + v[1]]
    }

    /// The body's cell covering world point `p`, if any.
    pub fn sample(&self, p: [f32; 2]) -> Option<Cell> {
        let d = [p[0] - self.pos[0], p[1] - self.pos[1]];
        // Inverse rotation: (cos, -sin).
        let l = [self.rot[0] * d[0] + self.rot[1] * d[1], -self.rot[1] * d[0] + self.rot[0] * d[1]];
        let (lx, ly) = ((l[0] + self.com[0]).floor() as i32, (l[1] + self.com[1]).floor() as i32);
        self.local(lx, ly)
    }

    /// World cells the body could cover, as (min, max) inclusive.
    pub fn bounds(&self) -> (CellPos, CellPos) {
        let r = self.radius.ceil() as i32 + 1;
        let c = floor_cell(self.pos);
        (c.offset(-r, -r), c.offset(r, r))
    }

    /// The body as world cells, as it would be written back into the grid.
    pub fn world_cells(&self) -> impl Iterator<Item = (CellPos, Cell)> + '_ {
        let (lo, hi) = self.bounds();
        (lo.y..=hi.y).flat_map(move |y| (lo.x..=hi.x).map(move |x| CellPos::new(x, y))).filter_map(move |p| {
            self.sample([p.x as f32 + 0.5, p.y as f32 + 0.5]).map(|c| (p, c))
        })
    }

    /// Velocity (cells/tick) of the body at world point `p`.
    pub fn velocity_at(&self, p: [f32; 2]) -> [f32; 2] {
        let r = [p[0] - self.pos[0], p[1] - self.pos[1]];
        [self.vel[0] - self.omega * r[1], self.vel[1] + self.omega * r[0]]
    }

    /// Fastest any part of it moves (cells/tick).
    pub fn top_speed(&self) -> f32 {
        len(self.vel) + self.omega.abs() * self.radius
    }

    /// Strip the leaves. Returns them (world position, cell, velocity).
    pub(crate) fn shed(&mut self, mats: &MaterialTable) -> Vec<([f32; 2], Cell, [f32; 2])> {
        let mut out = Vec::new();
        for ly in 0..self.h {
            for lx in 0..self.w {
                let i = (ly * self.w + lx) as usize;
                let c = self.cells[i];
                if c.is_air() || Self::collides(mats, c) {
                    continue;
                }
                let r = [lx as f32 + 0.5 - self.com[0], ly as f32 + 0.5 - self.com[1]];
                let p = self.world_of(r);
                out.push((p, c, self.velocity_at(p)));
                self.cells[i] = Cell::AIR;
            }
        }
        self.recompute(mats);
        out
    }

    pub fn is_empty(&self) -> bool {
        self.hull.is_empty()
    }

    /// A felled tree's, coming apart into logs or one of them: it doesn't
    /// batter the player.
    pub fn logging(&self) -> bool {
        self.log || self.crack.is_some()
    }

    /// Rows of its grid.
    pub(crate) fn rows(&self) -> i32 {
        self.h
    }

    /// What it's made of (what's solid in it, not its leaves): material,
    /// cells.
    pub fn loot(&self, mats: &MaterialTable) -> Vec<(crate::material::MaterialId, u32)> {
        let mut out: Vec<(crate::material::MaterialId, u32)> = Vec::new();
        for &c in &self.cells {
            if !Self::collides(mats, c) {
                continue;
            }
            match out.iter_mut().find(|(m, _)| *m == c.material) {
                Some((_, n)) => *n += 1,
                None => out.push((c.material, 1)),
            }
        }
        out
    }

    /// Break the solid cells of rows `rows` off it, `tile` columns to a
    /// piece (a piece too small goes in with the nearest one), as bodies
    /// of their own (ids from `next_id`), where they were and moving as
    /// that part of it was. What's left of it stays (its leaves too).
    pub(crate) fn carve(&mut self, rows: std::ops::Range<i32>, tile: i32, mats: &MaterialTable, next_id: &mut u32) -> Vec<Body> {
        let tiles = (self.w + tile - 1) / tile.max(1);
        let mut groups: Vec<Vec<(CellPos, Cell)>> = vec![Vec::new(); tiles.max(1) as usize];
        for ly in rows.start.max(0)..rows.end.min(self.h) {
            for lx in 0..self.w {
                let i = (ly * self.w + lx) as usize;
                let c = self.cells[i];
                if Self::collides(mats, c) {
                    groups[(lx / tile) as usize].push((CellPos::new(lx, ly), c));
                    self.cells[i] = Cell::AIR;
                }
            }
        }
        // (Too small: into the nearest big enough (or the biggest).)
        let big: Vec<usize> = (0..groups.len()).filter(|&g| groups[g].len() > LOG_MIN_CELLS).collect();
        let keep = |g: usize| big.iter().copied().min_by_key(|&b| (b as i32 - g as i32).abs());
        let biggest = (0..groups.len()).max_by_key(|&g| groups[g].len());
        for g in 0..groups.len() {
            if groups[g].is_empty() || groups[g].len() > LOG_MIN_CELLS {
                continue;
            }
            if let Some(to) = keep(g).or(biggest).filter(|&t| t != g) {
                let moved = std::mem::take(&mut groups[g]);
                groups[to].extend(moved);
            }
        }
        let mut out = Vec::new();
        for cells in groups.into_iter().filter(|g| !g.is_empty()) {
            let mut piece = Body::new(*next_id, &cells, mats);
            *next_id = next_id.wrapping_add(1);
            // (`Body::new` put it in grid coordinates: where that is now.)
            let r = [piece.pos[0] - self.com[0], piece.pos[1] - self.com[1]];
            piece.pos = self.world_of(r);
            piece.rot = self.rot;
            piece.vel = self.velocity_at(piece.pos);
            piece.omega = self.omega;
            piece.log = true;
            piece.rests_on_front = true;
            out.push(piece);
        }
        if !out.is_empty() {
            self.recompute(mats);
        }
        out
    }

    /// A knock of `push` (mass × cells/tick) on its cell `at` (of its
    /// grid) snaps it where it's weakest between there and the rest of
    /// it, if anywhere gives: a limb comes off at its neck, a twig near
    /// its end, a trunk hardly ever.
    ///
    /// Out from the knock, a step at a time through what's solid, each
    /// ring of cells is a section across it: so many cells wide (`w`), so
    /// far along (`k`, the lever: or as far as the body goes on beyond
    /// it, if that's less), with so much of the body beyond it still to
    /// be stopped (`rest`: the knock bends a section only by what it must
    /// drag after it). It's a beam: it bears `strength × w³`, and the
    /// knock asks `push × rest × lever` of it. The section asked the most
    /// beyond what it bears breaks.
    ///
    /// `whole`: what comes off may fly on as a body (else it's crumbs).
    /// `keep`: points of its grid that must stay on it (the necks of
    /// limbs jointed to it, and its own: `Joint`): it gives only short
    /// of the nearest, a twig off it and not what its joints hold.
    pub(crate) fn snap(&mut self, at: [i32; 2], push: f32, strength: f32, whole: bool, keep: &[[f32; 2]], mats: &MaterialTable, next_id: &mut u32) -> Option<Snap> {
        let solid = |b: &Body, lx: i32, ly: i32| b.local(lx, ly).is_some_and(|c| Self::collides(mats, c));
        if !solid(self, at[0], at[1]) {
            return None;
        }
        const FAR: u16 = u16::MAX;
        let mut far = vec![FAR; (self.w * self.h) as usize];
        let mut ring: Vec<(i32, i32)> = vec![(at[0], at[1])];
        far[(at[1] * self.w + at[0]) as usize] = 0;
        // How many cells each ring has.
        let mut wide: Vec<u32> = Vec::new();
        while !ring.is_empty() && wide.len() < FAR as usize - 1 {
            wide.push(ring.len() as u32);
            let k = wide.len() as u16;
            let mut next = Vec::with_capacity(ring.len() + 4);
            for &(lx, ly) in &ring {
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (qx, qy) = (lx + dx, ly + dy);
                    if solid(self, qx, qy) && far[(qy * self.w + qx) as usize] == FAR {
                        far[(qy * self.w + qx) as usize] = k;
                        next.push((qx, qy));
                    }
                }
            }
            ring = next;
        }
        let all = self.cells.iter().filter(|&&c| Self::collides(mats, c)).count() as f32;
        let mut short = wide.len();
        for p in keep {
            let (cx, cy) = (p[0].floor() as i32, p[1].floor() as i32);
            for ly in (cy - 2).max(0)..=(cy + 2).min(self.h - 1) {
                for lx in (cx - 2).max(0)..=(cx + 2).min(self.w - 1) {
                    let f = far[(ly * self.w + lx) as usize];
                    if f != FAR {
                        short = short.min(f as usize);
                    }
                }
            }
        }
        // The section asked the most of what it bears.
        let mut worst: Option<(usize, f32)> = None;
        let mut near = 0u32;
        for k in 0..wide.len().min(short) {
            near += wide[k];
            // (Nothing beyond it: that's its far end, not a neck.)
            let rest = all - near as f32;
            if k < SNAP_LEVER || rest < 1.0 {
                continue;
            }
            let w = wide[k] as f32;
            // (Its lever: from the knock, or what's beyond it if that's
            // the shorter: a far twig is bent by its own length only.)
            let lever = k.min(wide.len() - k) as f32;
            let asked = push * (rest / all) * lever / (strength * w * w * w);
            if asked > 1.0 && worst.is_none_or(|(_, a)| asked > a) {
                worst = Some((k, asked));
            }
        }
        let (cut, _) = worst?;
        let (mut piece, mut line) = (Vec::new(), Vec::new());
        for ly in 0..self.h {
            for lx in 0..self.w {
                let i = (ly * self.w + lx) as usize;
                let k = far[i] as usize;
                if far[i] == FAR || k > cut {
                    continue;
                }
                let c = self.cells[i];
                self.cells[i] = Cell::AIR;
                if k == cut { line.push((CellPos::new(lx, ly), c)) } else { piece.push((CellPos::new(lx, ly), c)) }
            }
        }
        // (Where each is in the world now, and how it moves, before the
        // body's centre shifts to what's left of it.)
        let flying = |b: &Body, cells: Vec<(CellPos, Cell)>| -> Vec<([f32; 2], Cell, [f32; 2])> {
            cells
                .into_iter()
                .map(|(p, c)| {
                    let at = b.world_of([p.x as f32 + 0.5 - b.com[0], p.y as f32 + 0.5 - b.com[1]]);
                    (at, c, b.velocity_at(at))
                })
                .collect()
        };
        let mut out = Snap { piece: None, crumbs: Vec::new(), chips: flying(self, line) };
        if whole && piece.len() >= OBJECT_MIN_CELLS {
            let mut part = Body::new(*next_id, &piece, mats);
            *next_id = next_id.wrapping_add(1);
            let r = [part.pos[0] - self.com[0], part.pos[1] - self.com[1]];
            part.pos = self.world_of(r);
            part.rot = self.rot;
            part.vel = self.velocity_at(part.pos);
            part.omega = self.omega;
            part.rests_on_front = true;
            part.limbs = true;
            out.piece = Some(part);
        } else {
            out.crumbs = flying(self, piece);
        }
        self.recompute(mats);
        Some(out)
    }

    /// Break along a line through its centre of mass at `angle` (given as
    /// (cos, sin)): its cells on each side, as world cells.
    pub(crate) fn split(&self, dir: [f32; 2]) -> [Vec<(CellPos, Cell)>; 2] {
        let mut sides = [Vec::new(), Vec::new()];
        for (p, c) in self.world_cells() {
            let r = [p.x as f32 + 0.5 - self.pos[0], p.y as f32 + 0.5 - self.pos[1]];
            sides[(dot(r, dir) >= 0.0) as usize].push((p, c));
        }
        sides
    }

    /// Lying nearly square (within ~11° of a quarter turn), exactly square:
    /// written back into the grid it then maps cell for cell (tilted, the
    /// grid resamples it and a cell can come or go). Comparisons only, no
    /// trig: the same on every machine.
    pub(crate) fn square_up(&mut self) {
        const NEAR: f32 = 0.2;
        let [c, s] = self.rot;
        if s.abs() < NEAR {
            self.rot = [c.signum(), 0.0];
        } else if c.abs() < NEAR {
            self.rot = [0.0, s.signum()];
        }
    }

    /// The spin (radians/tick) that carries it, standing on a foot
    /// `foot` cells to each side at height `low`, over the edge of that
    /// foot and down (half as much again as it takes: its centre of mass
    /// must rise as it pivots on the edge), at least a nudge.
    pub(crate) fn tip_spin(&self, low: f32, foot: f32) -> f32 {
        let up = (self.pos[1] - low).max(1.0);
        let arm2 = up * up + foot * foot;
        let rise = arm2.sqrt() - up;
        // (About the edge: its own turning, and its mass out on the arm.)
        let about = self.inv_mass / self.inv_inertia.max(1e-9) + arm2;
        (1.5 * (2.0 * GRAVITY * rise / about).sqrt()).clamp(0.004, 0.03)
    }

    /// Come to rest standing on its stump (as it stood, within a quarter
    /// of a right angle; not yet given up on, `MAX_AGE`): a cut tree
    /// doesn't stay so. Which way to push it over (-1, 1: the side its
    /// weight is on, or by its id), and how hard (`tip_spin`, harder the
    /// longer it has stood).
    pub(crate) fn stands(&self) -> Option<f32> {
        let (at, half) = self.hinge?;
        if self.rot[0] < 0.92 || self.age >= MAX_AGE || self.pos[1] < at.y as f32 {
            return None;
        }
        let lean = self.pos[0] - (at.x as f32 + 0.5);
        let side = if lean.abs() > 0.5 { lean.signum() } else if self.id % 2 == 0 { 1.0 } else { -1.0 };
        let hard = 1.0 + self.age as f32 / 120.0;
        Some(-side * (self.tip_spin(at.y as f32, (half - 5).max(1) as f32) * hard).min(0.05))
    }

    /// Not at rest any more (its age runs on).
    pub(crate) fn wake(&mut self) {
        self.still = 0;
    }

    /// Its mass (cells; leaves count less).
    /// Held up by something (a gravity well): it doesn't come to rest or
    /// time out into cells while it's held.
    pub fn hold(&mut self) {
        self.age = 0;
        self.still = 0;
    }

    /// It broke off a standing thing and pivots on its stump (a felled
    /// tree, a severed branch), rather than coming away loose (a log cut
    /// free, a boulder, an object knocked loose).
    pub fn felled(&self) -> bool {
        self.hinge.is_some()
    }

    pub fn mass(&self) -> f32 {
        1.0 / self.inv_mass.max(1e-6)
    }

    /// An impulse (mass × cells/tick) at world point `at`: moved and spun
    /// by its mass.
    pub fn impulse(&mut self, j: [f32; 2], at: [f32; 2]) {
        let r = [at[0] - self.pos[0], at[1] - self.pos[1]];
        self.apply(r, j);
        // (Kicked awake: it isn't at rest any more.)
        self.still = 0;
    }

    /// In a liquid: borne up and slowed (see `step`). How many of its
    /// points are under.
    fn float(&mut self, liquid: &impl Fn(CellPos) -> Option<f32>, g: f32) -> usize {
        let mut wet = 0;
        if !self.bulk.is_empty() {
            let share = self.mass() / self.bulk.len() as f32;
            for i in 0..self.bulk.len() {
                let p = self.world_of(self.bulk[i]);
                let Some(d) = liquid(floor_cell(p)) else { continue };
                wet += 1;
                let r = [p[0] - self.pos[0], p[1] - self.pos[1]];
                let v = self.velocity_at(p);
                let lift = GRAVITY * g * (d / self.density.max(1.0)).min(3.0);
                let drag = (DRAG + DRAG_FAST * len(v)).min(0.6);
                self.apply(r, [-v[0] * drag * share, (lift - v[1] * drag) * share]);
            }
        }
        wet
    }

    /// The hardest knock from the ground this substep (not its own stump:
    /// that bears it as it tips), with what landed round it: into `ev`, if
    /// it's the tick's hardest.
    fn knocked(&self, contacts: &[Contact], pushes: &[f32], ev: &mut BodyEvents) {
        if self.wood
            && self.limbs
            && let Some(i) = (0..contacts.len()).filter(|&i| contacts[i].front && pushes[i] > 0.0).max_by(|&a, &b| pushes[a].total_cmp(&pushes[b]))
        {
            let at = contacts[i].arm;
            let push: f32 = (0..contacts.len()).filter(|&k| contacts[k].front && len([contacts[k].arm[0] - at[0], contacts[k].arm[1] - at[1]]) <= KNOCK_NEAR).map(|k| pushes[k]).sum();
            if ev.knock.is_none_or(|(_, j)| push > j) {
                // (Back into its grid: the inverse turn.)
                let l = [self.rot[0] * at[0] + self.rot[1] * at[1], -self.rot[1] * at[0] + self.rot[0] * at[1]];
                ev.knock = Some(([(l[0] + self.com[0]).floor() as i32, (l[1] + self.com[1]).floor() as i32], push));
            }
        }
    }

    /// One tick. `solid` says what a world cell is to the body; `g`, how
    /// much gravity there is where it is (1: the ground's).
    /// `liquid`: how dense the liquid at a world cell is, if it's one.
    /// `others`: the other bodies in flight (none where this one is, in
    /// the list): it doesn't pass through those that are loose things as
    /// it is (`bumps`), and they knock each other about by their weight.
    pub(crate) fn step(&mut self, solid: &impl Fn(CellPos) -> Option<Surface>, liquid: &impl Fn(CellPos) -> Option<f32>, others: &mut [Option<Body>], g: f32) -> BodyEvents {
        let mut ev = BodyEvents::default();
        self.age += 1;
        // In a liquid: borne up by what it pushes aside (each point under,
        // its share of the body's weight, by the liquid's density against
        // its own: lighter, it rises and floats; heavier, it sinks slower),
        // and slowed. At each point: one end under, it's turned level.
        let wet = self.float(liquid, g);
        self.dry = if wet > 0 { 0 } else { self.dry.saturating_add(1) };
        let n = ((self.top_speed() + GRAVITY) / MAX_SUBSTEP_TRAVEL).ceil().clamp(1.0, MAX_SUBSTEPS as f32) as u32;
        let h = 1.0 / n as f32;
        let mut touched = false;
        let mut contacts: Vec<Contact> = Vec::new();
        // (Those near enough to touch this tick.)
        let reach = self.radius + self.top_speed() + GRAVITY + 2.0;
        let near: Vec<usize> = if self.bumps() {
            (0..others.len())
                .filter(|&i| others[i].as_ref().is_some_and(|o| o.bumps() && len([o.pos[0] - self.pos[0], o.pos[1] - self.pos[1]]) < reach + o.radius + o.top_speed()))
                .collect()
        } else {
            Vec::new()
        };
        for _ in 0..n {
            self.vel[1] -= GRAVITY * g * h;
            self.pos = [self.pos[0] + self.vel[0] * h, self.pos[1] + self.vel[1] * h];
            self.rot = turn(self.rot, self.omega * h);

            contacts.clear();
            let mut deepest = 0.0f32;
            let mut on_front = false;
            for &r in &self.hull {
                let p = self.world_of(r);
                let cell = floor_cell(p);
                if let Some(s) = solid(cell) {
                    let arm = [p[0] - self.pos[0], p[1] - self.pos[1]];
                    let n = surface_normal(solid, cell, self.velocity_at(p));
                    // How far inside the cell, measured from its open side.
                    let from_center = [p[0] - (cell.x as f32 + 0.5), p[1] - (cell.y as f32 + 0.5)];
                    deepest = deepest.max((0.5 - dot(from_center, n)).clamp(0.0, 1.0));
                    contacts.push(Contact { arm, n, other: None, front: s == Surface::Front });
                    on_front |= s == Surface::Front;
                    continue;
                }
                // Inside another body: out of it the way that's open
                // (towards what's not it, round the point).
                for &i in &near {
                    let Some(o) = others[i].as_ref() else { continue };
                    if o.sample(p).is_none() {
                        continue;
                    }
                    let inside = |c: CellPos| o.sample([c.x as f32 + 0.5, c.y as f32 + 0.5]).map(|_| Surface::Front);
                    let rel = self.velocity_at(p);
                    let vo = o.velocity_at(p);
                    let n = surface_normal(&inside, cell, [rel[0] - vo[0], rel[1] - vo[1]]);
                    let arm = [p[0] - self.pos[0], p[1] - self.pos[1]];
                    deepest = deepest.max(0.35);
                    contacts.push(Contact { arm, n, other: Some((i, [p[0] - o.pos[0], p[1] - o.pos[1]])), front: false });
                    on_front = true;
                    break;
                }
            }
            if !ev.shed && !self.foliage.is_empty() {
                ev.shed = self.foliage.iter().any(|&r| solid(floor_cell(self.world_of(r))) == Some(Surface::Front));
            }
            if contacts.is_empty() {
                continue;
            }
            touched = true;
            self.rests_on_front = on_front;
            let before = self.vel;
            let pushes = self.solve(&contacts, others);
            ev.impact = ev.impact.max(len([self.vel[0] - before[0], self.vel[1] - before[1]]));
            self.knocked(&contacts, &pushes, &mut ev);
            // Out of the ground, along the average normal.
            let mut push = [0.0f32; 2];
            for c in &contacts {
                push = [push[0] + c.n[0], push[1] + c.n[1]];
            }
            let l = len(push);
            if l > 1e-4 {
                let d = deepest * PUSH_OUT;
                self.pos = [self.pos[0] + push[0] / l * d, self.pos[1] + push[1] / l * d];
            }
        }
        // Clamp so a bad contact can never fling it across the world.
        let s = len(self.vel);
        if s > MAX_SPEED {
            self.vel = [self.vel[0] / s * MAX_SPEED, self.vel[1] / s * MAX_SPEED];
        }
        self.omega = self.omega.clamp(-MAX_SPIN, MAX_SPIN);

        // (Afloat, it's held as on ground: it comes to rest there.)
        self.airborne = if touched || wet > 0 { 0 } else { self.airborne + 1 };
        if !touched && wet > 0 {
            self.rests_on_front = true;
        }
        self.still = if self.airborne < 3 && self.top_speed() < REST_SPEED { self.still + 1 } else { 0 };
        // (Weightless, it drifts on till something stops it: no giving up
        // and settling where it is, in the middle of nothing.)
        ev.settled = self.still >= if self.log { LOG_REST_TICKS } else { REST_TICKS } || (self.age >= MAX_AGE && g >= WEIGHTLESS_G);
        ev
    }

    /// A loose thing in the playfield (a boulder, a chunk, an object
    /// knocked free): these don't pass through each other. A felled tree
    /// and its logs do (they fall behind things, and come apart in place).
    pub fn bumps(&self) -> bool {
        self.hinge.is_none() && !self.logging() && self.joint.is_none()
    }

    /// A limb still joined to what it grew from.
    pub fn jointed(&self) -> bool {
        self.joint.is_some()
    }

    /// How far a jointed limb has folded for good from how it grew
    /// (radians).
    pub fn folded(&self) -> Option<f32> {
        self.joint.map(|j| (j.rest - j.grew).abs())
    }

    /// Join it, a limb, to `parent` at its neck (`at`: world; both as they
    /// stood, unturned): stiff by its weight and how far out it hangs.
    pub(crate) fn join(&mut self, parent: &Body, at: [f32; 2], wide: u32) {
        let arm = len([self.pos[0] - at[0], self.pos[1] - at[1]]).max(2.0);
        let mass = self.mass();
        let w = wide.max(1) as f32;
        let own = mass * GRAVITY * arm;
        let stiff = own / BEND_SAG;
        let about = 1.0 / self.inv_inertia.max(1e-9) + mass * arm * arm;
        let rest = mass * GRAVITY * (self.pos[0] - at[0]) / stiff;
        self.joint = Some(Joint {
            parent: parent.id,
            at: [at[0] - parent.pos[0] + parent.com[0], at[1] - parent.pos[1] + parent.com[1]],
            own: [at[0] - self.pos[0] + self.com[0], at[1] - self.pos[1] + self.com[1]],
            stiff,
            damp: 2.0 * BEND_DAMP * (stiff * about).sqrt(),
            bears: (NECK_BEARS * w * w * w).max(BEARS_OWN * own),
            rest,
            grew: rest,
        });
    }

    /// Whether there's wood of it at (or right by) a point of its grid: a
    /// joint there still has something to hold.
    pub(crate) fn holds(&self, at: [f32; 2], mats: &MaterialTable) -> bool {
        let (cx, cy) = (at[0].floor() as i32, at[1].floor() as i32);
        (-2..=2).any(|dy| (-2..=2).any(|dx| self.local(cx + dx, cy + dy).is_some_and(|c| Self::collides(mats, c))))
    }

    /// Its joint: the body it's joined to (its id), and the neck in that
    /// body's grid and in its own.
    pub(crate) fn neck_of(&self) -> Option<(u32, [f32; 2], [f32; 2])> {
        self.joint.map(|j| (j.parent, j.at, j.own))
    }

    /// Its joint gives: a piece of its own from here, landing in the
    /// playfield.
    pub(crate) fn let_go(&mut self) {
        self.joint = None;
        self.rests_on_front = true;
    }

    /// Where its joint's neck is in the world, by its own reckoning.
    pub(crate) fn neck(&self) -> Option<[f32; 2]> {
        self.joint.map(|j| self.world_of([j.own[0] - self.com[0], j.own[1] - self.com[1]]))
    }

    /// One round of impulses at its contacts with the ground (`solve`,
    /// a round at a time: `step_group` takes turns with the joints).
    fn solve_once(&mut self, contacts: &[Contact], jn: &mut [f32], jt: &mut [f32]) {
        for (i, c) in contacts.iter().enumerate() {
            let (r, n) = (c.arm, c.n);
            let t = [-n[1], n[0]];
            for (dir, along) in [(n, true), (t, false)] {
                let v = [self.vel[0] - self.omega * r[1], self.vel[1] + self.omega * r[0]];
                let rd = cross(r, dir);
                let k = self.inv_mass + rd * rd * self.inv_inertia;
                let d = if along {
                    let new = (jn[i] - dot(v, dir) / k).max(0.0);
                    let d = new - jn[i];
                    jn[i] = new;
                    d
                } else {
                    let limit = FRICTION * jn[i];
                    let new = (jt[i] - dot(v, dir) / k).clamp(-limit, limit);
                    let d = new - jt[i];
                    jt[i] = new;
                    d
                };
                self.apply(r, [dir[0] * d, dir[1] * d]);
            }
        }
    }

    /// Sequential impulses: stop motion into the ground (and into other
    /// bodies: each takes the push by its own weight), with friction.
    fn solve(&mut self, contacts: &[Contact], others: &mut [Option<Body>]) -> Vec<f32> {
        let mut jn = vec![0.0f32; contacts.len()];
        let mut jt = vec![0.0f32; contacts.len()];
        for _ in 0..SOLVER_ITERATIONS {
            for (i, c) in contacts.iter().enumerate() {
                let (r, n) = (c.arm, c.n);
                let t = [-n[1], n[0]];
                for (dir, along) in [(n, true), (t, false)] {
                    let mut v = [self.vel[0] - self.omega * r[1], self.vel[1] + self.omega * r[0]];
                    let rd = cross(r, dir);
                    let mut k = self.inv_mass + rd * rd * self.inv_inertia;
                    if let Some((o, ro)) = c.other.and_then(|(j, ro)| others[j].as_ref().map(|o| (o, ro))) {
                        let vo = [o.vel[0] - o.omega * ro[1], o.vel[1] + o.omega * ro[0]];
                        v = [v[0] - vo[0], v[1] - vo[1]];
                        let rod = cross(ro, dir);
                        k += o.inv_mass + rod * rod * o.inv_inertia;
                    }
                    let d = if along {
                        let new = (jn[i] - dot(v, dir) / k).max(0.0);
                        let d = new - jn[i];
                        jn[i] = new;
                        d
                    } else {
                        let limit = FRICTION * jn[i];
                        let new = (jt[i] - dot(v, dir) / k).clamp(-limit, limit);
                        let d = new - jt[i];
                        jt[i] = new;
                        d
                    };
                    self.apply(r, [dir[0] * d, dir[1] * d]);
                    if let Some((o, ro)) = c.other.and_then(|(j, ro)| others[j].as_mut().map(|o| (o, ro))) {
                        o.apply(ro, [-dir[0] * d, -dir[1] * d]);
                    }
                }
            }
        }
        jn
    }

    #[inline]
    fn apply(&mut self, r: [f32; 2], j: [f32; 2]) {
        self.vel = [self.vel[0] + j[0] * self.inv_mass, self.vel[1] + j[1] * self.inv_mass];
        self.omega += cross(r, j) * self.inv_inertia;
    }
}

/// How far a limb is bent from how it grew (radians, counter-clockwise),
/// from the two orientations; past a right angle, just that it is.
fn bend(parent: [f32; 2], child: [f32; 2]) -> f32 {
    let (s, c) = (cross(parent, child), dot(parent, child));
    if c <= 0.0 {
        return 2.0 * s.signum();
    }
    let s2 = s * s;
    s * (1.0 + s2 / 6.0 + s2 * s2 * 3.0 / 40.0)
}

/// One round at a limb's joint: the pin (its neck stays on its parent's),
/// then the spring (`acc`: what it has pushed this substep, `h` of a tick).
fn joint_once(parent: &mut Body, child: &mut Body, h: f32, acc: &mut f32) {
    let Some(j) = child.joint else { return };
    let rp = rotate(parent.rot, [j.at[0] - parent.com[0], j.at[1] - parent.com[1]]);
    let rc = rotate(child.rot, [j.own[0] - child.com[0], j.own[1] - child.com[1]]);
    for dir in [[1.0f32, 0.0], [0.0, 1.0]] {
        let vc = [child.vel[0] - child.omega * rc[1], child.vel[1] + child.omega * rc[0]];
        let vp = [parent.vel[0] - parent.omega * rp[1], parent.vel[1] + parent.omega * rp[0]];
        let (cd, pd) = (cross(rc, dir), cross(rp, dir));
        let k = child.inv_mass + cd * cd * child.inv_inertia + parent.inv_mass + pd * pd * parent.inv_inertia;
        let d = -dot([vc[0] - vp[0], vc[1] - vp[1]], dir) / k;
        child.apply(rc, [dir[0] * d, dir[1] * d]);
        parent.apply(rp, [-dir[0] * d, -dir[1] * d]);
    }
    // (A soft constraint: stable however stiff.)
    let k = parent.inv_inertia + child.inv_inertia;
    let give = j.damp + h * j.stiff;
    let soft = 1.0 / (h * give);
    let d = -(child.omega - parent.omega + j.stiff * (bend(parent.rot, child.rot) - j.rest) / give + soft * *acc) / (k + soft);
    // (No more than it bears, for this long.)
    let most = j.bears * h;
    let d = (*acc + d).clamp(-most, most) - *acc;
    *acc += d;
    child.omega += d * child.inv_inertia;
    parent.omega -= d * parent.inv_inertia;
}

/// One tick of a tree falling in jointed pieces (`members`: a stem and the
/// limbs joined to it, and to each other; all of them, and no others).
/// As `Body::step` for each, but their contacts and joints are settled
/// together, so a limb that lands bears what's behind it: it bends, and
/// springs back or snaps. They pass through each other and through other
/// bodies, and come to rest together.
/// `surface`: what a world cell is to a body with that hinge.
/// Returns what happened to each, and whose joints snapped (where).
pub(crate) fn step_group(
    members: &mut [Body],
    surface: &impl Fn(CellPos, Option<(CellPos, i32)>) -> Option<Surface>,
    liquid: &impl Fn(CellPos) -> Option<f32>,
    g: f32,
) -> (Vec<BodyEvents>, Vec<(usize, [f32; 2])>) {
    let n = members.len();
    let parent: Vec<Option<usize>> = (0..n).map(|i| members[i].joint.and_then(|j| members.iter().position(|b| b.id == j.parent))).collect();
    // (Parents before their limbs.)
    let deep = |mut i: usize| {
        let mut d = 0;
        while let Some(p) = parent[i].filter(|_| d < 8) {
            i = p;
            d += 1;
        }
        d
    };
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| (deep(i), i));
    let mut evs: Vec<BodyEvents> = (0..n).map(|_| BodyEvents::default()).collect();
    let mut wet = vec![0usize; n];
    for (i, b) in members.iter_mut().enumerate() {
        b.age += 1;
        wet[i] = b.float(liquid, g);
        b.dry = if wet[i] > 0 { 0 } else { b.dry.saturating_add(1) };
    }
    let subs = members.iter().map(|b| ((b.top_speed() + GRAVITY) / MAX_SUBSTEP_TRAVEL).ceil().clamp(1.0, MAX_SUBSTEPS as f32) as u32).max().unwrap_or(1);
    let h = 1.0 / subs as f32;
    let mut touched = vec![false; n];
    let mut snapped: Vec<(usize, [f32; 2])> = Vec::new();
    let mut contacts: Vec<Vec<Contact>> = (0..n).map(|_| Vec::new()).collect();
    let mut jn: Vec<Vec<f32>> = vec![Vec::new(); n];
    let mut jt: Vec<Vec<f32>> = vec![Vec::new(); n];
    let two = |members: &mut [Body], a: usize, b: usize| -> (*mut Body, *mut Body) { (&mut members[a] as *mut Body, &mut members[b] as *mut Body) };
    for _ in 0..subs {
        let mut deepest = vec![0.0f32; n];
        for (i, b) in members.iter_mut().enumerate() {
            b.vel[1] -= GRAVITY * g * h;
            b.pos = [b.pos[0] + b.vel[0] * h, b.pos[1] + b.vel[1] * h];
            b.rot = turn(b.rot, b.omega * h);
            let hinge = b.hinge;
            let solid = |p: CellPos| surface(p, hinge);
            contacts[i].clear();
            let mut on_front = false;
            for &r in &b.hull {
                let p = b.world_of(r);
                let cell = floor_cell(p);
                let Some(s) = solid(cell) else { continue };
                let arm = [p[0] - b.pos[0], p[1] - b.pos[1]];
                let normal = surface_normal(&solid, cell, b.velocity_at(p));
                let from_center = [p[0] - (cell.x as f32 + 0.5), p[1] - (cell.y as f32 + 0.5)];
                deepest[i] = deepest[i].max((0.5 - dot(from_center, normal)).clamp(0.0, 1.0));
                contacts[i].push(Contact { arm, n: normal, other: None, front: s == Surface::Front });
                on_front |= s == Surface::Front;
            }
            if !evs[i].shed && !b.foliage.is_empty() {
                evs[i].shed = b.foliage.iter().any(|&r| solid(floor_cell(b.world_of(r))) == Some(Surface::Front));
            }
            if !contacts[i].is_empty() {
                touched[i] = true;
                b.rests_on_front = on_front;
            }
            jn[i].clear();
            jn[i].resize(contacts[i].len(), 0.0);
            jt[i].clear();
            jt[i].resize(contacts[i].len(), 0.0);
        }
        let before: Vec<[f32; 2]> = members.iter().map(|b| b.vel).collect();
        let mut sprung = vec![0.0f32; n];
        // (The joints, then the ground: the ground has the last word, so
        // nothing is left moving into it.)
        for _ in 0..GROUP_ITERATIONS {
            for i in 0..n {
                let Some(p) = parent[i].filter(|_| members[i].joint.is_some()) else { continue };
                let (a, b) = two(members, p, i);
                // SAFETY: a limb is never its own parent (`p != i`): two
                // different bodies of the slice.
                joint_once(unsafe { &mut *a }, unsafe { &mut *b }, h, &mut sprung[i]);
            }
            for i in 0..n {
                if !contacts[i].is_empty() {
                    members[i].solve_once(&contacts[i], &mut jn[i], &mut jt[i]);
                }
            }
        }
        for (i, b) in members.iter_mut().enumerate() {
            if contacts[i].is_empty() {
                continue;
            }
            evs[i].impact = evs[i].impact.max(len([b.vel[0] - before[i][0], b.vel[1] - before[i][1]]));
            b.knocked(&contacts[i], &jn[i], &mut evs[i]);
            let mut push = [0.0f32; 2];
            for c in &contacts[i] {
                push = [push[0] + c.n[0], push[1] + c.n[1]];
            }
            let l = len(push);
            if l > 1e-4 {
                let d = deepest[i] * PUSH_OUT;
                b.pos = [b.pos[0] + push[0] / l * d, b.pos[1] + push[1] / l * d];
            }
        }
        // The necks back together: each limb to where its parent has its
        // neck (out from the stem: `order`; the stem is where the ground
        // lets it be, the limbs go with it). And whatever is bent too far
        // gives.
        for &i in &order {
            let Some(p) = parent[i].filter(|_| members[i].joint.is_some()) else { continue };
            let j = members[i].joint.unwrap();
            let pp = members[p].world_of([j.at[0] - members[p].com[0], j.at[1] - members[p].com[1]]);
            let pc = members[i].neck().unwrap();
            members[i].pos = [members[i].pos[0] + pp[0] - pc[0], members[i].pos[1] + pp[1] - pc[1]];
        }
        for i in 0..n {
            let Some(p) = parent[i].filter(|_| members[i].joint.is_some()) else { continue };
            // (Bent past what it bears at, it has folded: that's how it
            // lies now.)
            let now = bend(members[p].rot, members[i].rot);
            let j = members[i].joint.as_mut().unwrap();
            let give = j.bears / j.stiff;
            if (now - j.rest).abs() > give {
                j.rest = now - give * (now - j.rest).signum();
            }
            if (j.rest - j.grew).abs() > FOLD_MOST || now.abs() >= 2.0 {
                let at = members[i].neck().unwrap();
                members[i].joint = None;
                snapped.push((i, at));
            }
        }
    }
    let mut calm = true;
    let mut down = false;
    for (i, b) in members.iter_mut().enumerate() {
        let s = len(b.vel);
        if s > MAX_SPEED {
            b.vel = [b.vel[0] / s * MAX_SPEED, b.vel[1] / s * MAX_SPEED];
        }
        b.omega = b.omega.clamp(-MAX_SPIN, MAX_SPIN);
        b.airborne = if touched[i] || wet[i] > 0 { 0 } else { b.airborne + 1 };
        if !touched[i] && wet[i] > 0 {
            b.rests_on_front = true;
        }
        calm &= b.top_speed() < GROUP_REST_SPEED;
        down |= b.airborne < 3;
    }
    // (At rest together: all of it still, some of it on something.)
    let old = members.iter().any(|b| b.age >= MAX_AGE) && g >= WEIGHTLESS_G;
    let mut settled = false;
    for b in members.iter_mut() {
        b.still = if calm && down { b.still + 1 } else { 0 };
        settled |= b.still >= REST_TICKS;
    }
    settled |= old;
    // (A cut tree come to rest square on its stump is pushed over.)
    if settled
        && let Some((i, spin)) = (0..n).find_map(|i| members[i].stands().map(|s| (i, s)))
    {
        members[i].omega = spin;
        members.iter_mut().for_each(|b| b.wake());
        settled = false;
    }
    if settled {
        // (All of it into one layer: the playfield if any of it lies on
        // that, as a tree in one piece would; else where its stem is.)
        let front = members.iter().any(|b| b.airborne < 3 && b.rests_on_front) || (0..n).find(|&i| parent[i].is_none()).is_none_or(|i| members[i].rests_on_front);
        members.iter_mut().for_each(|b| b.rests_on_front = front);
    }
    evs.iter_mut().for_each(|e| e.settled = settled);
    (evs, snapped)
}

/// Where a body touches: the point (from its centre of mass), the way out,
/// and the other body if that's what it touches (which, and the point
/// from its centre of mass).
struct Contact {
    arm: [f32; 2],
    n: [f32; 2],
    other: Option<(usize, [f32; 2])>,
    /// It's the playfield it touches (not its stump, nor another body).
    front: bool,
}

/// Outward normal of the solid around `cell`: towards the open cells nearby.
/// Buried deep (no open cell in reach), back the way it came.
fn surface_normal(solid: &impl Fn(CellPos) -> Option<Surface>, cell: CellPos, vel: [f32; 2]) -> [f32; 2] {
    let mut n = [0.0f32; 2];
    for dy in -2..=2 {
        for dx in -2..=2 {
            if (dx, dy) != (0, 0) && solid(cell.offset(dx, dy)).is_none() {
                n = [n[0] + dx as f32, n[1] + dy as f32];
            }
        }
    }
    let l = len(n);
    if l > 1e-4 {
        return [n[0] / l, n[1] / l];
    }
    let s = len(vel);
    if s > 1e-4 { [-vel[0] / s, -vel[1] / s] } else { [0.0, 1.0] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_matches_trig_and_stays_unit() {
        let mut rot = [1.0f32, 0.0];
        for _ in 0..1000 {
            rot = turn(rot, 0.01);
        }
        let (c, s) = (10.0f32.cos(), 10.0f32.sin());
        assert!((rot[0] - c).abs() < 1e-3 && (rot[1] - s).abs() < 1e-3, "{rot:?} vs ({c}, {s})");
        assert!((len(rot) - 1.0).abs() < 1e-5);
    }
}
