//! Ids 33–35: the road tiles of the climb page and the segment's.
use crate::compose::kit::{profile, route, segment};
use crate::compose::tile::{Component, Erased};

pub const ROAD_PROFILE: u8 = 33;
pub const SEGMENT: u8 = 34;
pub const ROUTE: u8 = 35;

pub(super) static TILES: &[&dyn Component] = &[
    &Erased::<profile::Profile>::NEW,
    &Erased::<segment::SegmentTile>::NEW,
    &Erased::<route::RouteTile>::NEW,
];
