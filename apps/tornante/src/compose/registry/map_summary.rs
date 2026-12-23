//! Ids 40–47: the map, the course it follows, and the way to another.
use crate::compose::tile::{Component, Erased};
use crate::compose::tiles::{home, map, sheet};

pub const MAP: u8 = 40;
pub const COURSE: u8 = 41;
/// The sheet's way to the routes.
pub const SHEET_ROUTES: u8 = 42;

pub(super) static TILES: &[&dyn Component] = &[
    &Erased::<map::Map>::NEW,
    &Erased::<home::CourseRow>::NEW,
    &Erased::<sheet::Routes>::NEW,
];
