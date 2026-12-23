//! The Ride page: the top line, then the number the ride is about in a band
//! filled with its zone, over two rows of two fields. Power leads, or speed
//! for a rider without a power meter. The rider may choose three, five or
//! eight fields in the phone's editor, and what each reads there or on the
//! device (`app::setup`). The radar strip, while
//! one is paired, takes its room at the left and the fields share the rest.
use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons, Go};
use crate::compose::kit::field::Field;
use crate::compose::kit::lead::Lead;
use crate::compose::kit::{field, grid, lead, rule};
use crate::compose::node::{Flags, Node, Size, When};
use crate::compose::registry::{SPACE, TOP_LINE};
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

/// Gliding tiles a page shows at most.
pub const GLIDES: usize = 4;

/// The band's height, which its digits, its title and their margins need.
pub const LEAD_UNITS: u8 = 108;

const CELLS: [[Field; 2]; 2] = [
    [Field::HeartTag, Field::Cad],
    [Field::SpdUnderPower, Field::Dist],
];

fn page(fields: impl Iterator<Item = Node>) -> Nodes {
    let grow = Size::grow(1);
    let radar = When::new(Flags::RADAR, Flags::NONE);
    [
        Node::col(3, grow),
        Node::leaf(TOP_LINE, 0, Size::CONTENT),
        rule(),
        Node::row(2, grow),
        Node::leaf(SPACE, 0, Size::units(RADAR_UNITS)).when(radar),
    ]
    .into_iter()
    .chain(fields)
    .collect()
}

pub fn tree() -> Nodes {
    let grow = Size::grow(1);
    let band = [
        Node::col(3, grow),
        lead(Lead::Ride, Size::units(LEAD_UNITS)),
        rule(),
    ];
    page(
        band.into_iter()
            .chain(grid(&CELLS.map(|row| row.map(field)), grow)),
    )
}

/// The other two layouts the phone's editor offers, as it would send them.
#[cfg(test)]
pub mod layouts {
    use super::*;

    const EIGHT: [[Field; 2]; 4] = [
        [Field::Pwr, Field::Heart],
        [Field::Spd, Field::Cad],
        [Field::Grade, Field::Climb],
        [Field::Dist, Field::Np],
    ];

    /// Three numbers as large as the band's.
    pub fn three() -> Nodes {
        let grow = Size::grow(1);
        page(
            [
                Node::col(5, grow),
                lead(Lead::Ride, grow),
                rule(),
                lead(Lead::Row(Field::Heart), grow),
                rule(),
                lead(Lead::Row(Field::Spd), grow),
            ]
            .into_iter(),
        )
    }

    /// An even grid of eight.
    pub fn eight() -> Nodes {
        page(grid(&EIGHT.map(|row| row.map(field)), Size::grow(1)))
    }
}
