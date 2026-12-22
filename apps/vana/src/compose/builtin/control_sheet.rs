use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons, SheetAct};
use crate::compose::node::{Node, Size};
use crate::compose::registry::{
    DAY_NIGHT, LEVEL, SHEET_AUDIO_NAV, SHEET_BELLS, SHEET_HISTORY, SHEET_PAGES, SHEET_PHONE,
    SHEET_SENSORS, SPACE,
};
use vana_draw::cue::Icon;

pub const BUILTIN: &Builtin = &Builtin {
    tree: || TREE.into_iter().collect::<Nodes>(),
    buttons: Buttons {
        act: Some(Button {
            action: Action::Sheet(SheetAct::Brighter),
            cue: Some(Icon::More),
        }),
        back: Some(Button {
            action: Action::Sheet(SheetAct::Close),
            cue: None,
        }),
        move_: Some(Button {
            action: Action::Sheet(SheetAct::Dimmer),
            cue: Some(Icon::Less),
        }),
        held: None,
    },
};

const fn space(size: Size) -> Node {
    Node::leaf(SPACE, 0, size)
}

const TREE: [Node; 25] = [
    Node::col(3, Size::grow(1)),
    space(Size::units(8)),
    Node::row(3, Size::CONTENT),
    space(Size::units(10)),
    Node::col(9, Size::grow(1)),
    Node::leaf(LEVEL, 0, Size::units(36)),
    space(Size::units(4)),
    Node::row(3, Size::units(40)),
    Node::leaf(SHEET_SENSORS, 0, Size::grow(1)),
    space(Size::units(8)),
    Node::leaf(DAY_NIGHT, 0, Size::units(52)),
    space(Size::units(4)),
    Node::leaf(SHEET_PHONE, 0, Size::units(40)),
    space(Size::units(4)),
    Node::row(3, Size::units(40)),
    Node::leaf(SHEET_HISTORY, 0, Size::grow(1)),
    space(Size::units(8)),
    Node::leaf(SHEET_PAGES, 0, Size::grow(1)),
    space(Size::units(4)),
    Node::row(3, Size::units(40)),
    Node::leaf(SHEET_BELLS, 0, Size::grow(1)),
    space(Size::units(8)),
    Node::leaf(SHEET_AUDIO_NAV, 0, Size::grow(1)),
    space(Size::units(10)),
    space(Size::grow(1)),
];
