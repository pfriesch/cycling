//! The Climb ride page: the grade in a band filled with its steepness, power
//! and heart rate, what is left to the top, and the profile.
use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons, Go};
use crate::compose::kit::field::Field;
use crate::compose::kit::lead::Lead;
use crate::compose::kit::strip::Strip;
use crate::compose::kit::{field, lead, rule};
use crate::compose::node::{Flags, Node, Size, When};
use crate::compose::registry::{ROAD_PROFILE, SPACE, STRIP, TOP_LINE};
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

const LEAD_UNITS: u8 = 98;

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
        lead(Lead::Climb, Size::units(LEAD_UNITS)),
        Node::row(3, Size::CONTENT),
        field(Field::ClimbPwr),
        rule(),
        field(Field::ClimbHeart),
        rule(),
        Node::leaf(STRIP, Strip::Climb as u8, Size::CONTENT),
        Node::leaf(ROAD_PROFILE, 0, grow),
    ]
    .into_iter()
    .collect()
}
