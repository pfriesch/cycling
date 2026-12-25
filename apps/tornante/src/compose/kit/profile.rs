//! A road's profile: the rider's marker, and on a segment their best ride's
//! under it, over the climb chart, which
//! `screens::ride::climb` paints row by row under it.
use super::px;
use crate::compose::data::Data;
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::Rect;
use tornante_draw::scaled::Scaled;
use tornante_draw::theme::{LAYOUT, Theme};

pub struct Profile;

pub fn chart(profile: Rect, at: &Scaled) -> Rect {
    let gutter = px(at, LAYOUT.space.gutter);
    Rect {
        left: profile.left + gutter,
        right: profile
            .right
            .saturating_sub(gutter)
            .max(profile.left + gutter),
        ..profile
    }
}

impl Tile for Profile {
    type Arg = ();
    const NAME: &'static str = "road profile";

    fn forms((): (), at: &Scaled) -> Forms {
        let space = &LAYOUT.space;
        forms(&[Form {
            width: (2 * px(at, space.gutter) + px(at, space.chart)) as u16,
            height: px(at, space.chart) as u16,
            shapes: 4,
            runs: 0,
        }])
    }

    fn heavy() -> bool {
        true
    }

    fn prepare((): (), _: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(frame) = data.road().map(|road| road.frame) else {
            return;
        };
        let theme = data.theme();
        marker(frame.best(), theme.info, at, theme, out);
        marker(frame.rider(), theme.text, at, theme, out);
    }
}

/// Someone on the road at `place`, in quarter pixels, if they are on it.
pub(super) fn marker(
    place: Option<(i32, i32)>,
    color: u16,
    at: &Scaled,
    theme: &Theme,
    out: &mut Canvas,
) {
    let Some((cx, cy)) = place else {
        return;
    };
    let ink = 2 * px(at, LAYOUT.space.marker) as i32;
    let halo = ink + 4 * px(at, LAYOUT.space.stroke) as i32;
    for (radius, color) in [(halo, theme.bg), (ink, color)] {
        out.shape(Shape::Disc {
            cx,
            cy,
            radius,
            color,
        });
    }
}
