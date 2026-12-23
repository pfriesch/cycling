//! Ride done, full screen after a ride is saved: a green tick beside "Ride
//! saved", the distance as the page's one big number, the time, climb,
//! power and heart rate under it two by two, and the picture
//! (`screens::done`) along the foot. Any key or a tap goes Home.
use super::{Builtin, Nodes};
use crate::compose::input::{Action, Button, Buttons};
use crate::compose::kit::picture::Frame;
use crate::compose::kit::stat::Slot;
use crate::compose::kit::symbol::Mark;
use crate::compose::kit::text::Say;
use crate::compose::kit::{rule, space};
use crate::compose::node::{Node, Size};
use crate::compose::registry::{PICTURE, SPACE, STAT, SYMBOL, TEXT};
use device_api::input::Role;
use tornante_draw::theme::LAYOUT;

const fn home(role: Role) -> Option<Button> {
    Some(Button {
        action: Action::Ride(role),
        cue: None,
    })
}

pub const BUILTIN: &Builtin = &Builtin {
    tree: || tree(),
    buttons: Buttons {
        act: home(Role::Act),
        back: home(Role::Back),
        move_: home(Role::Move),
        held: None,
    },
};

fn tree() -> Nodes {
    let space = &LAYOUT.space;
    let (content, grow) = (Size::CONTENT, Size::grow(1));
    let side = space.gutter;
    let stat = |slot: Slot| Node::leaf(STAT, slot as u8, grow);
    [
        Node::col(13, grow),
        self::space(space.gutter),
        Node::row(4, content),
        self::space(side),
        Node::leaf(SYMBOL, Mark::Saved as u8, content),
        self::space(space.pad),
        Node::col(3, grow),
        Node::leaf(SPACE, 0, grow),
        Node::leaf(TEXT, Say::RideSaved as u8, content),
        Node::leaf(SPACE, 0, grow),
        self::space(space.gap),
        Node::row(2, content),
        self::space(side),
        stat(Slot::Distance),
        self::space(space.pad),
        Node::row(3, content),
        self::space(side),
        stat(Slot::Moving),
        stat(Slot::Climbed),
        self::space(space.pad),
        Node::row(3, content),
        self::space(side),
        stat(Slot::Np),
        stat(Slot::Heart),
        self::space(space.pad),
        rule(),
        self::space(space.gap),
        Node::row(2, content),
        self::space(side),
        Node::leaf(TEXT, Say::ZoneMinutes as u8, grow),
        Node::leaf(PICTURE, Frame::Done as u8, grow),
    ]
    .into_iter()
    .collect()
}
