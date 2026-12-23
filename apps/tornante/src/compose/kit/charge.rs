//! The battery graphic: the small glyph in a sensor row and the large one at
//! the top of a sensor's page or the bike computer's battery page.
use super::px;
use crate::screens::sensors::Charge;
use core::fmt::Write;
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::{Align, Rect};
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::{LAYOUT, Theme};

const SMALL_BODY: (usize, usize) = (17, 10);
const SMALL_NUB: (usize, usize) = (2, 4);
const HERO_BODY: (usize, usize) = (84, 40);
const HERO_NUB: (usize, usize) = (6, 18);
const SEGMENTS: usize = 5;

/// The columns the small row glyph takes, nub included.
pub const fn small_width(at: &Scaled) -> usize {
    at.unit(SMALL_BODY.0 + SMALL_NUB.0)
}

/// Draw the small glyph in a row, its right edge at `right` and centred on
/// `middle`: a split body of `fill` in `color` over the off track, and a nub.
/// A zero fill leaves the track empty.
pub fn small_glyph(
    out: &mut Canvas,
    at: &Scaled,
    theme: &Theme,
    (right, middle): (usize, usize),
    fill: u8,
    color: u16,
) {
    let body_w = at.unit(SMALL_BODY.0);
    let body_h = at.unit(SMALL_BODY.1);
    let nub_w = at.unit(SMALL_NUB.0);
    let nub_h = at.unit(SMALL_NUB.1);
    let left = right.saturating_sub(body_w + nub_w);
    let top = middle.saturating_sub(body_h / 2);
    let body = Rect {
        left,
        top,
        right: left + body_w,
        bottom: top + body_h,
    };
    let split = body.left + (usize::from(fill.min(100)) * body.width()).div_ceil(100);
    out.shape(Shape::Split {
        rect: body,
        radius: px(at, LAYOUT.radius.bar),
        split,
        colors: [color, theme.off],
    });
    let nub_top = middle.saturating_sub(nub_h / 2);
    out.shape(Shape::Bar {
        rect: Rect {
            left: body.right,
            top: nub_top,
            right: body.right + nub_w,
            bottom: nub_top + nub_h,
        },
        radius: 0,
        color: theme.sub,
    });
}

/// The columns the large graphic takes, nub included.
pub const fn hero_width(at: &Scaled) -> usize {
    at.unit(HERO_BODY.0 + HERO_NUB.0)
}

/// The rows the large graphic takes.
pub const fn hero_height(at: &Scaled) -> usize {
    at.unit(HERO_BODY.1)
}

/// The columns `charge` writes beside the large graphic.
pub fn charge_width(at: &Scaled, charge: Charge) -> usize {
    let digits = at.face(LAYOUT.face.digits);
    let small = at.face(LAYOUT.face.digits_small);
    let heading = at.face(LAYOUT.face.heading);
    match charge {
        Charge::Percent(percent) => {
            let mut number = Text::<4>::new();
            let _ = write!(number, "{percent}");
            digits.fit_width(number.as_bytes()) + px(at, LAYOUT.space.tight) + small.fit_width(b"%")
        }
        Charge::Level(status) => {
            let word = Charge::Level(status).word().unwrap_or("--");
            heading.fit_width(word.as_bytes())
        }
        Charge::Unknown => heading.fit_width(b"--"),
    }
}

/// The most columns a charge writes beside the large graphic.
pub fn widest_charge_width(at: &Scaled) -> usize {
    [
        Charge::Percent(100),
        Charge::Level(tornante_domain::sensors::ant::BatteryStatus::Critical),
        Charge::Unknown,
    ]
    .into_iter()
    .map(|charge| charge_width(at, charge))
    .max()
    .unwrap_or(0)
}

/// The columns the graphic and its charge take together.
pub fn pair_width(at: &Scaled, charge: Charge) -> usize {
    hero_width(at) + px(at, LAYOUT.space.pad) + charge_width(at, charge)
}

