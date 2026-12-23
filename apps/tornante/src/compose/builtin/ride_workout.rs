//! The Workout ride page: the top line, then the step's name over its target
//! range, the reading it checks, the target band, the time left beside
//! heart rate, the next step, and the whole workout as a chart that takes
//! the rest. The radar
//! strip, while one is paired, takes its room at the left. Holding MOVE, or
//! a tap on the time left, adds to the step.
use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons, Go};
use crate::compose::kit::bar::Gauge;
use crate::compose::kit::chart::Plot;
use crate::compose::kit::rule;
use crate::compose::kit::step::Step;
use crate::compose::node::{Flags, Node, Size, When};
use crate::compose::registry::{BAR, CHART, SPACE, STEP, TOP_LINE};
use device_api::input::Role;
use tornante_draw::theme::LAYOUT;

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
        held: Some(Action::ExtendStep),
    },
};

const RADAR_UNITS: u8 = crate::screens::ride::RADAR_WIDTH as u8;
const PAD: u8 = LAYOUT.space.pad;
const GAP: u8 = LAYOUT.space.gap;

const fn space(units: u8) -> Node {
    Node::leaf(SPACE, 0, Size::units(units))
}

const fn step(step: Step) -> Node {
    Node::leaf(STEP, step as u8, Size::CONTENT)
}

pub fn tree() -> Nodes {
    let grow = Size::grow(1);
    let content = Size::CONTENT;
    let radar = When::new(Flags::RADAR, Flags::NONE);
    [
        Node::col(3, grow),
        Node::leaf(TOP_LINE, 0, content),
        rule(),
        Node::row(2, grow),
        space(RADAR_UNITS).when(radar),
        Node::col(14, grow),
        space(PAD),
        step(Step::Title),
        space(GAP),
        step(Step::Reading).hero(),
        space(GAP),
        Node::leaf(BAR, Gauge::Step as u8, content),
        space(GAP),
        step(Step::Left),
        space(PAD),
        rule(),
        space(GAP),
        step(Step::Next),
        space(PAD),
        Node::leaf(CHART, Plot::Workout as u8, grow),
    ]
    .into_iter()
    .collect()
}
