//! The sheet a pull from the top opens: the backlight, sensors, day or
//! night, the route, the phone, the rides and the settings. A finger works its tiles
//! while ACT and MOVE turn the backlight up and down. For a rider who uses
//! only the buttons MOVE steps through the tiles and ACT runs one, and large
//! targets fill the panel with them.
use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons, SheetAct};
use crate::compose::node::{Node, Size};
use crate::compose::registry::{
    DAY_NIGHT, LEVEL, SHEET_AUDIO_NAV, SHEET_BELLS, SHEET_HISTORY, SHEET_PHONE, SHEET_ROUTES,
    SHEET_SENSORS, SHEET_SETTINGS, SPACE,
};
use tornante_draw::cue::Icon;

const CLOSE: Option<Button> = Some(Button {
    action: Action::Sheet(SheetAct::Close),
    cue: None,
});

const LEVELS: Buttons = Buttons {
    act: Some(Button {
        action: Action::Sheet(SheetAct::Brighter),
        cue: Some(Icon::More),
    }),
    back: CLOSE,
    move_: Some(Button {
        action: Action::Sheet(SheetAct::Dimmer),
        cue: Some(Icon::Less),
    }),
    held: None,
};

const STEPS: Buttons = Buttons {
    back: CLOSE,
    ..Buttons::FREE
};

pub const BUILTIN: &Builtin = &Builtin {
    tree: || tree(&TILES),
    buttons: LEVELS,
};

/// The sheet for a rider's controls.
pub const fn with(large: bool, buttons_only: bool) -> &'static Builtin {
    match (large, buttons_only) {
        (false, false) => BUILTIN,
        (true, false) => &Builtin {
            tree: || tree(&LARGE_TILES),
            buttons: LEVELS,
        },
        (false, true) => &Builtin {
            tree: || tree(&TILES),
            buttons: STEPS,
        },
        (true, true) => &Builtin {
            tree: || tree(&LARGE_TILES),
            buttons: STEPS,
        },
    }
}

const fn space(size: Size) -> Node {
    Node::leaf(SPACE, 0, size)
}

struct Heights {
    level: u8,
    tile: u8,
    gap: u8,
}

const TILES: Heights = Heights {
    level: 36,
    tile: 40,
    gap: 4,
};

const LARGE_TILES: Heights = Heights {
    level: 46,
    tile: 51,
    gap: 5,
};

fn tree(heights: &Heights) -> Nodes {
    let level = Size::units(heights.level);
    let tile = Size::units(heights.tile);
    let gap = space(Size::units(heights.gap));
    [
        Node::col(3, Size::grow(1)),
        space(Size::units(8)),
        Node::row(3, Size::CONTENT),
        space(Size::units(10)),
        Node::col(9, Size::grow(1)),
        Node::leaf(LEVEL, 0, level),
        gap,
        Node::row(3, tile),
        Node::leaf(SHEET_SENSORS, 0, Size::grow(1)),
        space(Size::units(8)),
        Node::leaf(DAY_NIGHT, 0, Size::units(52)),
        gap,
        Node::row(3, tile),
        Node::leaf(SHEET_ROUTES, 0, Size::grow(1)),
        space(Size::units(8)),
        Node::leaf(SHEET_PHONE, 0, Size::grow(1)),
        gap,
        Node::row(3, tile),
        Node::leaf(SHEET_HISTORY, 0, Size::grow(1)),
        space(Size::units(8)),
        Node::leaf(SHEET_SETTINGS, 0, Size::grow(1)),
        gap,
        Node::row(3, tile),
        Node::leaf(SHEET_BELLS, 0, Size::grow(1)),
        space(Size::units(8)),
        Node::leaf(SHEET_AUDIO_NAV, 0, Size::grow(1)),
        space(Size::units(10)),
        space(Size::grow(1)),
    ]
    .into_iter()
    .collect()
}