/// Draw the large battery graphic beside its charge, the pair centred in
/// `rect`: a percentage fills the graphic continuously, a level lights whole
/// segments, and an unknown charge leaves it empty and writes `--`.
pub fn hero(out: &mut Canvas, at: &Scaled, theme: &Theme, rect: Rect, charge: Charge, color: u16) {
    let body_w = at.unit(HERO_BODY.0);
    let body_h = at.unit(HERO_BODY.1);
    let nub_w = at.unit(HERO_NUB.0);
    let nub_h = at.unit(HERO_NUB.1);
    let graphic_w = body_w + nub_w;
    let text_w = charge_width(at, charge);
    let total = graphic_w + px(at, LAYOUT.space.pad) + text_w;
    let left = rect.left + rect.width().saturating_sub(total) / 2;
    let middle = rect.top + rect.height() / 2;
    let top = middle.saturating_sub(body_h / 2);
    let body = Rect {
        left,
        top,
        right: left + body_w,
        bottom: top + body_h,
    };
    let radius = px(at, LAYOUT.radius.card);
    out.shape(Shape::Bar {
        rect: body,
        radius,
        color: theme.off,
    });
    let inset = px(at, LAYOUT.space.tight);
    let inner_radius = radius.saturating_sub(inset);
    match charge {
        Charge::Percent(percent) => {
            if percent > 0 {
                let inside = body.inset(inset);
                let columns = (usize::from(percent.min(100)) * inside.width()).div_ceil(100);
                if columns > 0 {
                    out.shape(Shape::Bar {
                        rect: Rect {
                            right: inside.left + columns.min(inside.width()),
                            ..inside
                        },
                        radius: inner_radius,
                        color,
                    });
                }
            }
        }
        Charge::Level(_) => {
            let lit = usize::from(charge.segments()).min(SEGMENTS);
            if lit > 0 {
                let inside = body.inset(inset);
                let gap = px(at, LAYOUT.space.tight);
                let segment = inside.width().saturating_sub(gap * (SEGMENTS - 1)) / SEGMENTS;
                let segment_radius = px(at, LAYOUT.radius.bar).min(segment / 2);
                for index in 0..lit {
                    let start = inside.left + index * (segment + gap);
                    out.shape(Shape::Bar {
                        rect: Rect {
                            left: start,
                            top: inside.top,
                            right: start + segment,
                            bottom: inside.bottom,
                        },
                        radius: segment_radius,
                        color,
                    });
                }
            }
        }
        Charge::Unknown => {}
    }
    let nub_top = middle.saturating_sub(nub_h / 2);
    out.shape(Shape::Bar {
        rect: Rect {
            left: body.right,
            top: nub_top,
            right: body.right + nub_w,
            bottom: nub_top + nub_h,
        },
        radius: px(at, LAYOUT.radius.bar),
        color: theme.sub,
    });
    let text_left = left + graphic_w + px(at, LAYOUT.space.pad);
    match charge {
        Charge::Percent(percent) => {
            let digits = at.face(LAYOUT.face.digits);
            let small = at.face(LAYOUT.face.digits_small);
            let mut number = Text::<4>::new();
            let _ = write!(number, "{percent}");
            let base = middle + usize::from(digits.cap) / 2;
            let run = out.fit(
                &[digits],
                number.as_bytes(),
                digits.fit_width(number.as_bytes()),
                text_left,
                base,
                Align::Left,
                color,
            );
            let after = run.left + digits.ink_width(number.as_bytes()) + px(at, LAYOUT.space.tight);
            out.fit(
                &[small],
                b"%",
                small.fit_width(b"%"),
                after,
                base,
                Align::Left,
                color,
            );
        }
        Charge::Level(status) => {
            let heading = at.face(LAYOUT.face.heading);
            let word = Charge::Level(status).word().unwrap_or("--");
            out.fit(
                &[heading],
                word.as_bytes(),
                rect.right.saturating_sub(text_left),
                text_left,
                middle + usize::from(heading.cap) / 2,
                Align::Left,
                color,
            );
        }
        Charge::Unknown => {
            let heading = at.face(LAYOUT.face.heading);
            out.fit(
                &[heading],
                b"--",
                rect.right.saturating_sub(text_left),
                text_left,
                middle + usize::from(heading.cap) / 2,
                Align::Left,
                color,
            );
        }
    }
}
