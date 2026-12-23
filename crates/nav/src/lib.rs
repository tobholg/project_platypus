//! Finding the way (DESIGN §14.4): one planner for every creature, its
//! abilities as data. No Bevy; the game hands it the world (`NavWorld`) and
//! each creature's `Profile`.
//!
//! - **The grid** (`tile.rs`): a node is `NODE` × `NODE` cells, a tile 16 ×
//!   16 nodes (one 64-cell chunk). For a body's size, a tile says of each
//!   node where it can stand (the floor's height in it, to the cell), where
//!   it fits in the open, where it's in liquid, where a climber can hold on;
//!   all from one pass of column clearances, through the same occupancy the
//!   bodies collide with. Tiles are made when a search first needs them and
//!   forgotten when their chunk's cells change (`Nav::forget`).
//! - **Moves** (`profile.rs`, `moves.rs`): what a body can do from a node, as
//!   offsets with a cost in seconds: walk (and step up), drop (no further
//!   than is safe), jump (arcs recorded once per profile by running the real
//!   physics with the creature's own movement), climb, fly, swim.
//! - **Searches** (`search.rs`): A* from a creature toward a goal, with a
//!   budget of nodes (out of it: the way toward the nearest it got), that
//!   can be put down at a deadline and taken up next tick (`Search`); and a
//!   map spreading out from a target (`Field`) that every creature of a
//!   profile chasing it walks downhill on (fifty orcs cost one search).

pub mod moves;
pub mod profile;
pub mod search;
pub mod tile;
pub mod world;

pub use moves::{Kind, Move};
pub use profile::{Digging, Jump, Profile};
pub use search::{Dear, Field, Path, Search, field, find, find_until};
pub use tile::{NODE, Nav, NodePos, TILE, View, node_feet, node_of, tile_of};

use platypus_physics::Grid;

/// What hurts a body that touches it, and how much each kind of body minds
/// (`Dread`).
pub mod harm {
    /// Lava, molten metal.
    pub const MOLTEN: u8 = 1;
    /// Flames, what's burning.
    pub const FIRE: u8 = 2;
    /// Acid, spikes, foul air.
    pub const ACID: u8 = 4;
}

/// How a body minds each (`harm`, in its bits' order): seconds a node in
/// it is worth going round (0: it doesn't care; infinite: it won't go in,
/// and once in, wants out).
pub type Dread = [f32; 3];

/// What a dread makes of what's touched.
#[inline]
pub fn dreaded(dread: &Dread, harm: u8) -> f32 {
    if harm == 0 {
        return 0.0;
    }
    (0..3).filter(|b| harm & (1 << b) != 0).map(|b| dread[b]).sum()
}

/// The world as the planner sees it: the cells' occupancy as bodies see it
/// (`Grid`), and what climbers and diggers need besides.
pub trait NavWorld: Grid {
    /// A wall behind this cell to climb on (a cave's, a built wall, a trunk).
    fn backed(&self, _x: i32, _y: i32) -> bool {
        false
    }

    /// Web at this cell, for what's at home on it to climb.
    fn webbed(&self, _x: i32, _y: i32) -> bool {
        false
    }

    /// A solid cell's hardness and whether nothing eats it (acid), for a
    /// digger; None: open (air, liquid, a plant: nothing to dig).
    fn solid_cell(&self, x: i32, y: i32) -> Option<(u8, bool)> {
        (self.occupancy(x, y) == platypus_physics::Occupancy::Solid).then_some((255, true))
    }

    /// What a cell does to a body touching it (`harm::MOLTEN`, `FIRE`,
    /// `ACID`, together).
    fn harm(&self, _x: i32, _y: i32) -> u8 {
        0
    }

    /// A column's `harm`s from `y0` up, into `out`; whether there are any.
    fn harms(&self, x: i32, y0: i32, out: &mut [u8]) -> bool {
        let mut any = 0;
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.harm(x, y0 + i as i32);
            any |= *o;
        }
        any != 0
    }

    /// A column's solid cells from `y0` up (`solid_cell` each), into
    /// `out` (a world reads it a chunk at a time).
    fn solid_column(&self, x: i32, y0: i32, out: &mut [Option<(u8, bool)>]) {
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.solid_cell(x, y0 + i as i32);
        }
    }

    /// A column's occupancy from `y0` up, into `out` (a world reads it a
    /// chunk at a time: a tile is made from columns).
    fn column(&self, x: i32, y0: i32, out: &mut [platypus_physics::Occupancy]) {
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.occupancy(x, y0 + i as i32);
        }
    }
}
