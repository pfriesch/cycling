//! The glance strip: speed, heart rate, power and the nearest vehicle in one
//! line along a ride page's foot, the same on every page. It is no tile of
//! the page's tree, which is laid out in the room above it, so the rider's
//! own pages take it too. Nor does it draw on the page's canvas, which a page
//! may fill: it keeps the readings and lays them out as it paints them.
use super::field::{Digits, blend};
use super::px;
use crate::app::Units;
use crate::compose::data::{Data, Effort, Metric, Vehicle};
use core::fmt::Write;
use core::ops::Range;
use firmware_shell::rendering::font::Line;
use tornante_draw::canvas::{Run, on_baseline};
use tornante_draw::chrome::{Align, Row};
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::{LAYOUT, Theme, Tone};

/// The strip's height, its rule included.
pub const UNITS: usize = 23;

const READINGS: [(Metric, &str, &str, Tone, Option<Effort>); 3] = [
    (Metric::Speed, "88.8", "KM/H", Tone::Speed, None),
    (
        Metric::Heart,
        "888",
        "BPM",
        Tone::Heart,
        Some(Effort::Heart),
    ),
    (Metric::Power, "8888", "W", Tone::Power, Some(Effort::Power)),
];

/// The radar sees no vehicle.
const CLEAR: &str = "CLEAR";

#[derive(Clone, Hash)]
struct Reading {
    number: heapless::String<5>,
    unit: &'static str,
    /// The widest number and unit its cell takes.
    widest: (&'static str, &'static str),
    ink: u16,
    unit_ink: u16,
    /// The cell's colour while the rider's zones blend.
    fill: Option<u16>,
}

#[derive(Clone, Hash)]
pub struct Strip {
    /// The last is the radar's, there while one is paired.
    readings: heapless::Vec<Reading, 4>,
    foot: usize,
    theme: &'static Theme,
}

impl Strip {
    /// The strip in the bottom `foot` rows.
    #[inline(never)]
    pub fn new(foot: usize, data: &dyn Data) -> Self {
        let theme = data.theme();
        let mut readings = heapless::Vec::new();
        let vehicle = data.vehicle();
        for (metric, widest, unit, tone, effort) in READINGS {
            let unit = beside(vehicle.is_some(), unit);
            let mut text = Text::<12>::new();
            Digits::Metric.write(metric, data.metric(metric), Units::Metric, &mut text);
            let mut number = heapless::String::new();
            let _ = number.push_str(text.as_str());
            let filled = effort.and_then(|effort| blend(effort, data));
            let (ink, unit_ink) = match filled {
                Some((_, ink)) => (ink, ink),
                None => (theme.tone(tone), theme.sub),
            };
            let widest = (widest, unit);
            let _ = readings.push(Reading {
                number,
                unit,
                widest,
                ink,
                unit_ink,
                fill: filled.map(|(fill, _)| fill),
            });
        }
        if let Some(vehicle) = vehicle {
            let mut number = heapless::String::new();
            let (unit, tone) = match vehicle {
                Vehicle::None => (CLEAR, Tone::Good),
                Vehicle::Behind { metres, close } => {
                    let _ = write!(number, "{}", metres.min(999));
                    ("M", if close { Tone::Bad } else { Tone::Warn })
                }
            };
            let ink = theme.tone(tone);
            let widest = ("888", "M");
            let _ = readings.push(Reading {
                number,
                unit,
                widest,
                ink,
                unit_ink: theme.sub,
                fill: None,
            });
        }
        Self {
            readings,
            foot,
            theme,
        }
    }

    pub const fn rows(&self, at: &Scaled) -> Range<usize> {
        at.panel.height - self.foot..at.panel.height
    }

    fn rule(&self, at: &Scaled) -> Range<usize> {
        let top = self.rows(at).start;
        top..top + px(at, LAYOUT.space.rule).max(1)
    }

    pub fn paint(&self, row: &mut Row, at: &Scaled) {
        if self.rule(at).contains(&row.y()) {
            row.span(0..at.panel.width, self.theme.rule);
        } else if self.rows(at).contains(&row.y()) {
            for (index, reading) in self.readings.iter().enumerate() {
                if let Some(fill) = reading.fill {
                    row.span(self.cell(index, at), fill);
                }
                for run in self.runs(index, at).into_iter().flatten() {
                    run.paint(row);
                }
            }
        }
    }

