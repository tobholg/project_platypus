//! The coarse grid, a tile (one chunk) at a time, for one size of body.

use glam::{IVec2, Vec2};
use platypus_physics::Occupancy;
use rustc_hash::FxHashMap as HashMap;

use crate::NavWorld;
use crate::moves::{Kind, cost};
use crate::profile::Profile;

/// A tile's columns (64, each 65 sums from its bottom up) as a way of
/// digging sees them: the time to dig so far, and the cells it can't.
type DigCols = Box<[(f32, u16)]>;

/// Cells to a node, each way.
pub const NODE: i32 = 4;
/// Nodes to a tile, each way (`TILE` × `NODE` = 64 cells: a chunk).
pub const TILE: i32 = 16;
const TILE_CELLS: i32 = TILE * NODE;

/// A node, in node coordinates (cells / `NODE`).
pub type NodePos = IVec2;

/// The node a world point (cells) is in.
pub fn node_of(cell: Vec2) -> NodePos {
    (cell / NODE as f32).floor().as_ivec2()
}

/// The tile a node is in.
pub fn tile_of(n: NodePos) -> IVec2 {
    IVec2::new(n.x.div_euclid(TILE), n.y.div_euclid(TILE))
}

/// Where a body standing at the bottom of a node has its feet (the middle
/// of its bottom edge, in cells).
pub fn node_feet(n: NodePos) -> Vec2 {
    Vec2::new((n.x * NODE + NODE / 2) as f32, (n.y * NODE) as f32)
}

/// One tile, for one size of body: per node (row-major, 16 × 16), the
/// floor's height in it (cells up from its bottom; -1: nothing to stand
/// on), and bits per row: fits (the body free with its feet at the node's
/// bottom), wet (its middle in liquid), hold (a climber can hold on there),
/// wall (a wall climber can: a wall beside it, or the ground), web (it's in
/// a slung web: what's at home on one can hold on there), rock (what it
/// holds on to there is the ground, a wall beside it or the ceiling: not
/// only the wall behind).
#[derive(Clone)]
pub struct Tile {
    /// Each of its cells' clearance: open cells upward, up to the body's
    /// height (a jump's arc is checked against these, to the cell).
    open: Box<[u8]>,
    floor: [i8; (TILE * TILE) as usize],
    fits: [u16; TILE as usize],
    wet: [u16; TILE as usize],
    hold: [u16; TILE as usize],
    wall: [u16; TILE as usize],
    web: [u16; TILE as usize],
    rock: [u16; TILE as usize],
    /// Where a body there touches what hurts (`crate::harm`'s bits, a node
    /// each), if there's any of it here.
    harm: Option<Box<[u8; (TILE * TILE) as usize]>>,
}

