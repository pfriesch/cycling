//! Ride done's picture: the box the screen's painter fills with the
//! minutes in each power zone or the route (`screens::done`).
use super::{px, specs};
use crate::compose::data::Data;
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use tornante_draw::canvas::Canvas;
use tornante_draw::scaled::Scaled;

pub struct PictureTile;

#[derive(Debug)]
pub struct Spec {
    pub name: &'static str,
    /// The fewest columns and rows it draws in, in units.
    pub least: (u8, u8),
}

impl Spec {
    pub const fn label(&self) -> &'static str {
        self.name
    }
}

specs! {
    /// A picture. Ids: done 64–127.
    pub enum Frame: Spec {
        Done = 64 => Spec { name: "DONE", least: (120, 60) },
    }
}

impl Tile for PictureTile {
    type Arg = Frame;
    const NAME: &'static str = "picture";

    fn forms(frame: Frame, at: &Scaled) -> Forms {
        let (columns, rows) = frame.spec().least;
        forms(&[Form {
            width: px(at, columns) as u16,
            height: px(at, rows) as u16,
            shapes: 0,
            runs: 0,
        }])
    }

    fn heavy() -> bool {
        true
    }

    fn prepare(_: Frame, _: &Placed, _: &Scaled, _: &dyn Data, _: &mut Canvas) {}
}
