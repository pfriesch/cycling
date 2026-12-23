//! Ride done: the saved ride as a treat, full screen until a key or a tap.
//! Under "Ride saved" stands the distance, then the time, climb, power and
//! heart rate, and at the foot its picture: the minutes in each power zone
//! as bars, or, without power, the route drawn from the GPS track with a
//! dot at the start.
//!
//! The picture's bars and route are placed once, when the screen's tree
//! puts the picture's box, and painted a row at a time under the tiles.
use crate::compose::data::Metric;
use crate::screens::ride::map::raster::{Cover, Stroke};
use core::fmt::Write;
use firmware_shell::rendering::font::{Align, Label, Line};
use tornante_domain::ride::breadcrumb::Crumb;
use tornante_domain::ride::zones::{POWER_ZONES, ZoneTime};
use tornante_draw::canvas::paint_bar;
use tornante_draw::chrome::{Rect, Row, paint_disc_over};
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::Tone;
use tornante_draw::theme::{LAYOUT, Theme};

const ROUTE_POINTS: usize = 40;
/// A track that spans less than this, metres, draws no route.
const ROUTE_MIN_M: f32 = 100.0;
/// The route's width, and the start dot's diameter and the ring of
/// background around it, in units.
const STROKE_UNITS: usize = 5;
const DOT_UNITS: usize = 14;
const RING_UNITS: usize = 3;
const SEAM_UNITS: usize = 4;
/// The bar of a zone the ride barely touched.
const LEAST_BAR_UNITS: usize = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Picture {
    Zones,
    Route,
    #[default]
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kept {
    /// The finish is queued, or its last samples are being written.
    #[default]
    Saving,
    Saved,
    /// On a journal that loses it at power-off until the phone has a copy.
    Unsynced,
    /// Storage failed at the end: what was written before is kept.
    Failed,
}

impl Kept {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Saving => "Saving ride",
            Self::Saved => "Ride saved",
            Self::Unsynced => "Sync to save",
            Self::Failed => "Not all saved",
        }
    }

    pub const TITLES: [&str; 4] = ["Saving ride", "Ride saved", "Sync to save", "Not all saved"];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stat {
    Distance,
    Moving,
    Climbed,
    Np,
    Heart,
}

impl Stat {
    pub const fn metric(self) -> Metric {
        match self {
            Self::Distance => Metric::Distance,
            Self::Moving => Metric::Moving,
            Self::Climbed => Metric::Ascent,
            Self::Np => Metric::NormalizedPower,
            Self::Heart => Metric::AvgHeart,
        }
    }

    pub const fn caption(self) -> &'static str {
        match self {
            Self::Distance => "",
            Self::Moving => "moving",
            Self::Climbed => "climbed",
            Self::Np => "NP",
            Self::Heart => "average",
        }
    }

    pub const fn tone(self) -> Tone {
        match self {
            Self::Np => Tone::Power,
            Self::Heart => Tone::Heart,
            Self::Distance | Self::Moving | Self::Climbed => Tone::Text,
        }
    }

    /// The number for `reading`, in the metric's base unit, and its unit:
    /// `42.7` km, `1:23` h, `412` m, `214` W; `--` without one.
    pub fn write(self, reading: Option<i32>, out: &mut Text<8>) -> &'static str {
        self.write_units(reading, crate::app::Units::Metric, out)
    }

    pub fn write_units(
        self,
        reading: Option<i32>,
        units: crate::app::Units,
        out: &mut Text<8>,
    ) -> &'static str {
        let unit = match self {
            Self::Distance => match units {
                crate::app::Units::Metric => "km",
                crate::app::Units::Imperial => "mi",
            },
            Self::Moving => "h",
            Self::Climbed => match units {
                crate::app::Units::Metric => "m",
                crate::app::Units::Imperial => "ft",
            },
            Self::Np => "W",
            Self::Heart => "bpm",
        };
        let _ = match reading.filter(|&reading| reading >= 0) {
            None => write!(out, "--"),
            Some(metres) if self == Self::Distance && metres < 100_000 => {
                let tenths = match units {
                    crate::app::Units::Metric => (metres + 50) / 100,
                    crate::app::Units::Imperial => {
                        ((metres as u64 * 10_000 + 804_672) / 1_609_344) as i32
                    }
                };
                write!(out, "{}.{}", tenths / 10, tenths % 10)
            }
            Some(metres) if self == Self::Distance => {
                let whole = match units {
                    crate::app::Units::Metric => (metres + 500) / 1000,
                    crate::app::Units::Imperial => {
                        ((metres as u64 * 100_000 + 804_672) / 1_609_344 / 1000) as i32
                    }
                };
                write!(out, "{whole}")
            }
            Some(seconds) if self == Self::Moving => {
                write!(out, "{}:{:02}", seconds / 3600, seconds / 60 % 60)
            }
            Some(metres) if self == Self::Climbed && units == crate::app::Units::Imperial => {
                let feet = (i64::from(metres.unsigned_abs()) * 328_084 + 50_000) / 100_000;
                write!(out, "{feet}")
            }
            Some(reading) => write!(out, "{reading}"),
        };
        unit
    }

    /// A text as wide as the number a ride most often writes, with its
    /// unit: a wider number takes a smaller face.
    pub const fn widest(self) -> (&'static str, &'static str) {
        match self {
            Self::Distance => ("99.9", "km"),
            Self::Moving => ("9:59", "h"),
            Self::Climbed => ("9999", "m"),
            Self::Np => ("999", "W"),
            Self::Heart => ("199", "bpm"),
        }
    }
}