impl Tile {
    /// Made from the world (the tile's cells, and a body's size round them).
    pub fn build(world: &impl NavWorld, tile: IVec2, w: i32, h: i32) -> Tile {
        let (x0, y0) = (tile.x * TILE_CELLS, tile.y * TILE_CELLS);
        // (A body centred on a cell overlaps `half` cells each way: an odd
        // width's edges fall in the middle of a cell.)
        let half = (w + 1) / 2;
        // Columns a body centred in any node here can cover, a cell beyond
        // for its sides; rows from the one under the tile to a body's height
        // over it.
        // (And a node's width beyond, where a climber reaches for a wall.)
        let (cx0, cx1) = (x0 + NODE / 2 - half - NODE, x0 + TILE_CELLS + w + NODE);
        let (ry0, ry1) = (y0 - 1, y0 + TILE_CELLS + h + NODE);
        let (cols, rows) = ((cx1 - cx0) as usize, (ry1 - ry0) as usize);
        // Open cells upward from each (capped at the body's height: all a
        // fit needs), and what stands under each.
        let mut up = vec![0u8; cols * rows];
        let mut solid = vec![false; cols * rows];
        let mut under = vec![false; cols * rows];
        let cap = h.clamp(1, 255) as u8;
        let mut column = vec![Occupancy::Empty; rows];
        let mut hurts: Vec<u8> = Vec::new();
        let mut harms = vec![0u8; rows];
        // Web, by every fourth column (a thread across it is met there): its
        // rows, a column after another.
        let mut webbed: Vec<bool> = Vec::new();
        for c in 0..cols {
            let x = cx0 + c as i32;
            world.column(x, ry0, &mut column);
            if world.harms(x, ry0, &mut harms) {
                hurts.resize(cols * rows, 0);
                hurts[c * rows..(c + 1) * rows].copy_from_slice(&harms);
            }
            if x.rem_euclid(NODE) == 1 {
                for r in 0..rows {
                    if column[r] == Occupancy::Empty && world.webbed(x, ry0 + r as i32) {
                        webbed.resize(cols * rows, false);
                        webbed[c * rows + r] = true;
                    }
                }
            }
            let mut above = cap;
            for r in (0..rows).rev() {
                let o = column[r];
                let i = c * rows + r;
                solid[i] = o == Occupancy::Solid;
                under[i] = matches!(o, Occupancy::Solid | Occupancy::Platform);
                up[i] = if solid[i] { 0 } else { above.saturating_add(1).min(cap) };
                above = up[i];
            }
        }
        let at = |x: i32, y: i32| ((x - cx0) as usize) * rows + (y - ry0) as usize;
        let fits = |xc: i32, y: i32| (xc - half..xc + half).all(|x| up[at(x, y)] >= cap);
        let stood_on = |xc: i32, y: i32| (xc - half..xc + half).any(|x| under[at(x, y - 1)]);
        let mut open = vec![0u8; (TILE_CELLS * TILE_CELLS) as usize].into_boxed_slice();
        for y in 0..TILE_CELLS {
            for x in 0..TILE_CELLS {
                open[(y * TILE_CELLS + x) as usize] = up[at(x0 + x, y0 + y)];
            }
        }
        let mut t = Tile { open, floor: [-1; (TILE * TILE) as usize], fits: [0; TILE as usize], wet: [0; TILE as usize], hold: [0; TILE as usize], wall: [0; TILE as usize], web: [0; TILE as usize], rock: [0; TILE as usize], harm: (!hurts.is_empty()).then(|| Box::new([0; (TILE * TILE) as usize])) };
        for ny in 0..TILE {
            for nx in 0..TILE {
                let xc = x0 + nx * NODE + NODE / 2;
                let yb = y0 + ny * NODE;
                let bit = 1u16 << nx;
                for oy in 0..NODE {
                    if fits(xc, yb + oy) && stood_on(xc, yb + oy) {
                        t.floor[(ny * TILE + nx) as usize] = oy as i8;
                        break;
                    }
                }
                // (As it's hurt: its box and the ring of cells round it, on
                // its feet if there's a floor.)
                if let Some(harm) = &mut t.harm {
                    let feet = yb + t.floor[(ny * TILE + nx) as usize].max(0) as i32;
                    harm[(ny * TILE + nx) as usize] = (xc - half - 1..=xc + half).flat_map(|x| (feet - 1..=feet + h).map(move |y| (x, y))).fold(0, |a, (x, y)| a | hurts[at(x, y)]);
                }
                if !fits(xc, yb) {
                    continue;
                }
                t.fits[ny as usize] |= bit;
                if world.occupancy(xc, yb + h / 2) == Occupancy::Liquid {
                    t.wet[ny as usize] |= bit;
                }
                // Something to hold on to, within a node's reach: a wall at
                // either side, the ceiling over it, the ground, or a wall
                // behind.
                // (Any row of it: a thin ledge's edge is something to hold.)
                let side = |x: i32| (yb..yb + h).any(|y| solid[at(x, y)]);
                let walled = (1..=NODE).any(|d| side(xc - half - d) || side(xc + half - 1 + d));
                let roof = (0..NODE).any(|d| (xc - half..xc + half).any(|x| solid[at(x, yb + h + d)]));
                if walled || roof || stood_on(xc, yb) {
                    t.rock[ny as usize] |= bit;
                    t.hold[ny as usize] |= bit;
                } else if world.backed(xc, yb + h / 2) {
                    t.hold[ny as usize] |= bit;
                }
                if !webbed.is_empty() && (xc - half..xc + half).filter(|x| x.rem_euclid(NODE) == 1).any(|x| (yb..yb + h).any(|y| webbed[at(x, y)])) {
                    t.web[ny as usize] |= bit;
                }
                if walled || stood_on(xc, yb) {
                    t.wall[ny as usize] |= bit;
                }
            }
        }
        t
    }

