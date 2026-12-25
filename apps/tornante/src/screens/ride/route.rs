//! A segment's route on its page: the whole line, north up, each stretch in
//! its steepness, dimmed behind the rider. Projected once a frame and
//! painted row by row; the route tile puts the markers over it.
use super::climb::{BEHIND_COVERAGE, zone};
use crate::compose::data::Data;
use crate::screens::workout::View;
use firmware_shell::rendering::font::blend;
use tornante_domain::ride::climb::Steepness;
use tornante_domain::ride::geo::Frame as Ground;
use tornante_domain::ride::segment::{Point, Segment};
use tornante_draw::chrome::{Rect, Row, mix};
use tornante_draw::theme::{LAYOUT, Theme};

/// A place in quarter pixels of the panel.
type Place = (i32, i32);

/// What the route precomputes for one frame: how the segment's points fall
/// on the panel. The points stay the segment's, since `View` lives on the
/// main stack and has no room for a copy of them.
#[derive(Clone)]
pub struct Route<'a> {
    rect: Rect,
    segment: &'a Segment,
    ground: Ground,
    /// Quarter pixels to the metre.
    scale: f32,
    /// The quarter pixel the ground's origin falls on.
    origin: (f32, f32),
    /// The stretch the rider is on, and where.
    ridden: Option<(u8, Place)>,
    best: Option<Place>,
    ahead: [u16; 6],
    behind: [u16; 6],
    /// Half the line's width, in quarter pixels.
    half: u8,
}

/// The route's rows hash what they paint: the markers are the canvas's.
impl core::hash::Hash for Route<'_> {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.rect.hash(state);
        self.half.hash(state);
        for (from, to, index, ahead) in self.stretches() {
            (from, to, self.color(index, ahead)).hash(state);
        }
    }
}

impl<'a> Route<'a> {
    fn points(&self) -> &'a [Point] {
        self.segment.points()
    }

    fn place(&self, point: &Point) -> Place {
        let (east, north) = self.ground.place(point.lat_e7, point.lon_e7);
        (
            (self.origin.0 + east * self.scale) as i32,
            (self.origin.1 - north * self.scale) as i32,
        )
    }

    pub fn start(&self) -> Option<Place> {
        self.points().first().map(|point| self.place(point))
    }

    pub fn finish(&self) -> Option<Place> {
        self.points().last().map(|point| self.place(point))
    }

    pub fn rider(&self) -> Option<Place> {
        self.ridden.map(|(_, place)| place)
    }

    pub fn best(&self) -> Option<Place> {
        self.best
    }

    /// The stretch and the place `along_mm` down the segment.
    fn at(&self, along_mm: u32) -> Option<(u8, Place)> {
        let points = self.points();
        let after = points
            .partition_point(|point| point.along_mm <= along_mm)
            .clamp(1, points.len().max(2) - 1);
        let (a, b) = (points.get(after - 1)?, points.get(after)?);
        let (from, to) = (self.place(a), self.place(b));
        let run = i64::from(b.along_mm - a.along_mm).max(1);
        let into = i64::from(along_mm.saturating_sub(a.along_mm)).min(run);
        let between = |from: i32, to: i32| from + (i64::from(to - from) * into / run) as i32;
        Some((
            (after - 1) as u8,
            (between(from.0, to.0), between(from.1, to.1)),
        ))
    }

    /// Every stretch in the order ridden, by its index and whether it is
    /// still ahead; the one under the rider in two.
    fn stretches(&self) -> impl Iterator<Item = (Place, Place, usize, bool)> {
        let points = self.points();
        let mut from = self.start().unwrap_or_default();
        let ends = points.iter().skip(1).enumerate();
        ends.flat_map(move |(index, end)| {
            let to = self.place(end);
            let start = core::mem::replace(&mut from, to);
            let (first, second) = match self.ridden {
                Some((on, at)) if usize::from(on) == index => {
                    ((start, at, index, false), Some((at, to, index, true)))
                }
                Some((on, _)) => ((start, to, index, index > usize::from(on)), None),
                None => ((start, to, index, true), None),
            };
            core::iter::once(first).chain(second)
        })
    }

    /// The colour of the stretch `index`: its steepness halfway along.
    fn color(&self, index: usize, ahead: bool) -> u16 {
        let points = self.points();
        let halfway = points[index].along_mm.midpoint(points[index + 1].along_mm);
        let band = self.segment.steepness(halfway) as usize;
        if ahead {
            self.ahead[band]
        } else {
            self.behind[band]
        }
    }

    /// The panel's columns a stretch can reach on row `y`.
    fn columns(&self, from: Place, to: Place, y: usize) -> Option<core::ops::Range<usize>> {
        let reach = i32::from(self.half) + 4;
        let row = 4 * y as i32 + 2;
        if row < from.1.min(to.1) - reach || row > from.1.max(to.1) + reach {
            return None;
        }
        let left = ((from.0.min(to.0) - reach) / 4).max(self.rect.left as i32) as usize;
        let right = ((from.0.max(to.0) + reach) / 4 + 1).max(0) as usize;
        let right = right.min(self.rect.right);
        (left < right).then_some(left..right)
    }

    /// How much of the pixel the line from `from` to `to` covers, of 15.
    fn coverage(&self, from: Place, to: Place, x: usize, y: usize) -> u8 {
        let point = |place: Place| (place.0 as f32, place.1 as f32);
        let ((ax, ay), (bx, by)) = (point(from), point(to));
        let (px, py) = (4.0 * x as f32 + 2.0 - ax, 4.0 * y as f32 + 2.0 - ay);
        let (dx, dy) = (bx - ax, by - ay);
        let square = dx * dx + dy * dy;
        let share = if square > 0.0 {
            ((px * dx + py * dy) / square).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (ox, oy) = (px - dx * share, py - dy * share);
        let off = libm::sqrtf(ox * ox + oy * oy);
        // A pixel is four quarters wide: half of it either side of the edge.
        let inside = (f32::from(self.half) + 2.0 - off) / 4.0;
        (inside.clamp(0.0, 1.0) * 15.0 + 0.5) as u8
    }
}

