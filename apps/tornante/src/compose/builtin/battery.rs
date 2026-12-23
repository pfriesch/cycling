//! Battery: how long a full charge lasts, the estimated health, and one
//! charge or drain of the log. MOVE or ACT shows the one before, BACK goes
//! Home.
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
        Node::row(3, Size::grow(1)),
        ip(Size::units(space.pad)),
        Node::col(16, Size::grow(1)),
        ip(Size::units(2 * space.pad)),
        Node::leaf(TEXT, Say::BatteryTitle as u8, content),
        ip(Size::units(space.gutter)),
        Node::leaf(TEXT, Say::BatteryRow0 as u8, content),
        ip(Size::units(space.gap)),
        Node::leaf(TEXT, Say::BatteryRow1 as u8, content),
        ip(Size::units(space.gap)),
        Node::leaf(TEXT, Say::BatteryRow2 as u8, content),
        ip(Size::units(space.gap)),
        Node::leaf(TEXT, Say::BatteryRow3 as u8, content),
        ip(Size::units(space.gutter)),
        Node::leaf(TEXT, Say::BatteryRow4 as u8, content),
        ip(Size::units(space.gap)),
        Node::leaf(TEXT, Say::BatteryRow5 as u8, content),
        ip(Size::grow(1)),
        ip(Size::units(2 * space.pad)),
        ip(Size::units(space.pad)),
    ]
    .into_iter()
    .collect()
}
