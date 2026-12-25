//! A segment's route: the start, the finish, and the rider and their best
//! ride on the line, which `screens::ride::route` paints under them.
use super::profile::marker;
use super::px;
use crate::compose::data::Data;
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::scaled::Scaled;
use tornante_draw::theme::LAYOUT;

pub struct RouteTile;

impl Tile for RouteTile {
    type Arg = ();
    const NAME: &'static str = "segment route";

    fn forms((): (), at: &Scaled) -> Forms {
        let side = px(at, LAYOUT.space.chart) as u16;
        forms(&[Form {
            width: side,
            height: side,
            shapes: 7,
            runs: 0,
        }])
    }

    fn heavy() -> bool {
        true
    }

    fn prepare((): (), _: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(route) = data.route() else {
            return;
        };
        let theme = data.theme();
        let dot = px(at, LAYOUT.space.marker) as i32;
        if let Some((cx, cy)) = route.start() {
            out.shape(Shape::Disc {
                cx,
                cy,
                radius: dot * 3 / 2,
                color: theme.text,
            });
        }
        // The finish is a ring.
        if let Some((cx, cy)) = route.finish() {
            let inner = dot * 3 / 4;
            for (radius, color) in [(inner + dot, theme.text), (inner, theme.bg)] {
                out.shape(Shape::Disc {
                    cx,
                    cy,
                    radius,
                    color,
                });
            }
        }
        marker(route.best(), theme.info, at, theme, out);
        marker(route.rider(), theme.text, at, theme, out);
    }
}
