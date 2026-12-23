//! What a page writes on its map: the scale, a label over its bar at the
//! map's lower right, or how far off the climb ahead is, on a dark chip at
//! its top left. A turn's badge takes the chip's place.
use crate::compose::data::Data;
use crate::compose::tiles::map::OnMap;
use crate::screens::ride::map::BAR_MAX_UNITS;
use core::fmt::Write;
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::{Align, Rect};
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::LAYOUT;

const MARGIN_UNITS: usize = 10;
const BAR_UNITS: usize = 3;
const CHIP_PAD_UNITS: usize = 8;
/// "CLIMB IN 500 M", the longest a chip says.
const CHIP_ROOM: &[u8] = b"CLIMB IN 500 M";

fn chip_height(at: &Scaled) -> usize {
    at.face(LAYOUT.face.tag).fit_height() + 2 * at.unit(CHIP_PAD_UNITS - 2)
}

/// The room `what` needs over the map, its margin included.
pub fn room(what: OnMap, at: &Scaled) -> [usize; 2] {
    let tag = at.face(LAYOUT.face.tag);
    let margin = at.unit(MARGIN_UNITS);
    let [width, height] = match what {
        OnMap::Nothing => return [0; 2],
        OnMap::Scale => [
            at.unit(BAR_MAX_UNITS),
            tag.fit_height() + at.unit(BAR_UNITS + 4),
        ],
        OnMap::Climb => [
            tag.fit_width(CHIP_ROOM) + 2 * at.unit(CHIP_PAD_UNITS),
            chip_height(at),
        ],
    };
    [width + 2 * margin, height + margin]
}

pub fn draw(what: OnMap, rect: Rect, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
    match what {
        OnMap::Nothing => {}
        OnMap::Scale => scale(rect, at, data, out),
        OnMap::Climb => climb(rect, at, data, out),
    }
}

fn scale(rect: Rect, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
    let Some(map) = data.map().filter(|map| map.shows()) else {
        return;
    };
    let tag = at.face(LAYOUT.face.tag);
    let theme = data.theme();
    let margin = at.unit(MARGIN_UNITS);
    let (right, bottom) = (rect.right - margin, rect.bottom - margin);
    let most = at.unit(BAR_MAX_UNITS).min(right - rect.left);
    let Some((length, label)) = map.scale(|length, _| length <= most) else {
        return;
    };
    let top = bottom - at.unit(BAR_UNITS);
    out.shape(Shape::Bar {
        rect: Rect {
            left: right - length,
            top,
            right,
            bottom,
        },
        radius: at.unit(1),
        color: theme.sub,
    });
    out.fit(
        &[tag],
        label,
        right - rect.left,
        right,
        top - at.unit(4),
        Align::Right,
        theme.sub,
    );
}

fn climb(rect: Rect, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
    if data.turning() {
        return;
    }
    let mut text = Text::<16>::new();
    let _ = match (data.climb_starts_in(), data.climb_number()) {
        // Tens of metres, as the turn's distance reads.
        (Some(metres), _) => write!(text, "CLIMB IN {} M", metres.div_ceil(10) * 10),
        (None, Some(number)) => write!(text, "CLIMB {number}"),
        (None, None) => return,
    };
    let tag = at.face(LAYOUT.face.tag);
    let theme = data.theme();
    let (left, top) = (
        rect.left + at.unit(MARGIN_UNITS - 2),
        rect.top + at.unit(MARGIN_UNITS - 2),
    );
    let pad = at.unit(CHIP_PAD_UNITS);
    let chip = Rect {
        left,
        top,
        right: left + tag.ink_width(text.as_bytes()) + 2 * pad,
        bottom: top + chip_height(at),
    };
    out.shape(Shape::Panel {
        rect: chip,
        radius: pad,
        color: theme.card,
    });
    out.fit(
        &[tag],
        text.as_bytes(),
        chip.width(),
        (chip.left + chip.right) / 2,
        (chip.top + chip.bottom + usize::from(tag.cap)) / 2,
        Align::Center,
        theme.text,
    );
}
