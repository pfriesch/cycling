//! The Map ride page: the map with its scale in the lower right corner, over
//! power and heart rate in their zones' colours, then speed and the way left.
//! The road is coloured where it climbs.
//! Holding MOVE stops following the course.
use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons, Go};
use crate::compose::kit::field::Field;
use crate::compose::kit::{field, rule};
use crate::compose::node::{Flags, Node, Size, When};
use crate::compose::registry::{MAP, SPACE, TOP_LINE};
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
        Node::col(5, grow),
        Node::leaf(MAP, OnMap::Scale as u8, grow),
        rule(),
        Node::row(3, Size::CONTENT),
        field(Field::MapPwr),
        rule(),
        field(Field::MapHeart),
        rule(),
        Node::row(3, Size::CONTENT),
        field(Field::MapSpd),
        rule(),
        field(Field::MapToGo),
    ]
    .into_iter()
    .collect()
}
