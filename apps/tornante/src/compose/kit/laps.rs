//! The last laps as a table: number, time, average watts and heart rate,
//! newest first, as many as the box holds.
use super::px;
use crate::compose::data::{Data, Metric};
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use crate::screens::ride::laps::LISTED;
use tornante_draw::canvas::Canvas;
use tornante_draw::chrome::Align;
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::LAYOUT;

pub struct Laps;

const COLUMNS: usize = 4;
const TITLES: [&[u8]; COLUMNS] = [b"LAP", b"TIME", b"W", b"BPM"];

fn head(at: &Scaled) -> usize {
    px(at, LAYOUT.space.gap) + at.face(LAYOUT.face.tag).fit_height()
}

fn row(at: &Scaled) -> usize {
    at.face(LAYOUT.face.line).fit_height() + px(at, LAYOUT.space.gap)
}

/// The columns' widths, each as wide as its title and its widest reading.
fn columns(at: &Scaled) -> [usize; COLUMNS] {
    let (tag, line) = (at.face(LAYOUT.face.tag), at.face(LAYOUT.face.line));
    let widest: [&[u8]; COLUMNS] = [b"888", b"8:88:88", b"8888", b"888"];
    let mut widths = [0; COLUMNS];
    for (index, width) in widths.iter_mut().enumerate() {
        *width = (tag.fit_width(TITLES[index])).max(line.fit_width(widest[index]));
    }
    widths
}

impl Tile for Laps {
    type Arg = ();
    const NAME: &'static str = "laps";

    fn forms((): (), at: &Scaled) -> Forms {
        let face = at.face(LAYOUT.face.line);
        let words = columns(at).into_iter().sum::<usize>() + face.fit_width(b" ");
        forms(&[Form {
            width: (2 * px(at, LAYOUT.space.gutter) + words) as u16,
            height: (head(at) + row(at)) as u16,
            shapes: 0,
            runs: (COLUMNS * (1 + LISTED)) as u8,
        }])
    }

    fn prepare((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let theme = data.theme();
        let rect = placed.rect.rect();
        let gutter = px(at, LAYOUT.space.gutter);
        let (left, right) = (rect.left + gutter, rect.right - gutter);
        let width = right - left;
        // The columns share what their readings leave.
        let needs = columns(at);
        let spare = width.saturating_sub(needs.iter().sum()) / (COLUMNS - 1);
        let second = left + needs[0] + spare + needs[1];
        let columns = [
            (left, Align::Left),
            (second, Align::Right),
            (second + spare + needs[2], Align::Right),
            (right, Align::Right),
        ];
        let tag = at.face(LAYOUT.face.tag);
        let base = rect.top + head(at);
        for (title, (x, align)) in TITLES.into_iter().zip(columns) {
            out.fit(&[tag], title, width, x, base, align, theme.sub);
        }
        let rows = (rect.bottom.saturating_sub(base) / row(at)).min(LISTED);
        let Some(laps) = data.laps() else {
            return;
        };
        let line = at.face(LAYOUT.face.line);
        for (index, lap) in laps.done().iter().take(rows).enumerate() {
            let cells = [
                (Metric::Cadence, Some(i32::from(lap.number)), theme.sub),
                (
                    Metric::LapTime,
                    Some(i32::try_from(lap.secs).unwrap_or(i32::MAX)),
                    theme.text,
                ),
                (Metric::LapPower, lap.watts.map(i32::from), theme.power),
                (Metric::AvgHeart, lap.bpm.map(i32::from), theme.heart),
            ];
            let base = base + (index + 1) * row(at);
            for ((metric, value, color), (x, align)) in cells.into_iter().zip(columns) {
                let mut text = Text::<12>::new();
                metric.write(value, &mut text);
                out.fit(&[line, tag], text.as_bytes(), width, x, base, align, color);
            }
        }
    }
}