#[derive(Clone)]
#[cfg_attr(not(target_os = "none"), derive(Debug))]
pub struct Done {
    kept: Kept,
    picture: Picture,
    /// Minutes in each power zone, Z1 first.
    minutes: [u16; POWER_ZONES],
    placed: Option<Rect>,
    strokes: heapless::Vec<Stroke, { ROUTE_POINTS - 1 }>,
    half: f32,
    /// The start dot and its ring, centre and radii in quarter pixels.
    start: (i32, i32, i32, i32),
    bars: heapless::Vec<Rect, POWER_ZONES>,
    /// Each bar's minutes over it and its zone under it.
    labels: heapless::Vec<Label<4>, { 2 * POWER_ZONES }>,
    radius: usize,
}

impl Done {
    pub const DEFAULT: Self = Self {
        kept: Kept::Saving,
        picture: Picture::None,
        minutes: [0; POWER_ZONES],
        placed: None,
        strokes: heapless::Vec::new(),
        half: 0.0,
        start: (0, 0, 0, 0),
        bars: heapless::Vec::new(),
        labels: heapless::Vec::new(),
        radius: 0,
    };
}

impl Default for Done {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl core::hash::Hash for Done {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        (self.kept, self.picture, self.minutes, self.placed).hash(state);
    }
}

impl Done {
    pub fn new(track: &[Crumb], time: &ZoneTime) -> Self {
        let picture = if time.power_ms.iter().any(|&ms| ms > 0) {
            Picture::Zones
        } else if Span::of(track).is_some_and(|span| span.larger_side() >= ROUTE_MIN_M) {
            Picture::Route
        } else {
            Picture::None
        };
        Self {
            picture,
            minutes: time
                .power_ms
                .map(|ms| u16::try_from((ms + 30_000) / 60_000).unwrap_or(u16::MAX)),
            ..Self::default()
        }
    }

    pub fn kept(&self) -> Kept {
        self.kept
    }

    pub fn keep(&mut self, kept: Kept) {
        self.kept = kept;
    }

    pub fn picture(&self) -> Picture {
        self.picture
    }

    pub fn place(&mut self, rect: Rect, track: &[Crumb], at: &Scaled) {
        if self.placed == Some(rect) {
            return;
        }
        self.placed = Some(rect);
        self.strokes.clear();
        self.bars.clear();
        self.labels.clear();
        match self.picture() {
            Picture::Route => self.place_route(rect, track, at),
            Picture::Zones => self.place_bars(rect, at),
            Picture::None => {}
        }
    }

