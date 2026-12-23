//! The Map ride page: the map with its scale in the lower right corner, over
//! speed, power and the way left. The road is coloured where it climbs.
//! Holding MOVE stops following the course.
use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons, Go};
use crate::compose::kit::rule;
use crate::compose::kit::strip::Strip;
use crate::compose::node::{Flags, Node, Size, When};
use crate::compose::registry::{MAP, SPACE, STRIP, TOP_LINE};
use crate::compose::tiles::map::OnMap;
use device_api::input::Role;

pub const BUILTIN: &Builtin = &Builtin {
    tree: || tree(),
    buttons: Buttons {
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
    },
};

const RADAR_UNITS: u8 = crate::screens::ride::RADAR_WIDTH as u8;

pub fn tree() -> Nodes {
    let grow = Size::grow(1);
    let radar = When::new(Flags::RADAR, Flags::NONE);
    [
        Node::col(3, grow),
        Node::leaf(TOP_LINE, 0, Size::CONTENT),
        rule(),
        Node::row(2, grow),
        Node::leaf(SPACE, 0, Size::units(RADAR_UNITS)).when(radar),
        Node::col(2, grow),
        Node::leaf(MAP, OnMap::Scale as u8, grow),
        Node::leaf(STRIP, Strip::Map as u8, Size::CONTENT),
    ]
    .into_iter()
    .collect()
}