/// The route of the segment `view` shows, as large as fits in `rect`; none
/// without a segment.
#[inline(never)]
pub(super) fn route<'a>(view: &View<'a>, rect: Rect) -> Option<Route<'a>> {
    let race = view.segment()?;
    let at = &view.device.scaled;
    let theme: &Theme = view.theme();
    let points = race.segment.points();
    let first = points.first()?;
    let ground = Ground::at((first.lat_e7, first.lon_e7));
    let (mut low, mut high) = ((0.0f32, 0.0f32), (0.0f32, 0.0f32));
    for point in points {
        let (east, north) = ground.place(point.lat_e7, point.lon_e7);
        low = (low.0.min(east), low.1.min(north));
        high = (high.0.max(east), high.1.max(north));
    }
    // The largest marker stays inside the box at either end of the line.
    let pad = 2 * at.unit(usize::from(LAYOUT.space.marker)).div_ceil(4)
        + at.unit(usize::from(LAYOUT.space.stroke))
        + 1;
    let room = |span: usize| 4.0 * span.saturating_sub(2 * pad) as f32;
    let scale = (room(rect.width()) / (high.0 - low.0).max(1.0))
        .min(room(rect.height()) / (high.1 - low.1).max(1.0));
    let middle = (
        2.0 * (rect.left + rect.right) as f32,
        2.0 * (rect.top + rect.bottom) as f32,
    );
    let centre = ((low.0 + high.0) / 2.0, (low.1 + high.1) / 2.0);
    let ahead = Steepness::ALL.map(|steepness| theme.zone[zone(steepness)]);
    let mut route = Route {
        rect,
        segment: race.segment,
        ground,
        scale,
        origin: (middle.0 - centre.0 * scale, middle.1 + centre.1 * scale),
        ridden: None,
        best: None,
        ahead,
        behind: ahead.map(|color| mix(color, theme.bg, BEHIND_COVERAGE)),
        half: (3 * at.unit(usize::from(LAYOUT.space.stroke)) + 3) as u8,
    };
    let (ridden, best) = race.places();
    route.ridden = ridden.and_then(|mm| route.at(mm));
    route.best = best.and_then(|mm| Some(route.at(mm)?.1));
    Some(route)
}

pub(super) fn parts(route: &Route, parts: &mut firmware_shell::shell::Parts) {
    parts.add(route.rect.top..route.rect.bottom, route);
}

pub(super) fn paint(route: &Route, row: &mut Row) {
    let y = row.y();
    if !(route.rect.top..route.rect.bottom).contains(&y) {
        return;
    }
    for (from, to, index, ahead) in route.stretches() {
        let Some(columns) = route.columns(from, to, y) else {
            continue;
        };
        let ink = row.ink(route.color(index, ahead));
        row.each_over(columns, |x, under| {
            let coverage = route.coverage(from, to, x, y);
            (coverage > 0).then(|| blend(ink, under, coverage))
        });
    }
}

/// What `paint` leaves at a pixel over `under`.
#[cfg(test)]
pub(super) fn pixel(
    route: &Route,
    look: tornante_draw::chrome::Look,
    (x, y): (usize, usize),
    under: tornante_draw::chrome::Shown,
) -> tornante_draw::chrome::Shown {
    if !(route.rect.top..route.rect.bottom).contains(&y) {
        return under;
    }
    (route.stretches()).fold(under, |under, (from, to, index, ahead)| {
        let on = (route.columns(from, to, y)).is_some_and(|columns| columns.contains(&x));
        match on.then(|| route.coverage(from, to, x, y)) {
            None | Some(0) => under,
            Some(coverage) => blend(look.ink(route.color(index, ahead)), under, coverage),
        }
    })
}
