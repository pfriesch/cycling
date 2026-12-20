//! Ids 36–39: the sheet's ride-history entry.
use crate::compose::tile::{Component, Erased};
use crate::compose::tiles::sheet;

pub const SHEET_HISTORY: u8 = 36;

pub(super) static TILES: &[&dyn Component] = &[&Erased::<sheet::History>::NEW];
