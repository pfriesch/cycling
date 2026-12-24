//! A course's shape for a thumbnail: up to [`POINTS`] points chosen along
//! the course by shape, normalised to its longer side, with the route's
//! extents. The file is streamed in bounded memory, never held whole.
use super::{DecodeError, NAME, Point, decode_points};
use crate::ride::geo::{east_per_e7, metres};
use crate::ride::thin;

/// Points an outline keeps, start and end included.
pub const POINTS: usize = 64;
/// The most points after an anchor that one selected segment considers.
const WINDOW: usize = 96;
/// The shape tolerance, as a fraction of the route's longer side.
const TOLERANCE_DIV: f32 = 96.0;

/// A course's shape, normalised to its longer side and centred: from `0` to
/// `255`, x east, y south. `extents` are the route's width and height over
/// that longer side, each in 1/65535ths of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Outline {
    len: u8,
    points: [(u8, u8); POINTS],
    extents: (u16, u16),
}

impl Outline {
    /// An outline of `points`, with the extents read from their span; none
    /// without at least two points or with more than [`POINTS`].
    pub fn new(points: &[(u8, u8)]) -> Option<Self> {
        let (mut min_x, mut max_x) = (u8::MAX, u8::MIN);
        let (mut min_y, mut max_y) = (u8::MAX, u8::MIN);
        for &(x, y) in points {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        let (ex, ey) = (max_x - min_x, max_y - min_y);
        let extent = ex.max(ey);
        let scaled = |value: u8| -> u16 {
            if extent == 0 {
                0
            } else {
                (u32::from(value) * 65535 / u32::from(extent)) as u16
            }
        };
        Self::with_extents(points, (scaled(ex), scaled(ey)))
    }

    /// An outline of `points` with `extents`; none without at least two
    /// points or with more than [`POINTS`].
    pub fn with_extents(points: &[(u8, u8)], extents: (u16, u16)) -> Option<Self> {
        if !(2..=POINTS).contains(&points.len()) {
            return None;
        }
        let mut outline = Self {
            len: points.len() as u8,
            points: [(0, 0); POINTS],
            extents,
        };
        outline.points[..points.len()].copy_from_slice(points);
        Some(outline)
    }

    pub fn points(&self) -> &[(u8, u8)] {
        &self.points[..usize::from(self.len)]
    }

    /// The route's width and height, each relative to its longer side.
    pub fn extents(&self) -> (u16, u16) {
        self.extents
    }
}

/// Positions in metres east and north of the course's first point.
#[derive(Clone, Copy)]
struct Walk {
    started: bool,
    prev: Point,
    pos: (f32, f32),
    scale: f32,
}

impl Walk {
    const fn new() -> Self {
        Self {
            started: false,
            prev: Point {
                lat_e7: 0,
                lon_e7: 0,
            },
            pos: (0.0, 0.0),
            scale: 1.0,
        }
    }

    fn step(&mut self, point: Point) -> (f32, f32) {
        if !self.started {
            self.started = true;
            self.prev = point;
            self.scale = east_per_e7(point.lat_e7);
            return self.pos;
        }
        let (east, north) = metres(self.prev.into(), point.into(), self.scale);
        self.prev = point;
        self.pos = (self.pos.0 + east, self.pos.1 + north);
        self.pos
    }
}

/// Points the selection may hold while it streams before thinning. A full
/// buffer thins to three quarters of its length by [`thin::thin_moving`],
/// leaving room to go on; the result is thinned to [`POINTS`] at the end.
const HOLD: usize = 85;

/// Selects points as they pass, keeping the first and last, and never more
/// than [`HOLD`] while streaming or [`POINTS`] at the end. Kept positions
/// stay in metres until the end, so repeated thinning adds no rounding.
/// Each selected segment's chord stays within the current tolerance of
/// every point it skips, looking ahead at most [`WINDOW`] points.
struct Selection {
    points: [(f32, f32); HOLD],
    len: usize,
    tolerance: f32,
    buf: [(f32, f32); WINDOW + 2],
    buf_len: usize,
}

impl Selection {
    const fn new(tolerance: f32) -> Self {
        Self {
            points: [(0.0, 0.0); HOLD],
            len: 0,
            tolerance,
            buf: [(0.0, 0.0); WINDOW + 2],
            buf_len: 0,
        }
    }

