//! The Lap ride page, from the first finished lap on: the lap's average
//! power in a band filled with its zone, its time and distance, and the
//! last laps in a table.
use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons, Go};
use crate::compose::kit::field::Field;
use crate::compose::kit::lead::Lead;
use crate::compose::kit::{field, lead, rule};
use crate::compose::node::{Flags, Node, Size, When};
use crate::compose::registry::{LAPS, SPACE, TOP_LINE};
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

const LEAD_UNITS: u8 = 108;
const FIELD_UNITS: u8 = 74;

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
        lead(Lead::Lap, Size::units(LEAD_UNITS)),
        Node::row(3, Size::units(FIELD_UNITS)),
        field(Field::LapTime),
        rule(),
        field(Field::LapDist),
        rule(),
        Node::leaf(LAPS, 0, grow),
    ]
    .into_iter()
    .collect()
}