    fn bit(rows: &[u16; TILE as usize], l: IVec2) -> bool {
        rows[l.y as usize] & (1 << l.x) != 0
    }
}

/// Seconds a node costs one that's in what it would never go into.
const DREADFUL: f32 = 5.0;

/// A tile's nodes' moves, for one profile, with what each costs besides
/// its own time (digging) (none: not worked out yet).
type EdgeTile = Vec<Option<Box<[(u16, f32)]>>>;

/// Every tile made so far, by tile and body size: kept in one list, found
/// by an index (a search asks thousands of times a node; the view keeps the
/// last few at hand).
#[derive(Default)]
pub struct Nav {
    arena: Vec<Tile>,
    index: HashMap<(IVec2, (u16, u16)), u32>,
    free: Vec<u32>,
    /// Each node's moves that can be made from it, by profile and tile
    /// (worked out once; forgotten with the tiles round it).
    edges: HashMap<(u64, IVec2), EdgeTile>,
    /// A digger's time to clear its room at a node, by profile.
    dig: HashMap<(u64, NodePos, IVec2), Option<f32>>,
    /// A tile's cells as a way of digging sees them, by its key and the
    /// tile: each column's time to dig and what it can't, summed from the
    /// tile's bottom up (a room's cost is a subtraction a column).
    dig_cols: HashMap<(u64, IVec2), DigCols>,
    /// Tiles made (for readouts).
    pub built: u64,
}

impl Nav {
    /// A tile's cells changed: its tiles (every size) made again when next
    /// needed.
    pub fn forget(&mut self, tile: IVec2) {
        self.forget_all_of(&[tile]);
    }

    /// Several tiles' cells changed (in one pass over what's kept).
    pub fn forget_all_of(&mut self, tiles: &[IVec2]) {
        if tiles.is_empty() {
            return;
        }
        let gone: rustc_hash::FxHashSet<IVec2> = tiles.iter().copied().collect();
        let free = &mut self.free;
        self.index.retain(|k, i| {
            let keep = !gone.contains(&k.0);
            if !keep {
                free.push(*i);
            }
            keep
        });
        // (A move from a tile beside one may pass through it: a jump.)
        let near: rustc_hash::FxHashSet<IVec2> = gone.iter().flat_map(|t| (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| *t + IVec2::new(dx, dy)))).collect();
        self.edges.retain(|(_, t), _| !near.contains(t));
        self.dig.retain(|(_, n, _), _| !near.contains(&tile_of(*n)));
        self.dig_cols.retain(|(_, t), _| !gone.contains(t));
    }

    pub fn forget_all(&mut self) {
        self.arena.clear();
        self.index.clear();
        self.free.clear();
        self.edges.clear();
        self.dig.clear();
        self.dig_cols.clear();
    }

    /// How many tiles it holds (all sizes).
    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// The grid as one size of body sees it, over a world.
    pub fn view<'a, W: NavWorld>(&'a mut self, world: &'a W, size: (u16, u16)) -> View<'a, W> {
        View { nav: self, world, size, near: [(IVec2::MAX, 0); 4], next: 0 }
    }

    fn slot(&mut self, world: &impl NavWorld, t: IVec2, size: (u16, u16)) -> u32 {
        if let Some(&i) = self.index.get(&(t, size)) {
            return i;
        }
        let tile = Tile::build(world, t, size.0 as i32, size.1 as i32);
        self.built += 1;
        let i = match self.free.pop() {
            Some(i) => {
                self.arena[i as usize] = tile;
                i
            }
            None => {
                self.arena.push(tile);
                (self.arena.len() - 1) as u32
            }
        };
        self.index.insert((t, size), i);
        i
    }
}