    /// Keep `point`, thinning what is held when full and raising the
    /// tolerance with it.
    fn push(&mut self, point: (f32, f32)) {
        if self.len == HOLD {
            self.tolerance *= 1.25;
            let len = self.len;
            self.len = thin::thin_moving(
                &mut self.points[..len],
                len,
                &mut self.tolerance,
                |point| *point,
                |_, _| {},
            );
        }
        self.points[self.len] = point;
        self.len += 1;
    }

    fn feed(&mut self, point: (f32, f32)) {
        if self.buf_len == 0 {
            self.buf[0] = point;
            self.buf_len = 1;
            return;
        }
        let fits = self.buf_len <= WINDOW
            && (1..self.buf_len)
                .all(|at| thin::off_segment(self.buf[at], self.buf[0], point) <= self.tolerance);
        if fits {
            self.buf[self.buf_len] = point;
            self.buf_len += 1;
            return;
        }
        let anchor = self.buf[0];
        self.push(anchor);
        let candidate = self.buf[self.buf_len - 1];
        self.buf[0] = candidate;
        self.buf[1] = point;
        self.buf_len = 2;
    }

    fn finish(&mut self) {
        if self.buf_len == 0 {
            return;
        }
        let first = self.buf[0];
        let last = self.buf[self.buf_len - 1];
        self.push(first);
        if self.buf_len > 1 {
            self.push(last);
        }
        while self.len > POINTS {
            let len = self.len;
            self.len = thin::thin_moving(
                &mut self.points[..len],
                len,
                &mut self.tolerance,
                |point| *point,
                |_, _| {},
            );
        }
    }

    /// The kept points normalised to `0`..`255` over `extent`, centred on
    /// `center`, in the route's longer side.
    fn outline(&self, center: (f32, f32), extent: f32, extents: (u16, u16)) -> Outline {
        let mut points = [(0u8, 0u8); POINTS];
        let unit = |value: f32| -> u8 {
            let scaled = value * 255.0 + 0.5;
            if scaled <= 0.0 {
                0
            } else if scaled >= 255.0 {
                255
            } else {
                scaled as u8
            }
        };
        for (slot, &point) in points.iter_mut().zip(&self.points[..self.len]) {
            *slot = if extent > 0.0 {
                (
                    unit(0.5 + (point.0 - center.0) / extent),
                    unit(0.5 - (point.1 - center.1) / extent),
                )
            } else {
                (128, 128)
            };
        }
        Outline {
            len: self.len as u8,
            points,
            extents,
        }
    }
}

/// Read a course file of `length` bytes through `read` into its outline.
/// The file is read at most twice: once for the bounds and once for the
/// selection.
pub fn read<E>(
    length: u32,
    mut read: impl FnMut(u32, &mut [u8]) -> Result<(), E>,
) -> Result<Outline, DecodeError<E>> {
    let mut name = [0u8; NAME];
    let mut walk = Walk::new();
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    decode_points(length, &mut read, &mut name, |_, point| {
        let pos = walk.step(point);
        bounds = Some(match bounds {
            None => (pos.0, pos.0, pos.1, pos.1),
            Some((min_x, max_x, min_y, max_y)) => (
                min_x.min(pos.0),
                max_x.max(pos.0),
                min_y.min(pos.1),
                max_y.max(pos.1),
            ),
        });
    })?;
    let (min_x, max_x, min_y, max_y) = bounds.unwrap_or((0.0, 0.0, 0.0, 0.0));
    let center = ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);
    let (extent_x, extent_y) = (max_x - min_x, max_y - min_y);
    let extent = if extent_x > extent_y {
        extent_x
    } else {
        extent_y
    };
    let scaled = |value: f32| -> u16 {
        if extent > 0.0 {
            let value = value / extent * 65535.0 + 0.5;
            if value <= 0.0 {
                0
            } else if value >= 65535.0 {
                65535
            } else {
                value as u16
            }
        } else {
            0
        }
    };
    let extents = (scaled(extent_x), scaled(extent_y));
    let mut selection = Selection::new(extent / TOLERANCE_DIV);
    let mut walk = Walk::new();
    decode_points(length, &mut read, &mut name, |_, point| {
        let pos = walk.step(point);
        selection.feed(pos);
    })?;
    selection.finish();
    Ok(selection.outline(center, extent, extents))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ride::course::{Course, encode};
    use std::boxed::Box;
    use std::vec::Vec;

