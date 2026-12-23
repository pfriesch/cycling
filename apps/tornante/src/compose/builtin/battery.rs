//! Battery: the bike computer's own charge and time left, how long a full
//! charge lasts, the estimated health, and one charge or drain of the log.
//! MOVE or ACT shows the one before; BACK returns to where it opened.
use super::{Builtin, Nodes};
use crate::compose::input::Buttons;
use crate::compose::node::{Node, Size};
use crate::compose::registry::{BATTERY_CARD, BATTERY_HEAD, NAV_HEADER, SPACE};
use crate::compose::tiles::nav_header::Titled;
use tornante_draw::theme::LAYOUT;

pub const BUILTIN: &Builtin = &Builtin {
    tree: || tree(),
    buttons: Buttons::FREE,
};

fn tree() -> Nodes {
    let space = &LAYOUT.space;
    let content = Size::CONTENT;
    let ip = |size| Node::leaf(SPACE, 0, size);
    [
        Node::col(6, Size::grow(1)),
        Node::leaf(NAV_HEADER, Titled::Battery as u8, content),
        ip(Size::grow(1)),
        Node::leaf(BATTERY_HEAD, 0, content),
        ip(Size::units(space.gutter)),
        Node::leaf(BATTERY_CARD, 0, content),
        ip(Size::grow(1)),
    ]
    .into_iter()
    .collect()
}
