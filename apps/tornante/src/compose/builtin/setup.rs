//! The settings: a list of six rows, or of four tall ones for large
//! targets, which shows what there is to set, the ride pages or the readings
//! a field can take, and the Ride page with its fields to change.
//! MOVE steps, ACT opens or changes, BACK goes up a level.
use super::{Builtin, Nodes, ride_main};
use crate::compose::input::{Action, Button, Buttons, ListAct, OnPage};
use crate::compose::kit::field::Field;
use crate::compose::kit::lead::Lead;
use crate::compose::kit::space;
use crate::compose::node::{Flags, Node, Size, What};
use crate::compose::registry::{
    EDIT_FIELD, EDIT_LEAD, FIELD, LEAD, SETUP_ROW, SETUP_TITLE, SPACE, TOP_LINE,
};
use crate::compose::tile::Arg;
use crate::compose::tiles::setup::Head;
use crate::screens::setup::{LARGE_ROWS, ROWS};
use tornante_draw::theme::LAYOUT;

const BACK: Option<Button> = Some(Button {
    action: Action::Page(OnPage::Back),
    cue: None,
});

const LIST_BUTTONS: Buttons = Buttons {
    act: Some(Button {
        action: Action::List(ListAct::Act),
        cue: None,
    }),
    back: BACK,
    move_: Some(Button {
        action: Action::List(ListAct::Step),
        cue: None,
    }),
    held: None,
};

pub const LIST: &Builtin = &Builtin {
    tree: || list(ROWS, Size::units(LAYOUT.space.item + LAYOUT.space.rule)),
    buttons: LIST_BUTTONS,
};

pub const LARGE_LIST: &Builtin = &Builtin {
    tree: || list(LARGE_ROWS, Size::units(LARGE_ROW)),
    buttons: LIST_BUTTONS,
};

const LARGE_ROW: u8 = 70;

pub const RIDE: &Builtin = &Builtin {
    tree: || editor(&ride_main::tree()),
    buttons: Buttons {
        back: BACK,
        ..Buttons::FREE
    },
};

fn list(count: usize, height: Size) -> Nodes {
    let rows = (0..count as u8).map(|slot| Node::leaf(SETUP_ROW, slot, height));
    [
        Node::col(3 + count as u8, Size::grow(1)),
        space(LAYOUT.space.tight),
        Node::leaf(SETUP_TITLE, Head::List as u8, Size::CONTENT),
    ]
    .into_iter()
    .chain(rows)
    .chain([Node::leaf(SPACE, 0, Size::grow(1))])
    .collect()
}

/// The Ride page `nodes` with its fields to change: node for node the same
/// tree, so a field keeps its place in both.
pub fn editor(nodes: &[Node]) -> Nodes {
    nodes
        .iter()
        .map(|&node| {
            let edited = match node.what() {
                Some(What::Leaf { component, arg }) => match component {
                    TOP_LINE => Node::leaf(SETUP_TITLE, Head::Edit as u8, node.size()),
                    FIELD => Node::leaf(EDIT_FIELD, arg, node.size()),
                    LEAD => Node::leaf(EDIT_LEAD, arg, node.size()),
                    _ => return node,
                },
                _ => return node,
            };
            edited.when(node.condition())
        })
        .collect()
}

/// What a field of the Ride page shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Field(Field),
    Lead(Lead),
}

impl Slot {
    /// `node` as a field of the Ride page, if it is one.
    pub fn of(node: Node) -> Option<Self> {
        match node.what()? {
            What::Leaf {
                component: FIELD,
                arg,
            } => Field::decode(arg).map(Self::Field),
            What::Leaf {
                component: LEAD,
                arg,
            } => Lead::decode(arg).map(Self::Lead),
            _ => None,
        }
    }

    /// `node` showing this instead, in its room.
    pub fn at(self, node: Node) -> Node {
        let leaf = match self {
            Self::Field(field) => Node::leaf(FIELD, field.encode(), node.size()),
            Self::Lead(lead) => Node::leaf(LEAD, lead.encode(), node.size()),
        };
        let leaf = leaf.when(node.condition());
        if node.is_hero() { leaf.hero() } else { leaf }
    }
}

/// What the editor is laid out for: a radar keeps its strip on the road,
/// not here.
pub const EDITOR_FLAGS: Flags = Flags::NONE;
