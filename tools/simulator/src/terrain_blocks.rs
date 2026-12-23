//! The look-ahead blocks sessions run on. Tornante holds its block as `&'static
//! mut`, as on the device, so each block is leaked once and then handed from
//! one session or boot to the next instead of leaking one per boot.
use std::sync::{Mutex, PoisonError};
use tornante::app::{MAP_ARENA_BYTES, MapCache, PlanWork, TERRAIN_ARENA_BYTES, Terrain};

/// Blocks of ended sessions.
static BLOCKS: Mutex<Vec<&'static mut Terrain>> = Mutex::new(Vec::new());

/// A look-ahead block as new: a reused one, reset, or a fresh one.
pub fn take() -> &'static mut Terrain {
    let reused = BLOCKS.lock().unwrap_or_else(PoisonError::into_inner).pop();
    if let Some(terrain) = reused {
        terrain.reset();
        return terrain;
    }
    let arena = Vec::leak(vec![0u8; TERRAIN_ARENA_BYTES]);
    let map_arena = Vec::leak(vec![0u8; MAP_ARENA_BYTES]);
    let map = Box::leak(Box::new(MapCache::new(map_arena)));
    let plans = Box::leak(Box::new(PlanWork::empty()));
    Box::leak(Box::new(Terrain::new(arena, Some(map), Some(plans))))
}

/// Keep an ended session's block for the next one.
pub fn give_back(terrain: &'static mut Terrain) {
    BLOCKS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(terrain);
}