    /// The columns of a reading's cell. Each is as wide as its widest
    /// reading, so no number moves its neighbours, and they share what is
    /// left of the panel.
    fn cell(&self, index: usize, at: &Scaled) -> Range<usize> {
        let widths = || {
            self.readings
                .iter()
                .map(|it| wide(at, it.widest).max(wide(at, ("", CLEAR))))
        };
        let spare = at.panel.width.saturating_sub(widths().sum());
        let count = self.readings.len();
        let start = |index: usize| widths().take(index).sum::<usize>() + spare * index / count;
        start(index)..start(index + 1)
    }

    /// A number and its unit after it, the two centred in their cell.
    fn runs(&self, index: usize, at: &Scaled) -> [Option<Run>; 2] {
        let Reading {
            number,
            unit,
            ink,
            unit_ink,
            ..
        } = &self.readings[index];
        let (digits, tag) = (at.face(LAYOUT.face.line), at.face(LAYOUT.face.tag));
        let cell = self.cell(index, at);
        let room = cell.end - cell.start;
        let left = cell.start + room.saturating_sub(wide(at, (number, unit))) / 2;
        let before = lead(at, number);
        let (number, unit) = (number.as_bytes(), unit.as_bytes());
        let rows = self.rows(at);
        let base = usize::midpoint(rows.start, rows.end) + usize::from(digits.cap) / 2 + 1;
        let run = |face, text, x: usize, color| {
            let line = Line::fit(&[face], text, cell.end.saturating_sub(x));
            on_baseline(line, x, base, Align::Left, color)
        };
        let alone = number.is_empty();
        let color = if alone { *ink } else { *unit_ink };
        [
            (!alone).then(|| run(digits, number, left, *ink)),
            (!unit.is_empty()).then(|| run(tag, unit, left + before, color)),
        ]
    }

    #[cfg(test)]
    pub fn pixel(
        &self,
        at: &Scaled,
        x: usize,
        y: usize,
        under: tornante_draw::chrome::Shown,
    ) -> tornante_draw::chrome::Shown {
        use tornante_draw::chrome::{Look, Shown};
        if self.rule(at).contains(&y) {
            return Shown(self.theme.rule);
        }
        let under = (0..self.readings.len())
            .filter(|&index| self.rows(at).contains(&y) && self.cell(index, at).contains(&x))
            .find_map(|index| self.readings[index].fill)
            .map_or(under, Shown);
        let runs = (0..self.readings.len()).flat_map(|index| self.runs(index, at));
        runs.flatten().fold(under, |color, run| {
            run.pixel(Look::PLAIN, x, y, color).unwrap_or(color)
        })
    }
}

/// A reading's unit. Beside the radar's cell there is no room for every unit,
/// and speed is the one number with a decimal.
fn beside(radar: bool, unit: &'static str) -> &'static str {
    if radar && unit == READINGS[0].2 {
        ""
    } else {
        unit
    }
}

/// The columns before a unit: its number and the gap after that.
fn lead(at: &Scaled, number: &str) -> usize {
    match at.face(LAYOUT.face.line).fit_width(number.as_bytes()) {
        0 => 0,
        wide => wide + px(at, LAYOUT.space.tight) / 2,
    }
}

fn wide(at: &Scaled, (number, unit): (&str, &str)) -> usize {
    lead(at, number) + at.face(LAYOUT.face.tag).fit_width(unit.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_widest_readings_fit_side_by_side_on_every_panel() {
        for device in tornante_draw::panels::ALL {
            let at = &device.scaled;
            let least = wide(at, ("", CLEAR));
            let sum = |radar| {
                let cells = READINGS.map(|(_, number, unit, ..)| {
                    wide(at, (number, beside(radar, unit))).max(least)
                });
                cells.iter().sum::<usize>()
            };
            let radar = wide(at, ("888", "M")).max(least);
            for (sum, cells) in [(sum(false), 3), (sum(true) + radar, 4)] {
                assert!(sum + 2 * cells <= at.panel.width, "{sum} on {at:?}");
            }
        }
    }
}
