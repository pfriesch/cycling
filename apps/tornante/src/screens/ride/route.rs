//! A segment's route on its page: the whole line, north up, each stretch in
//! its steepness, dimmed behind the rider. Projected once a frame and
//! painted row by row; the route tile puts the markers over it.
use super::climb::{BEHIND_COVERAGE, zone};
use crate::compose::data::Data;
use crate::screens::workout::View;
use firmware_shell::rendering::font::blend;
use tornante_domain::ride::climb::Steepness;
use tornante_domain::ride::geo::Frame as Ground;
use tornante_domain::ride::segment::{POINTS, Segment};
use tornante_draw::chrome::{Rect, Row, mix};
use tornante_draw::theme::{LAYOUT, Theme};

/// A place in quarter pixels of the panel.
type Place = (i32, i32);

/// A point of the route: its place in quarter pixels, and in the bits over
/// the column the steepness of the stretch that starts there.
#[derive(Clone, Copy, Hash)]
struct Dot(u16, u16);

const COLUMN_BITS: u32 = 13;
const _: () = assert!(
    4 * super::largest!(tornante_draw::limits::PANELS, |at| at.panel.width) < 1 << COLUMN_BITS
);

impl Dot {
    const EMPTY: Self = Self(0, 0);

    fn new((x, y): Place, steepness: Steepness) -> Self {
        Self(x as u16 | (steepness as u16) << COLUMN_BITS, y as u16)
    }

    fn place(self) -> Place {
        (
            i32::from(self.0 & ((1 << COLUMN_BITS) - 1)),
            i32::from(self.1),
        )
    }

    fn steepness(self) -> usize {
        usize::from(self.0 >> COLUMN_BITS)
    }
}

/// What the route precomputes for one frame. Its rows hash what they paint:
/// the markers are the canvas's.
#[derive(Clone, Hash)]
pub struct Route {
    rect: Rect,
    dots: [Dot; POINTS],
    len: u8,
    /// The stretch the rider is on, and where.
    ridden: Option<(u8, Place)>,
    best: Option<Place>,
    ahead: [u16; 6],
    behind: [u16; 6],
    /// Half the line's width, in quarter pixels.
    half: u8,
}

impl Route {
    pub const EMPTY: Self = Self {
        rect: Rect::EMPTY,
        dots: [Dot::EMPTY; POINTS],
        len: 0,
        ridden: None,
        best: None,
        ahead: [0; 6],
        behind: [0; 6],
        half: 0,
    };

    fn dots(&self) -> &[Dot] {
        &self.dots[..usize::from(self.len)]
    }

    pub fn start(&self) -> Option<Place> {
        self.dots().first().map(|dot| dot.place())
    }

    pub fn finish(&self) -> Option<Place> {
        self.dots().last().map(|dot| dot.place())
    }

    pub fn rider(&self) -> Option<Place> {
        self.ridden.map(|(_, place)| place)
    }

    pub fn best(&self) -> Option<Place> {
        self.best
    }

    /// The stretch and the place `along_mm` down the segment.
    fn at(&self, segment: &Segment, along_mm: u32) -> Option<(u8, Place)> {
        let points = segment.points();
        let after = points
            .partition_point(|point| point.along_mm <= along_mm)
            .clamp(1, points.len().max(2) - 1);
        let (a, b) = (points.get(after - 1)?, points.get(after)?);
        let (from, to) = (
            self.dots().get(after - 1)?.place(),
            self.dots().get(after)?.place(),
        );
        let run = i64::from(b.along_mm - a.along_mm).max(1);
        let into = i64::from(along_mm.saturating_sub(a.along_mm)).min(run);
        let between = |from: i32, to: i32| from + (i64::from(to - from) * into / run) as i32;
        Some((
            (after - 1) as u8,
            (between(from.0, to.0), between(from.1, to.1)),
        ))
    }

    /// Every stretch in the order ridden, the one under the rider in two.
    fn stretches(&self) -> impl Iterator<Item = (Place, Place, u16)> {
        let ridden = self.ridden;
        self.dots()
            .windows(2)
            .enumerate()
            .flat_map(move |(index, pair)| {
                let (from, to) = (pair[0].place(), pair[1].place());
                let band = pair[0].steepness();
                let (ahead, behind) = (self.ahead[band], self.behind[band]);
                let (first, second) = match ridden {
                    Some((on, at)) if usize::from(on) == index => {
                        ((from, at, behind), Some((at, to, ahead)))
                    }
                    Some((on, _)) if usize::from(on) > index => ((from, to, behind), None),
                    _ => ((from, to, ahead), None),
                };
                core::iter::once(first).chain(second)
            })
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

/// The route of the segment `view` shows, as large as fits in `rect`.
#[inline(never)]
pub(super) fn route(view: &View, rect: Rect) -> Route {
    let mut route = Route::EMPTY;
    let Some(race) = view.segment() else {
        return route;
    };
    let at = &view.device.scaled;
    let theme: &Theme = view.theme();
    let points = race.segment.points();
    let Some(first) = points.first() else {
        return route;
    };
    let ground = Ground::at((first.lat_e7, first.lon_e7));
    let place = |index: usize| ground.place(points[index].lat_e7, points[index].lon_e7);
    let (mut low, mut high) = ((0.0f32, 0.0f32), (0.0f32, 0.0f32));
    for (east, north) in (0..points.len()).map(place) {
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
    for (index, dot) in route.dots.iter_mut().enumerate().take(points.len()) {
        let (east, north) = place(index);
        let x = middle.0 + (east - centre.0) * scale;
        let y = middle.1 - (north - centre.1) * scale;
        let next = points.get(index + 1).unwrap_or(&points[index]);
        let halfway = points[index].along_mm.midpoint(next.along_mm);
        *dot = Dot::new((x as i32, y as i32), race.segment.steepness(halfway));
    }
    route.rect = rect;
    route.len = points.len() as u8;
    route.half = (3 * at.unit(usize::from(LAYOUT.space.stroke)) + 3) as u8;
    route.ahead = Steepness::ALL.map(|steepness| theme.zone[zone(steepness)]);
    route.behind = route
        .ahead
        .map(|color| mix(color, theme.bg, BEHIND_COVERAGE));
    let (ridden, best) = race.places();
    route.ridden = ridden.and_then(|mm| route.at(race.segment, mm));
    route.best = best.and_then(|mm| Some(route.at(race.segment, mm)?.1));
    route
}

pub(super) fn parts(route: &Route, parts: &mut firmware_shell::shell::Parts) {
    parts.add(route.rect.top..route.rect.bottom, route);
}

pub(super) fn paint(route: &Route, row: &mut Row) {
    let y = row.y();
    if !(route.rect.top..route.rect.bottom).contains(&y) {
        return;
    }
    for (from, to, color) in route.stretches() {
        let Some(columns) = route.columns(from, to, y) else {
            continue;
        };
        let ink = row.ink(color);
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
    (route.stretches()).fold(under, |under, (from, to, color)| {
        let on = (route.columns(from, to, y)).is_some_and(|columns| columns.contains(&x));
        match on.then(|| route.coverage(from, to, x, y)) {
            None | Some(0) => under,
            Some(coverage) => blend(look.ink(color), under, coverage),
        }
    })
}