    fn point(lat_e7: i32, lon_e7: i32) -> Point {
        Point::new(lat_e7, lon_e7).unwrap()
    }

    fn at(east: f64, north: f64) -> Point {
        let (lat, lon) = (-33.45f64, -70.66f64);
        let lat_e7 = ((lat + north / 111_195.0) * 1e7).round() as i32;
        let lon_e7 = ((lon + east / (111_195.0 * lat.to_radians().cos())) * 1e7).round() as i32;
        Point::new(lat_e7, lon_e7).unwrap()
    }

    fn outline_of(points: &[Point]) -> Outline {
        let mut course = Box::new(Course::empty());
        course.len = points.len() as u32;
        for (slot, point) in course.points.iter_mut().zip(points) {
            *slot = *point;
        }
        let mut bytes = Vec::new();
        encode(&course, |piece| bytes.extend_from_slice(piece));
        let read = |offset: u32, out: &mut [u8]| {
            let start = offset as usize;
            out.copy_from_slice(bytes.get(start..start + out.len()).ok_or(())?);
            Ok::<(), ()>(())
        };
        super::read(bytes.len() as u32, read).unwrap()
    }

    fn positions(points: &[Point]) -> Vec<(f32, f32)> {
        let mut walk = Walk::new();
        points.iter().map(|&point| walk.step(point)).collect()
    }

    /// The original points in the outline's coordinate space, in 0..255 per
    /// longer side.
    fn normalised(points: &[Point]) -> Vec<(f32, f32)> {
        let positions = positions(points);
        let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
        let (mut min_y, mut max_y) = (f32::MAX, f32::MIN);
        for &(x, y) in &positions {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        let center = ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);
        let extent = (max_x - min_x).max(max_y - min_y);
        positions
            .into_iter()
            .map(|(x, y)| {
                (
                    (0.5 + (x - center.0) / extent) * 255.0,
                    (0.5 - (y - center.1) / extent) * 255.0,
                )
            })
            .collect()
    }

