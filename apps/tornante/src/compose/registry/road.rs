//! Ids 33–35: the climb page's road tiles.
use crate::compose::kit::profile;
use crate::compose::tile::{Component, Erased};

pub const ROAD_PROFILE: u8 = 33;

pub(super) static TILES: &[&dyn Component] = &[&Erased::<profile::Profile>::NEW];
