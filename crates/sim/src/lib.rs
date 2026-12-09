//! The Platypus cell world: every material is a simulated cell.
//!
//! No Bevy in here. See SPEC.md §3.

pub mod bodies;
pub mod cell;
pub mod chunk;
pub mod climate;
pub mod coords;
pub mod edit;
pub mod hazard;
pub mod look;
pub mod material;
pub mod particles;
pub mod rng;
mod rules;
mod step;
pub mod store;
pub mod weather;
mod world;

pub use bodies::Body;
pub use cell::Cell;
pub use chunk::Chunk;
pub use climate::Climate;
pub use coords::{CHUNK, CHUNK_AREA, CellPos, ChunkPos, Rect};
pub use edit::{BLOCK, EditReport, WorldEdit, block_cells, block_of};
pub use hazard::Exposure;
pub use material::{Kind, Loot, MaterialId, MaterialTable, Nuggets, Optics};
pub use particles::{Landing, Particle};
pub use step::{PHASES, StepStats, Strike, Zap};
pub use weather::Weather;
pub use world::{Behind, LEAF_REACH, Logged, World};