    fn place_route(&mut self, rect: Rect, track: &[Crumb], at: &Scaled) {
        let Some(Span {
            west,
            south,
            east,
            north,
        }) = Span::of(track)
        else {
            return;
        };
        let (dot, ring) = (at.unit(DOT_UNITS), at.unit(RING_UNITS));
        let inset = (dot / 2 + ring) as f32;
        let (width, height) = (
            rect.width() as f32 - 2.0 * inset,
            rect.height() as f32 - 2.0 * inset,
        );
        let (across, up) = ((east - west).max(1.0), (north - south).max(1.0));
        let scale = (width / across).min(height / up);
        let left = rect.left as f32 + inset + (width - across * scale) / 2.0;
        let bottom = rect.bottom as f32 - inset - (height - up * scale) / 2.0;
        let point = |crumb: &Crumb| {
            (
                left + (crumb.east - west) * scale,
                bottom - (crumb.north - south) * scale,
            )
        };
        let step = track.len().div_ceil(ROUTE_POINTS - 1).max(1);
        let mut points = track.iter().step_by(step).chain(track.last()).map(point);
        let Some(first) = points.next() else {
            return;
        };
        let mut from = first;
        for to in points {
            let _ = self.strokes.push(Stroke::new(from, to));
            from = to;
        }
        self.half = at.unit(STROKE_UNITS) as f32 / 2.0;
        let quarter = |pixels: f32| (pixels * 4.0) as i32;
        self.start = (
            quarter(first.0),
            quarter(first.1),
            2 * dot as i32,
            2 * (dot + 2 * ring) as i32,
        );
    }

    fn place_bars(&mut self, rect: Rect, at: &Scaled) {
        let most = usize::from(self.minutes.into_iter().max().unwrap_or(0)).max(1);
        let (tag, gutter) = (
            at.face(LAYOUT.face.tag),
            at.unit(usize::from(LAYOUT.space.gutter)),
        );
        let (tight, seam) = (
            at.unit(usize::from(LAYOUT.space.tight)),
            at.unit(SEAM_UNITS),
        );
        self.radius = at.unit(usize::from(LAYOUT.radius.bar));
        let rect = Rect {
            bottom: rect.bottom - tight,
            ..rect
        };
        let (left, width) = (rect.left + gutter, rect.width() - 2 * gutter);
        let foot = rect.bottom - tag.fit_height() - tight;
        let tallest = foot.saturating_sub(rect.top + tag.fit_height() + 2 * tight);
        for (index, &minutes) in self.minutes.iter().enumerate() {
            let from = left + index * (width + seam) / POWER_ZONES;
            let to = left + (index + 1) * (width + seam) / POWER_ZONES - seam;
            let tall = (tallest * usize::from(minutes) / most).max(at.unit(LEAST_BAR_UNITS));
            let bar = Rect {
                left: from,
                top: foot - tall,
                right: to,
                bottom: foot,
            };
            let _ = self.bars.push(bar);
            let mut over = heapless::String::<4>::new();
            let _ = write!(over, "{}", minutes.min(999));
            let mut under = heapless::String::<4>::new();
            let _ = write!(under, "Z{}", index + 1);
            for (text, base) in [(over, bar.top - tight), (under, rect.bottom)] {
                let top = base - usize::from(tag.top) - usize::from(tag.cap);
                let line = Line::new(tag, text.as_bytes());
                let middle = (from + to) / 2;
                let _ = (self.labels).push(Label::new(line, middle, top, Align::Center, 0));
            }
        }
    }

    pub fn paint(&self, row: &mut Row, theme: &Theme) {
        if !self.strokes.is_empty() {
            let mut cover = Cover::new(row.y());
            for stroke in &self.strokes {
                cover.stroke(stroke, self.half);
            }
            cover.paint(row, theme.info);
            let (x, y, dot, ring) = self.start;
            paint_disc_over(row, (x, y, ring), theme.bg);
            paint_disc_over(row, (x, y, dot), theme.good);
        }
        for (index, &rect) in self.bars.iter().enumerate() {
            paint_bar(row, rect, self.radius, theme.zone(index as u8 + 1));
        }
        for (index, label) in self.labels.iter().enumerate() {
            let over = index % 2 == 0;
            let color = if over { theme.text } else { theme.sub };
            Label { color, ..*label }.paint(row);
        }
    }
}

/// The box around a track, metres east and north of its start.
struct Span {
    west: f32,
    south: f32,
    east: f32,
    north: f32,
}

impl Span {
    fn of(track: &[Crumb]) -> Option<Self> {
        let first = track.first()?;
        let start = Self {
            west: first.east,
            south: first.north,
            east: first.east,
            north: first.north,
        };
        Some(track.iter().fold(start, |span, crumb| Self {
            west: span.west.min(crumb.east),
            south: span.south.min(crumb.north),
            east: span.east.max(crumb.east),
            north: span.north.max(crumb.north),
        }))
    }

    fn larger_side(&self) -> f32 {
        (self.east - self.west).max(self.north - self.south)
    }
}