/// The grid for one size of body (tiles made as they're asked for).
pub struct View<'a, W: NavWorld> {
    nav: &'a mut Nav,
    world: &'a W,
    pub size: (u16, u16),
    /// The last few tiles asked for, and which to replace next.
    near: [(IVec2, u32); 4],
    next: usize,
}

impl<W: NavWorld> View<'_, W> {
    /// Whether the body fits with its feet's middle at this cell (to the
    /// cell: a jump's arc).
    pub fn fits_cell(&mut self, x: i32, y: i32) -> bool {
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let cap = h.clamp(1, 255) as u8;
        let half = (w + 1) / 2;
        // (A tile at a time: its row's clearances, straight through.)
        let (mut cx, end) = (x - half, x + half);
        while cx < end {
            let tx = cx.div_euclid(TILE_CELLS);
            let stop = ((tx + 1) * TILE_CELLS).min(end);
            let n = IVec2::new(cx.div_euclid(NODE), y.div_euclid(NODE));
            let ok = self.with(n, |t, _| {
                let row = (y.rem_euclid(TILE_CELLS) * TILE_CELLS) as usize;
                let (a, b) = (cx.rem_euclid(TILE_CELLS) as usize, (stop - tx * TILE_CELLS) as usize);
                t.open[row + a..row + b].iter().all(|&o| o >= cap)
            });
            if !ok {
                return false;
            }
            cx = stop;
        }
        true
    }

    #[inline]
    fn with<T>(&mut self, n: NodePos, f: impl FnOnce(&Tile, IVec2) -> T) -> T {
        let t = tile_of(n);
        let local = n - t * TILE;
        let i = match self.near.iter().find(|(p, _)| *p == t) {
            Some(&(_, i)) => i,
            None => {
                let i = self.nav.slot(self.world, t, self.size);
                self.near[self.next] = (t, i);
                self.next = (self.next + 1) % self.near.len();
                i
            }
        };
        f(&self.nav.arena[i as usize], local)
    }

    /// Whether a body walking along the ground (its feet at `y`) from one
    /// cell to another has something under it all the way: two nodes may
    /// each stand, half a cell over either rim of a gap a little wider than
    /// the body, and the body fall in between them (canon42's 13-wide orc
    /// into the course's 14-wide pit). Checked where its edges fall on
    /// cells' edges, the fewest cells under it.
    pub fn ground_along(&self, x0: i32, x1: i32, y: i32) -> bool {
        let w = self.size.0 as i32;
        let under = |x: i32| matches!(self.world.occupancy(x, y - 1), Occupancy::Solid | Occupancy::Platform);
        let (a, b) = (x0.min(x1), x0.max(x1));
        (a - w / 2..=b - w / 2).all(|s| (s..s + w).any(under))
    }

    /// Where a body can stand in this node: the floor's height (cells).
    #[inline]
    pub fn stand(&mut self, n: NodePos) -> Option<i32> {
        self.with(n, |t, l| {
            let f = t.floor[(l.y * TILE + l.x) as usize];
            (f >= 0).then_some(n.y * NODE + f as i32)
        })
    }

    #[inline]
    pub fn fits(&mut self, n: NodePos) -> bool {
        self.with(n, |t, l| Tile::bit(&t.fits, l))
    }

    #[inline]
    pub fn wet(&mut self, n: NodePos) -> bool {
        self.with(n, |t, l| Tile::bit(&t.wet, l))
    }

    #[inline]
    pub fn hold(&mut self, n: NodePos) -> bool {
        self.with(n, |t, l| Tile::bit(&t.hold, l))
    }

    /// Real rock to hold there: ground, a wall beside it, a ceiling.
    #[inline]
    pub fn rock(&mut self, n: NodePos) -> bool {
        self.with(n, |t, l| Tile::bit(&t.rock, l))
    }

    /// What a body at a node touches that hurts it (`crate::harm`).
    #[inline]
    pub fn harm(&mut self, n: NodePos) -> u8 {
        self.with(n, |t, l| t.harm.as_ref().map_or(0, |h| h[(l.y * TILE + l.x) as usize]))
    }

    /// How a body that moves as `p` minds being at a node (`Dread`).
    #[inline]
    pub fn dread(&mut self, p: &Profile, n: NodePos) -> f32 {
        crate::dreaded(&p.dread, self.harm(n))
    }

    /// Whether a body that moves as `p` holds on at a node: a climber
    /// anywhere it can (`hold`), a wall climber only by a wall or the
    /// ground (`wall`), one at home on webs by one of those too.
    pub fn holds(&mut self, p: &crate::Profile, n: NodePos) -> bool {
        p.climb && if p.walls { self.with(n, |t, l| Tile::bit(&t.wall, l)) } else { self.hold(n) || p.webs && self.with(n, |t, l| Tile::bit(&t.web, l)) }
    }

    /// A solid cell's hardness and whether acid can't eat it (a digger's
    /// cost), from the world itself.
    pub fn world_cell(&self, x: i32, y: i32) -> Option<(u8, bool)> {
        self.world.solid_cell(x, y)
    }

    /// Seconds for a digger to clear its body's room at a node, coming
    /// from `from` (what's in its room there it's cleared already: a
    /// tunnel goes on a slice at a time) (None: something there it can't
    /// dig), worked out once and kept.
    pub fn dig_secs(&mut self, p: &Profile, n: NodePos, from: NodePos) -> Option<f32> {
        let dig = p.dig?;
        if let Some(c) = self.nav.dig.get(&(p.key, n, from - n)) {
            return *c;
        }
        let (w, h) = (p.size.0 as i32, p.size.1 as i32);
        let half = (w + 1) / 2;
        let (xc, yb) = (n.x * NODE + NODE / 2, n.y * NODE);
        let (fx, fy) = (from.x * NODE + NODE / 2, from.y * NODE);
        // Each column of its room, less what's cleared of it already (its
        // room at `from`).
        let (lo, hi) = (yb.max(fy), (yb + h).min(fy + h));
        let (mut secs, mut blocked) = (0.0, 0);
        for x in xc - half..xc + half {
            let (s, b) = self.dig_span(&dig, x, yb, yb + h);
            secs += s;
            blocked += b;
            if (fx - half..fx + half).contains(&x) && lo < hi {
                let (s, b) = self.dig_span(&dig, x, lo, hi);
                secs -= s;
                blocked -= b;
            }
        }
        let secs = (blocked <= 0).then_some(secs.max(0.0));
        self.nav.dig.insert((p.key, n, from - n), secs);
        secs
    }

    /// A column's time to dig from `y0` up to `y1` (cells), and how many
    /// cells of it it can't.
    fn dig_span(&mut self, dig: &crate::profile::Digging, x: i32, y0: i32, y1: i32) -> (f32, i32) {
        let key = dig.key();
        let (mut secs, mut blocked, mut y) = (0.0, 0, y0);
        while y < y1 {
            let t = IVec2::new(x.div_euclid(TILE_CELLS), y.div_euclid(TILE_CELLS));
            let top = ((t.y + 1) * TILE_CELLS).min(y1);
            let cols = self.nav.dig_cols.entry((key, t)).or_insert_with(|| {
                let mut out = vec![(0.0, 0u16); (TILE_CELLS * (TILE_CELLS + 1)) as usize];
                let mut column = vec![None; TILE_CELLS as usize];
                for cx in 0..TILE_CELLS {
                    self.world.solid_column(t.x * TILE_CELLS + cx, t.y * TILE_CELLS, &mut column);
                    let row = (cx * (TILE_CELLS + 1)) as usize;
                    for (i, c) in column.iter().enumerate() {
                        let (s, b) = out[row + i];
                        out[row + i + 1] = match c {
                            Some((hard, inert)) => match dig.secs(*hard, *inert) {
                                Some(d) => (s + d, b),
                                None => (s, b + 1),
                            },
                            None => (s, b),
                        };
                    }
                }
                out.into()
            });
            let row = (x.rem_euclid(TILE_CELLS) * (TILE_CELLS + 1)) as usize;
            let (a, b) = ((y - t.y * TILE_CELLS) as usize, (top - t.y * TILE_CELLS) as usize);
            secs += cols[row + b].0 - cols[row + a].0;
            blocked += cols[row + b].1 as i32 - cols[row + a].1 as i32;
            y = top;
        }
        (secs, blocked)
    }

    /// The moves a profile can make from a node (indices into its
    /// `moves`, and what each costs besides its time), worked out the first
    /// time and kept.
    pub fn edges(&mut self, p: &Profile, n: NodePos) -> Box<[(u16, f32)]> {
        self.with_edges(p, n, |e| e.into())
    }

    /// What a move (by its index) from a node costs besides its time, if a
    /// profile can make it.
    pub fn can(&mut self, p: &Profile, n: NodePos, m: u16) -> Option<f32> {
        self.with_edges(p, n, |e| e.iter().find(|(i, _)| *i == m).map(|(_, c)| *c))
    }

    fn with_edges<T>(&mut self, p: &Profile, n: NodePos, f: impl FnOnce(&[(u16, f32)]) -> T) -> T {
        let t = tile_of(n);
        let l = n - t * TILE;
        let i = (l.y * TILE + l.x) as usize;
        if let Some(Some(e)) = self.nav.edges.get(&(p.key, t)).map(|v| &v[i]) {
            return f(e);
        }
        // (What it can be doing here rules most moves out at once: none
        // but digging from inside the ground, no jump from the air.)
        let (stands, holds, fits) = (self.stand(n).is_some(), self.holds(p, n), self.fits(n));
        let may = |m: &crate::moves::Move| match m.kind {
            Kind::Walk | Kind::Drop => stands,
            // (Jumps all at once, below.)
            Kind::Jump(_) => false,
            Kind::Climb => stands || holds,
            Kind::Fly | Kind::Swim => fits,
            Kind::Dig => true,
        };
        let mut e: Vec<(u16, f32)> = p.moves.iter().enumerate().filter(|(_, m)| may(m)).filter_map(|(k, m)| cost(self, p, n, m).map(|c| (k as u16, c))).collect();
        if stands || holds {
            crate::moves::jumps(self, p, n, &mut e);
        }
        // (Into what hurts it: dearer, by how it minds; into what it won't
        // go in, not at all, unless it's in it already: then out, by the
        // shortest way.)
        if p.dread != [0.0; 3] {
            let inside = self.dread(p, n).is_infinite();
            e.retain_mut(|(k, c)| {
                let d = self.dread(p, n + p.moves[*k as usize].d);
                *c += if d.is_infinite() { DREADFUL } else { d };
                d.is_finite() || inside
            });
        }
        // (Out onto a bare wall behind: dearer, to one that would rather
        // have rock under its hands.)
        if p.bare > 0.0 {
            for (k, c) in &mut e {
                let m = &p.moves[*k as usize];
                if matches!(m.kind, Kind::Climb | Kind::Jump(_)) && !self.rock(n + m.d) && self.stand(n + m.d).is_none() {
                    *c += p.bare * m.secs;
                }
            }
        }
        let e: Box<[(u16, f32)]> = e.into();
        let out = f(&e);
        self.nav.edges.entry((p.key, t)).or_insert_with(|| vec![None; (TILE * TILE) as usize])[i] = Some(e);
        out
    }
}