    fn distance_to_outline(outline: &Outline, point: (f32, f32)) -> f32 {
        let drawn = outline.points();
        let point = (f64::from(point.0), f64::from(point.1));
        let segment = |a: (u8, u8), b: (u8, u8)| -> f64 {
            let (ax, ay) = (f64::from(a.0), f64::from(a.1));
            let (bx, by) = (f64::from(b.0), f64::from(b.1));
            let (dx, dy) = (bx - ax, by - ay);
            let length = dx * dx + dy * dy;
            let t = if length > 0.0 {
                (((point.0 - ax) * dx + (point.1 - ay) * dy) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (x, y) = (ax + t * dx - point.0, ay + t * dy - point.1);
            (x * x + y * y).sqrt()
        };
        drawn
            .windows(2)
            .map(|pair| segment(pair[0], pair[1]))
            .fold(f64::INFINITY, f64::min) as f32
    }

    fn check_detail(name: &str, points: &[Point]) {
        let outline = outline_of(points);
        let drawn = outline.points();
        assert!(drawn.len() >= 2 && drawn.len() <= POINTS, "{name}");
        let all = normalised(points);
        for &point in &all {
            let off = distance_to_outline(&outline, point);
            assert!(
                off <= 255.0 / 48.0,
                "{name}: a point is {off:.2} units from the outline"
            );
        }
        let first = (f32::from(drawn[0].0), f32::from(drawn[0].1));
        let last = (
            f32::from(drawn[drawn.len() - 1].0),
            f32::from(drawn[drawn.len() - 1].1),
        );
        assert!(
            (first.0 - all[0].0).abs() <= 1.5 && (first.1 - all[0].1).abs() <= 1.5,
            "{name}: the first point is kept"
        );
        let end = all[all.len() - 1];
        assert!(
            (last.0 - end.0).abs() <= 1.5 && (last.1 - end.1).abs() <= 1.5,
            "{name}: the last point is kept"
        );
    }

    #[test]
    fn a_road_with_many_switchbacks_keeps_its_shape() {
        let points: Vec<Point> = (0..2048)
            .map(|i| {
                let t = i as f64 / 2047.0;
                at(
                    300.0 * (t * core::f64::consts::TAU * 7.0).sin(),
                    t * 4_000.0,
                )
            })
            .collect();
        check_detail("switchbacks", &points);
    }

    #[test]
    fn a_spiral_keeps_its_shape() {
        let points: Vec<Point> = (0..2048)
            .map(|i| {
                let t = i as f64 / 2047.0;
                let angle = t * core::f64::consts::TAU * 3.0;
                let radius = 50.0 + t * 1_000.0;
                at(radius * angle.cos(), radius * angle.sin())
            })
            .collect();
        check_detail("spiral", &points);
    }

    #[test]
    fn a_long_out_and_back_with_a_small_loop_keeps_its_shape() {
        let mut points = Vec::new();
        for i in 0..800 {
            let t = i as f64 / 799.0;
            points.push(at(t * 5_000.0, -10.0));
        }
        for i in 0..800 {
            let t = i as f64 / 799.0;
            points.push(at((1.0 - t) * 5_000.0, 10.0));
        }
        for i in 0..448 {
            let t = i as f64 / 447.0;
            let angle = -t * core::f64::consts::TAU;
            let radius = 150.0 + t * 60.0;
            points.push(at(radius * angle.cos(), radius * angle.sin()));
        }
        check_detail("out and back", &points);
    }

    #[test]
    fn a_twisty_route_reads_the_file_twice() {
        let points: Vec<Point> = (0..2048)
            .map(|i| {
                let t = i as f64 / 2047.0;
                at(
                    300.0 * (t * core::f64::consts::TAU * 50.0).sin(),
                    t * 4_000.0,
                )
            })
            .collect();
        let mut course = Box::new(Course::empty());
        course.len = points.len() as u32;
        for (slot, point) in course.points.iter_mut().zip(&points) {
            *slot = *point;
        }
        let mut bytes = Vec::new();
        encode(&course, |piece| bytes.extend_from_slice(piece));
        let length = bytes.len() as u32;
        let mut read_bytes = 0u64;
        let mut read = |offset: u32, out: &mut [u8]| {
            read_bytes += out.len() as u64;
            let start = offset as usize;
            out.copy_from_slice(bytes.get(start..start + out.len()).ok_or(())?);
            Ok::<(), ()>(())
        };
        let outline = super::read(length, &mut read).unwrap();
        assert_eq!(
            read_bytes,
            2 * u64::from(length),
            "the file is read twice, for bounds and selection"
        );
        assert!(outline.points().len() >= 2 && outline.points().len() <= POINTS);
    }

    #[test]
    fn longitude_is_scaled_by_the_cosine_of_the_latitude() {
        let points = [point(600_000_000, 0), point(620_000_000, 20_000_000)];
        let outline = outline_of(&points);
        let (ex, ey) = outline.extents();
        assert_eq!(ey, 65535);
        assert!((i32::from(ex) * 2 - 65535).abs() <= 16, "{ex} by {ey}");
    }

    #[test]
    fn an_outline_keeps_its_points_and_extents() {
        let outline = Outline::with_extents(&[(0, 0), (255, 255)], (65535, 32768)).unwrap();
        assert_eq!(outline.points(), &[(0, 0), (255, 255)]);
        assert_eq!(outline.extents(), (65535, 32768));
        assert_eq!(Outline::new(&[(0, 0)]), None);
        assert_eq!(Outline::new(&[(0, 0); POINTS + 1]), None);
    }
}
