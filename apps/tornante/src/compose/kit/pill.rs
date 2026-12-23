//! A zone as a small coloured tag, `Z3` in black on the zone's fill: how a
//! field names its zone where another tile owns the page's one filled band.
use super::field::tag;
use super::px;
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::{Align, Rect};
use tornante_draw::scaled::Scaled;
use tornante_draw::theme::{LAYOUT, Theme};

pub fn width(at: &Scaled) -> usize {
    at.face(LAYOUT.face.tag).fit_width(b"Z7") + 2 * px(at, LAYOUT.space.tight)
}

/// Draw the tag of `zone` out of `zones` with its right edge at `right`
/// and its capitals on `base`; returns its left edge.
pub fn draw(
    zones: u8,
    zone: u8,
    (right, base): (usize, usize),
    at: &Scaled,
    theme: &Theme,
    out: &mut Canvas,
) -> usize {
    let Some((fill, ink)) = theme.fill(zones, zone) else {
        return right;
    };
    let face = at.face(LAYOUT.face.tag);
    let (inset, over) = (px(at, LAYOUT.space.tight), px(at, 3));
    let rect = Rect {
        left: right.saturating_sub(width(at)),
        right,
        top: base.saturating_sub(usize::from(face.cap) + over),
        bottom: base + over,
    };
    out.shape(Shape::Panel {
        rect,
        radius: px(at, LAYOUT.space.tight),
        color: fill,
    });
    out.fit(
        &[face],
        tag(zone).as_bytes(),
        rect.width() - inset,
        (rect.left + rect.right) / 2,
        base,
        Align::Center,
        ink,
    );
    rect.left
}
