//! The game's per-tile entity PLACEMENT roll, ported from
//! `src/noise/placement/`.
//!
//! Distinct from every other module in this crate: nothing here evaluates a
//! noise expression. This is the layer above them - the taus88 stream
//! `EntityMapGenerationTask::generateEntities` runs per chunk, and the two
//! arbitration gates it applies around the roll.
//!
//! `docs/noise/placement-roll-NOTES.md` carries the disassembly this was
//! recovered from.

pub mod aquilo;
pub mod aquilo_well_tiles;
pub mod fulgora;
pub mod fulgora_cliffs;
pub mod generate;
pub mod gleba;
pub mod gleba_cliffs;
pub mod gleba_towers;
pub mod nauvis;
pub mod nauvis_cliffs;
pub mod roll;
pub mod vulcanus;
pub mod vulcanus_cliffs;

#[cfg(test)]
mod real_surface_counts;
#[cfg(test)]
mod vulcanus_tile_gates;
