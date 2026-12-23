//! Ids 24–32: what a ride page is made of besides its fields, and the page
//! settings.
use crate::compose::kit::{laps, lead, strip};
use crate::compose::tile::{Component, Erased};
use crate::compose::tiles::setup;

pub const LEAD: u8 = 24;
pub const STRIP: u8 = 25;
pub const LAPS: u8 = 26;
pub const SETUP_TITLE: u8 = 27;
pub const SETUP_ROW: u8 = 28;
pub const EDIT_FIELD: u8 = 29;
pub const EDIT_LEAD: u8 = 30;

pub(super) static TILES: &[&dyn Component] = &[
    &Erased::<lead::LeadTile>::NEW,
    &Erased::<strip::StripTile>::NEW,
    &Erased::<laps::Laps>::NEW,
    &Erased::<setup::SetupTitle>::NEW,
    &Erased::<setup::SetupRow>::NEW,
    &Erased::<setup::EditField>::NEW,
    &Erased::<setup::EditLead>::NEW,
];
