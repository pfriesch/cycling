//! Ids 36–39: the sheet's entries that open a page: rides and settings.
use crate::compose::tile::{Component, Erased};
use crate::compose::tiles::sheet;

pub const SHEET_HISTORY: u8 = 36;
pub const SHEET_PAGES: u8 = 37;

pub(super) static TILES: &[&dyn Component] =
    &[&Erased::<sheet::History>::NEW, &Erased::<sheet::Pages>::NEW];
