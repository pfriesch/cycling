//! Three small readings in a row, each under its title: a climb's distance,
//! height and time to the top, or speed, power and the way left. A strip that follows the
//! road reads what the road there has: the climb ahead, the climb under way
//! or the ride's own height.
use super::field::Digits;
use super::{px, specs};
use crate::app::Units;
use crate::compose::data::{Data, Metric, Reads};
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use crate::screens::ride::climb::Stretch;
use firmware_shell::rendering::font::FaceRole;
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::{Align, Rect};
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::{LAYOUT, Tone};

pub struct StripTile;

/// One reading of a strip.
#[derive(Clone, Copy, Debug)]
pub struct Cell {
    title: &'static str,
    /// The title without its unit.
    short: &'static str,
    metric: Metric,
    digits: Digits,
    tone: Tone,
}

const fn cell([title, short]: [&'static str; 2], metric: Metric, digits: Digits) -> Cell {
    Cell {
        title,
        short,
        metric,
        digits,
        tone: Tone::Text,
    }
}

const fn toned(
    [title, short]: [&'static str; 2],
    metric: Metric,
    digits: Digits,
    tone: Tone,
) -> Cell {
    Cell {
        title,
        short,
        metric,
        digits,
        tone,
    }
}

type Cells = [Cell; 3];

#[derive(Debug)]
pub struct Spec {
    pub name: &'static str,
    /// On a course's climb, before one, on the barometer's, and elsewhere.
    on: Cells,
    before: Cells,
    climb: Cells,
    flat: Cells,
    /// The middle number, which leads, and its face.
    middle: FaceRole,
    /// The band takes the grade's steepness on a climb, and rules stand
    /// between the cells of one that does not follow the road.
    filled: bool,
    ruled: bool,
}

impl Spec {
    pub const fn label(&self) -> &'static str {
        self.name
    }

    /// What the strip reads, with a road ahead or without.
    pub fn metrics(&self) -> impl Iterator<Item = Metric> {
        self.on.iter().chain(&self.flat).map(|cell| cell.metric)
    }

    fn cells(&self, data: &dyn Data) -> &Cells {
        match data.road().map(|road| road.stretch) {
            Some(Stretch::Course) if data.climb_starts_in().is_some() => &self.before,
            Some(Stretch::Course) => &self.on,
            Some(Stretch::Climb) => &self.climb,
            Some(Stretch::Flat) | None => &self.flat,
        }
    }
}

const TO_TOP: Cell = cell(["KM TO TOP", "TO TOP"], Metric::ToTop, Digits::Km);
const UP: Cell = cell(["M UP", "M UP"], Metric::UpToGo, Digits::Metric);
const LENGTH: Cell = cell(["LENGTH KM", "LENGTH"], Metric::ClimbDistance, Digits::Km);
const HEIGHT: Cell = cell(["HEIGHT M", "HEIGHT"], Metric::ClimbGain, Digits::Metric);
const RATE: Cell = cell(["M/H", "M/H"], Metric::ClimbRate, Digits::Metric);
const ALTITUDE: Cell = cell(["ALT M", "ALT"], Metric::Altitude, Digits::Metric);
const ASCENT: Cell = cell(["UP M", "UP"], Metric::Ascent, Digits::Upto(9_999));
const GRADE: Cell = cell(["GRADE", "GRADE"], Metric::Grade, Digits::Grade);
const WHOLE: Cells = [
    cell(["LENGTH KM", "LENGTH"], Metric::ClimbLength, Digits::Km),
    cell(["AVG", "AVG"], Metric::ClimbGrade, Digits::Grade),
    cell(["HEIGHT M", "HEIGHT"], Metric::ClimbHeight, Digits::Metric),
];
const TOP_IN: Cell = cell(["TOP IN", "TOP IN"], Metric::TopIn, Digits::Metric);
const FOOT: Cells = [
    toned(["KM/H", "KM/H"], Metric::Speed, Digits::Metric, Tone::Speed),
    toned(["W 3S", "W 3S"], Metric::Power, Digits::Metric, Tone::Power),
    cell(["TO GO", "TO GO"], Metric::ToGo, Digits::Km),
];

specs! {
    /// A row of three readings.
    pub enum Strip: Spec {
        Climb = 0 => Spec {
            name: "CLIMB",
            on: [TO_TOP, UP, TOP_IN],
            before: WHOLE,
            climb: [LENGTH, RATE, HEIGHT],
            flat: [ALTITUDE, RATE, ASCENT],
            middle: LAYOUT.face.digits_small,
            filled: false,
            ruled: false,
        },
        ClimbMap = 1 => Spec {
            name: "CLIMB MAP",
            on: [TO_TOP, GRADE, UP],
            before: WHOLE,
            climb: [LENGTH, GRADE, HEIGHT],
            flat: [ALTITUDE, GRADE, ASCENT],
            middle: LAYOUT.face.digits_mid,
            filled: true,
            ruled: false,
        },
        Map = 2 => Spec {
            name: "MAP",
            on: FOOT,
            before: FOOT,
            climb: FOOT,
            flat: FOOT,
            middle: LAYOUT.face.digits_small,
            filled: false,
            ruled: true,
        },
    }
}

fn height(spec: &Spec, at: &Scaled) -> usize {
    let space = &LAYOUT.space;
    2 * px(at, space.gap)
        + at.face(LAYOUT.face.tag).fit_height()
        + px(at, space.tight)
        + at.face(spec.middle).fit_height()
}

/// The look whose titles leave out their units: beside a radar on a small
/// panel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Named {
    Fully,
    Shortly,
}

