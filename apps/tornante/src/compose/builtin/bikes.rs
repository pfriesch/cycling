//! Bikes: the five stored bike profiles and which one is active. MOVE or ACT
//! switches to the next profile, BACK goes Home.
use super::{Builtin, Nodes};
use crate::compose::input::Buttons;
use crate::compose::kit::text::Say;
use crate::compose::node::{Node, Size};
use crate::compose::registry::{SPACE, TEXT};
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
        Node::col(14, Size::grow(1)),
        ip(Size::units(2 * space.pad)),
        Node::leaf(TEXT, Say::BikesTitle as u8, content),
        ip(Size::units(space.gutter)),
        Node::leaf(TEXT, Say::BikesRow0 as u8, content),
        ip(Size::units(space.gap)),
        Node::leaf(TEXT, Say::BikesRow1 as u8, content),
        ip(Size::units(space.gap)),
        Node::leaf(TEXT, Say::BikesRow2 as u8, content),
        ip(Size::units(space.gap)),
        Node::leaf(TEXT, Say::BikesRow3 as u8, content),
        ip(Size::units(space.gap)),
        Node::leaf(TEXT, Say::BikesRow4 as u8, content),
        ip(Size::grow(1)),
        ip(Size::units(2 * space.pad)),
    ]
    .into_iter()
    .collect()
}
