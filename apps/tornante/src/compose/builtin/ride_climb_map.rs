//! The Climb map ride page, near or on a climb of the course followed: the
//! road on the map in its steepness, the climb's profile, what is left of
//! it in a strip filled with the grade's steepness, and power and heart
//! rate. The one page that holds two large drawings.
use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons, Go};
use crate::compose::kit::field::Field;
use crate::compose::kit::strip::Strip;
use crate::compose::kit::{field, rule};
use crate::compose::node::{Flags, Node, Size, When};
use crate::compose::registry::{MAP, ROAD_PROFILE, SPACE, STRIP, TOP_LINE};
use crate::compose::tiles::map::OnMap;
use device_api::input::Role;

pub const BUILTIN: &Builtin = &Builtin {
    tree: || tree(),
    buttons: BUTTONS,
};

/// The page over the glance strip, which shows power and heart rate in
/// place of the last row.
pub const OVER_STRIP: &Builtin = &Builtin {
    tree: || {
        let mut nodes = tree();
        nodes.truncate(nodes.len() - 4);
        nodes[COLUMN] = Node::col(3, Size::grow(1));
        nodes
    },
    buttons: BUTTONS,
};

/// The column of the map, the profile and the readings.
const COLUMN: usize = 5;

const BUTTONS: Buttons = Buttons {
    act: Some(Button {
        action: Action::Ride(Role::Act),
        cue: None,
    }),
    back: Some(Button {
        action: Action::Ride(Role::Back),
        cue: None,
    }),
    move_: Some(Button {
        action: Action::Go(Go::Next),
        cue: None,
    }),
    held: Some(Action::CourseOff),
};

const RADAR_UNITS: u8 = crate::screens::ride::RADAR_WIDTH as u8;

/// The map's height; the profile takes what the rest leaves.
const MAP_UNITS: u8 = 120;

pub fn tree() -> Nodes {
    let grow = Size::grow(1);
    let radar = When::new(Flags::RADAR, Flags::NONE);
    [
        Node::col(3, grow),
        Node::leaf(TOP_LINE, 0, Size::CONTENT),
        rule(),
        Node::row(2, grow),
        Node::leaf(SPACE, 0, Size::units(RADAR_UNITS)).when(radar),
        Node::col(4, grow),
        Node::leaf(MAP, OnMap::Climb as u8, Size::units(MAP_UNITS)),
        Node::leaf(ROAD_PROFILE, 0, grow),
        Node::leaf(STRIP, Strip::ClimbMap as u8, Size::CONTENT),
        Node::row(3, Size::CONTENT),
        field(Field::MapPwr),
        rule(),
        field(Field::MapHeart),
    ]
    .into_iter()
    .collect()
}
