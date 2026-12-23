//! Ids 40–47: the map, and the course it follows.
use crate::compose::tile::{Component, Erased};
use crate::compose::tiles::{home, map};

pub const MAP: u8 = 40;
pub const COURSE: u8 = 41;

pub(super) static TILES: &[&dyn Component] =
    &[&Erased::<map::Map>::NEW, &Erased::<home::CourseRow>::NEW];