impl Cell {
    fn titled(&self, named: Named) -> &'static str {
        match named {
            Named::Fully => self.title,
            Named::Shortly => self.short,
        }
    }
}

/// The columns the three cells need for every title and reading they show,
/// margins included: equal ones between rules.
fn columns(spec: &Spec, named: Named, at: &Scaled) -> [usize; 3] {
    let (tag, least) = (at.face(LAYOUT.face.tag), at.face(LAYOUT.face.summary));
    let cell = |index: usize| {
        [&spec.on, &spec.before, &spec.climb, &spec.flat]
            .into_iter()
            .map(|cells| {
                let cell = &cells[index];
                let (low, high) = cell.metric.ends();
                [None, Some(low), Some(high), cell.metric.turn()]
                    .into_iter()
                    .map(|value| {
                        let mut text = Text::<12>::new();
                        cell.digits
                            .write(cell.metric, value, Units::Metric, &mut text);
                        least.fit_width(text.as_bytes())
                    })
                    .fold(tag.fit_width(cell.titled(named).as_bytes()), usize::max)
            })
            .fold(0, usize::max)
    };
    let widths = [cell(0), cell(1), cell(2)];
    let (gutter, gap) = (px(at, LAYOUT.space.gutter), px(at, LAYOUT.space.tight));
    if spec.ruled {
        return [gutter + widths[0].max(widths[1]).max(widths[2]); 3];
    }
    [
        gutter + widths[0],
        gap + widths[1] + gap,
        widths[2] + gutter,
    ]
}

impl Tile for StripTile {
    type Arg = Strip;
    const NAME: &'static str = "strip";

    fn reads(strip: Strip) -> Option<Reads> {
        Some(Reads::Strip(strip))
    }

    fn forms(strip: Strip, at: &Scaled) -> Forms {
        let spec = strip.spec();
        let form = |named| Form {
            width: columns(spec, named, at).into_iter().sum::<usize>() as u16,
            height: height(spec, at) as u16,
            shapes: u8::from(spec.filled) + 2 * u8::from(spec.ruled),
            runs: 6,
        };
        forms(&[form(Named::Fully), form(Named::Shortly)])
    }

    fn prepare(strip: Strip, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let spec = strip.spec();
        let theme = data.theme();
        let space = &LAYOUT.space;
        let rect = placed.rect.rect();
        let (gutter, gap) = (px(at, space.gutter), px(at, space.gap));
        let tag_face = at.face(LAYOUT.face.tag);
        let small = at.face(LAYOUT.face.digits_small);
        let before = data.climb_starts_in().is_some();
        let mut inks = None;
        if spec.filled {
            let steep = data.metric(Metric::Grade).filter(|_| !before);
            let (fill, ink) =
                steep.map_or((theme.raised, theme.text), |tenths| theme.steep(tenths));
            out.shape(Shape::Panel {
                rect,
                radius: 0,
                color: fill,
            });
            inks = steep.map(|_| ink);
        }
        let named = if placed.form == 0 {
            Named::Fully
        } else {
            Named::Shortly
        };
        let needs = columns(spec, named, at);
        let spare = rect.width().saturating_sub(needs.iter().sum()) / 3;
        let mut left = rect.left;
        let (title_base, base) = (rect.top + gap + tag_face.fit_height(), rect.bottom - gap);
        for (index, cell) in spec.cells(data).iter().enumerate() {
            let column = needs[index] + spare;
            let (x, align, width) = if spec.ruled {
                if index > 0 {
                    out.shape(Shape::Bar {
                        rect: Rect {
                            left,
                            right: left + px(at, space.rule).max(1),
                            ..rect
                        },
                        radius: 0,
                        color: theme.rule,
                    });
                }
                (left + gutter, Align::Left, column - gutter)
            } else {
                match index {
                    0 => (left + gutter, Align::Left, column - gutter),
                    1 => (left + column / 2, Align::Center, column),
                    _ => (rect.right - gutter, Align::Right, column - gutter),
                }
            };
            let tone = theme.tone(cell.tone);
            let caption = match (inks, cell.tone) {
                (Some(ink), _) => ink,
                (None, Tone::Text) if !spec.ruled => theme.sub,
                (None, _) => tone,
            };
            out.fit(
                &[tag_face],
                cell.titled(named).as_bytes(),
                width,
                x,
                title_base,
                align,
                caption,
            );
            let mut text = Text::<12>::new();
            cell.digits.write(
                cell.metric,
                data.metric(cell.metric),
                Units::Metric,
                &mut text,
            );
            let face = if index == 1 {
                at.face(spec.middle)
            } else {
                small
            };
            out.fit(
                &[face, small, at.face(LAYOUT.face.summary)],
                text.as_bytes(),
                width,
                x,
                base,
                align,
                inks.unwrap_or(tone),
            );
            left += column;
        }
    }
}
