//! The Segment ride page in three layouts, one a kind of road. Each starts
//! with the segment's name and how far ahead of or behind the best time the
//! rider is, and shows the route with the rider and their best ride on it.
//! A mountain's gives most room to the profile, a flat one's to the route,
//! with speed beside it; one of both has them side by side.
use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons, Go};
use crate::compose::kit::field::Field;
use crate::compose::kit::segment::Part;
use crate::compose::kit::{field, rule};
use crate::compose::node::{Flags, Node, Size, When};
use crate::compose::registry::{ROAD_PROFILE, ROUTE, SEGMENT, SPACE, TOP_LINE};
use device_api::input::Role;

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
    held: None,
};

const fn laid(tree: fn() -> Nodes) -> Builtin {
    Builtin {
        tree,
        buttons: BUTTONS,
    }
}

pub const MOUNTAIN: &Builtin = &laid(|| page(LOW_LEAD_UNITS, &[READINGS, MOUNTAIN_ROAD]));
pub const FLAT: &Builtin = &laid(|| page(LOW_LEAD_UNITS, &[READINGS, FLAT_ROAD]));
pub const BOTH: &Builtin = &laid(|| page(LEAD_UNITS, &[READINGS, BOTH_ROAD]));

/// The pages over the glance strip, which shows power and heart rate.
pub const MOUNTAIN_OVER_STRIP: &Builtin = &laid(|| page(LEAD_UNITS, &[MOUNTAIN_ROAD]));
pub const FLAT_OVER_STRIP: &Builtin = &laid(|| page(LEAD_UNITS, &[FLAT_ROAD]));
pub const BOTH_OVER_STRIP: &Builtin = &laid(|| page(LEAD_UNITS, &[BOTH_ROAD]));

const RADAR_UNITS: u8 = crate::screens::ride::RADAR_WIDTH as u8;

const LEAD_UNITS: u8 = 76;
/// The band where what follows needs the room.
const LOW_LEAD_UNITS: u8 = 66;

const GROW: Size = Size::grow(1);

const fn part(part: Part, size: Size) -> Node {
    Node::leaf(SEGMENT, part as u8, size)
}

/// Rows of the page: how many, and their nodes.
type Rows = (u8, &'static [Node]);

const READINGS: Rows = (
    2,
    &[
        Node::row(3, Size::CONTENT),
        field(Field::MapPwr),
        rule(),
        field(Field::MapHeart),
        rule(),
    ],
);

const MOUNTAIN_ROAD: Rows = (
    2,
    &[
        Node::row(2, Size::CONTENT),
        Node::leaf(ROUTE, 0, GROW),
        part(Part::Climb, Size::CONTENT),
        Node::leaf(ROAD_PROFILE, 0, GROW),
    ],
);

const FLAT_ROAD: Rows = (
    1,
    &[
        Node::row(2, GROW),
        Node::leaf(ROUTE, 0, GROW),
        part(Part::Pace, Size::CONTENT),
    ],
);

const BOTH_ROAD: Rows = (
    2,
    &[
        part(Part::Facts, Size::CONTENT),
        Node::row(2, GROW),
        Node::leaf(ROUTE, 0, GROW),
        Node::leaf(ROAD_PROFILE, 0, GROW),
    ],
);

/// The page's top with a band `lead` units high, over `body` in one column.
fn page(lead: u8, body: &[Rows]) -> Nodes {
    let radar = When::new(Flags::RADAR, Flags::NONE);
    let rows: u8 = body.iter().map(|(rows, _)| rows).sum();
    [
        Node::col(3, GROW),
        Node::leaf(TOP_LINE, 0, Size::CONTENT),
        rule(),
        Node::row(2, GROW),
        Node::leaf(SPACE, 0, Size::units(RADAR_UNITS)).when(radar),
        Node::col(2 + rows, GROW),
        part(Part::Name, Size::CONTENT),
        part(Part::Lead, Size::units(lead)),
    ]
    .into_iter()
    .chain(body.iter().flat_map(|(_, nodes)| nodes.iter().copied()))
    .collect()
}
