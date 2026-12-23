//! Rides: the last rides the journal keeps, newest first. Any button goes
//! back to Home.
use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons, OnPage};
use crate::compose::kit::text::Say;
use crate::compose::node::{Node, Size};
use crate::compose::registry::{SPACE, TEXT};
use tornante_draw::theme::LAYOUT;

const BACK: Button = Button {
    action: Action::Page(OnPage::Back),
    cue: None,
};

pub const BUILTIN: &Builtin = &Builtin {
    tree: || tree(),
    buttons: Buttons {
        act: Some(BACK),
        back: Some(BACK),
        move_: Some(BACK),
        held: None,
    },
};

fn tree() -> Nodes {
    let space = &LAYOUT.space;
    let content = Size::CONTENT;
    let ip = |size| Node::leaf(SPACE, 0, size);
    [
        Node::col(14, Size::grow(1)),
        ip(Size::units(2 * space.pad)),
        Node::leaf(TEXT, Say::HistoryTitle as u8, content),
        ip(Size::units(space.gutter)),
        Node::leaf(TEXT, Say::HistoryRow0 as u8, content),
        ip(Size::units(space.gap)),
        Node::leaf(TEXT, Say::HistoryRow1 as u8, content),
        ip(Size::units(space.gap)),
        Node::leaf(TEXT, Say::HistoryRow2 as u8, content),
        ip(Size::units(space.gap)),
        Node::leaf(TEXT, Say::HistoryRow3 as u8, content),
        ip(Size::units(space.gutter)),
        Node::leaf(TEXT, Say::HistoryDetail as u8, content),
        ip(Size::grow(1)),
        ip(Size::units(2 * space.pad)),
    ]
    .into_iter()
    .collect()
}
