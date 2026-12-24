//! Fulgora's cliffs as a REAL surface queues them, for the entity apply step
//! (`super::fulgora`).
//!
//! Vulcanus's recipe (`super::vulcanus_cliffs`) with Fulgora's own fields and
//! band settings. One thing is simpler: no Fulgora tile blocks a cliff.
//! `cliff-fulgora`'s collision mask is the only cliff mask without
//! `water_tile`, so its cliffs stand in the oil ocean's edge.

use crate::cliffs::connections::ApplyCollision;
use crate::cliffs::fulgora_fields::{
    FulgoraCliffFields, FULGORA_CLIFF_ELEVATION_0, FULGORA_CLIFF_ELEVATION_INTERVAL,
    FULGORA_CLIFF_SMOOTHING,
};
use crate::cliffs::placement::{CliffBands, CliffPlacement};
use crate::cliffs::standing::{queue_cliffs, QueuedCliff};
use crate::expressions::fulgora_stack::FulgoraStack;
use core::cell::RefCell;

/// The `fulgora_cliff` control. Neutral is 1 for both.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FulgoraCliffControls {
    /// `control:fulgora_cliff:frequency`: divides the elevation interval.
    pub frequency: f64,
    /// `control:fulgora_cliff:size`, the continuity: multiplies the cliff
    /// richness, and 0 turns cliffs off.
    pub continuity: f64,
}

struct NothingBlocks;

impl ApplyCollision for NothingBlocks {
    fn collides(&self, _: u8, _: f64, _: f64) -> bool {
        false
    }
}

/// The cliffs map generation queues whose cell is in chunks `cx` by `cy`
/// (inclusive).
#[must_use]
pub fn fulgora_cliffs(
    stack: &RefCell<FulgoraStack>,
    controls: FulgoraCliffControls,
    chunks: ((i64, i64), (i64, i64)),
) -> Vec<QueuedCliff> {
    if controls.continuity <= 0.0 || controls.frequency <= 0.0 {
        return Vec::new();
    }
    let fields = FulgoraCliffFields::new(stack, controls.continuity);
    let placement = CliffPlacement::new(
        &fields,
        CliffBands {
            elevation0: FULGORA_CLIFF_ELEVATION_0,
            interval: FULGORA_CLIFF_ELEVATION_INTERVAL / controls.frequency,
            smoothing: FULGORA_CLIFF_SMOOTHING,
            ..CliffBands::default()
        },
    );
    queue_cliffs(&placement, &NothingBlocks, chunks)
}
