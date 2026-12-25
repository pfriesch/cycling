//! The Segment ride page: the segment's name, how far ahead of or behind the
//! best time the rider is, power and heart rate, what is left of it, and its
//! profile with the rider and their best ride on it.
use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons, Go};
use crate::compose::kit::field::Field;
use crate::compose::kit::segment::Part;
use crate::compose::kit::{field, rule};
use crate::compose::node::{Flags, Node, Size, When};
use crate::compose::registry::{ROAD_PROFILE, SEGMENT, SPACE, TOP_LINE};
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
        held: None,
    },
};

const RADAR_UNITS: u8 = crate::screens::ride::RADAR_WIDTH as u8;

const LEAD_UNITS: u8 = 76;

const fn part(part: Part, size: Size) -> Node {
    Node::leaf(SEGMENT, part as u8, size)
}

pub fn tree() -> Nodes {
    let grow = Size::grow(1);
    let radar = When::new(Flags::RADAR, Flags::NONE);
    [
        Node::col(3, grow),
        Node::leaf(TOP_LINE, 0, Size::CONTENT),
        rule(),
        Node::row(2, grow),
        Node::leaf(SPACE, 0, Size::units(RADAR_UNITS)).when(radar),
        Node::col(6, grow),
        part(Part::Name, Size::CONTENT),
        part(Part::Lead, Size::units(LEAD_UNITS)),
        Node::row(3, Size::CONTENT),
        field(Field::MapPwr),
        rule(),
        field(Field::MapHeart),
        rule(),
        part(Part::Facts, Size::CONTENT),
        Node::leaf(ROAD_PROFILE, 0, grow),
    ]
    .into_iter()
    .collect()
}
