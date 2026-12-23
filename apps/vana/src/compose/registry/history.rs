//! Ids 36–39: the sheet's entries under its first ones: rides, settings,
//! the bell and navigation by ear.
use crate::compose::tile::{Component, Erased};
use crate::compose::tiles::sheet;

pub const SHEET_HISTORY: u8 = 36;
pub const SHEET_SETTINGS: u8 = 37;
pub const SHEET_BELLS: u8 = 38;
pub const SHEET_AUDIO_NAV: u8 = 39;

pub(super) static TILES: &[&dyn Component] = &[
    &Erased::<sheet::History>::NEW,
    &Erased::<sheet::Settings>::NEW,
    &Erased::<sheet::Bells>::NEW,
    &Erased::<sheet::AudioNav>::NEW,
];
