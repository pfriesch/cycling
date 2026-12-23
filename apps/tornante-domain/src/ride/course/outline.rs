//! A course's shape for a thumbnail: up to [`POINTS`] points in a unit
//! square, x east, y south, aspect-correct and centred.
use super::{DecodeError, NAME, Point, decode_points};
use crate::ride::geo::{M_PER_E7, east_per_e7, metres};
use libm::sqrtf;

/// Points an outline keeps, start and end included.
pub const POINTS: usize = 32;

/// A course's shape, from `0` to `255` in each direction: x east, y south.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Outline {
    len: u8,
    points: [(u8, u8); POINTS],
}

impl Outline {
    /// An outline of `points`; none without at least two points or with more
    /// than [`POINTS`].
    pub fn new(points: &[(u8, u8)]) -> Option<Self> {
        if !(2..=POINTS).contains(&points.len()) {
            return None;
        }
        let mut outline = Self {
            len: points.len() as u8,
            points: [(0, 0); POINTS],
        };
        outline.points[..points.len()].copy_from_slice(points);
        Some(outline)
    }

    pub fn points(&self) -> &[(u8, u8)] {
        &self.points[..usize::from(self.len)]
    }
}

/// Builds an outline from points as they stream past, resampling by distance
/// along the route.
#[derive(Clone, Copy, Debug)]
pub struct Builder {
    /// Positions in metres east and north of the first point.
    samples: [(f32, f32); POINTS],
    len: usize,
    next: usize,
    started: bool,
    prev: Point,
    prev_pos: (f32, f32),
    last_pos: (f32, f32),
    along: f32,
    scale: f32,
    total_m: f32,
}

impl Builder {
    /// Resample a route whose length `distance_m` places each sample, the
    /// first and last included.
    pub fn new(distance_m: u32) -> Self {
        Self {
            samples: [(0.0, 0.0); POINTS],
            len: 0,
            next: 1,
            started: false,
            prev: Point::default(),
            prev_pos: (0.0, 0.0),
            last_pos: (0.0, 0.0),
            along: 0.0,
            scale: M_PER_E7,
            total_m: distance_m as f32,
        }
    }

    pub fn push(&mut self, point: Point) {
        if !self.started {
            self.started = true;
            self.prev = point;
            self.scale = east_per_e7(point.lat_e7);
            self.samples[0] = (0.0, 0.0);
            self.len = 1;
            return;
        }
        let (east, north) = metres(self.prev.into(), point.into(), self.scale);
        let dist = sqrtf(east * east + north * north);
        let next_pos = (self.prev_pos.0 + east, self.prev_pos.1 + north);
        if dist > 0.0 {
            let from = self.along;
            let to = from + dist;
            if self.total_m > 0.0 {
                while self.next < POINTS - 1 {
                    let target = self.total_m * self.next as f32 / (POINTS - 1) as f32;
                    if target > to {
                        break;
                    }
                    let fraction = ((target - from) / dist).clamp(0.0, 1.0);
                    let sample = (
                        self.prev_pos.0 + east * fraction,
                        self.prev_pos.1 + north * fraction,
                    );
                    self.samples[self.next] = sample;
                    self.next += 1;
                }
            }
            self.along = to;
        }
        self.prev = point;
        self.prev_pos = next_pos;
        self.last_pos = next_pos;
    }

    /// The outline once every point has been given.
    pub fn finish(self) -> Outline {
        if !self.started {
            return Outline {
                len: 0,
                points: [(0, 0); POINTS],
            };
        }
        let mut samples = self.samples;
        // The last point always ends the outline, wherever the resampling
        // reached.
        samples[self.next] = self.last_pos;
        let len = self.next + 1;
        let (mut min_x, mut max_x) = (samples[0].0, samples[0].0);
        let (mut min_y, mut max_y) = (samples[0].1, samples[0].1);
        for &(x, y) in &samples[..len] {
            if x < min_x {
                min_x = x;
            }
            if x > max_x {
                max_x = x;
            }
            if y < min_y {
                min_y = y;
            }
            if y > max_y {
                max_y = y;
            }
        }
        let center = ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);
        let (extent_x, extent_y) = (max_x - min_x, max_y - min_y);
        let extent = if extent_x > extent_y {
            extent_x
        } else {
            extent_y
        };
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
        let mut points = [(0, 0); POINTS];
        for (slot, &(x, y)) in points.iter_mut().zip(&samples[..len]) {
            let (u, v) = if extent > 0.0 {
                (0.5 + (x - center.0) / extent, 0.5 - (y - center.1) / extent)
            } else {
                (0.5, 0.5)
            };
            *slot = (unit(u), unit(v));
        }
        Outline {
            len: len as u8,
            points,
        }
    }
}

/// Read a course file of `length` bytes through `read` into its outline,
/// resampled at `distance_m` along it.
pub fn read<E>(
    length: u32,
    mut read: impl FnMut(u32, &mut [u8]) -> Result<(), E>,
    distance_m: u32,
) -> Result<Outline, DecodeError<E>> {
    let mut name = [0u8; NAME];
    let mut builder = Builder::new(distance_m);
    decode_points(length, &mut read, &mut name, |_, point| builder.push(point))?;
    Ok(builder.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ride::course::{Builder as CourseBuilder, Course, along_m, encode};
    use std::boxed::Box;
    use std::vec::Vec;

    fn point(lat_e7: i32, lon_e7: i32) -> Point {
        Point::new(lat_e7, lon_e7).unwrap()
    }

    fn outlined(points: &[Point]) -> Outline {
        let total = along_m(points).last().unwrap_or(0.0);
        let mut builder = Builder::new(total as u32);
        for &point in points {
            builder.push(point);
        }
        builder.finish()
    }

    fn span(points: &[(u8, u8)]) -> (i32, i32) {
        let (mut min_x, mut max_x) = (i32::MAX, i32::MIN);
        let (mut min_y, mut max_y) = (i32::MAX, i32::MIN);
        for &(x, y) in points {
            min_x = min_x.min(i32::from(x));
            max_x = max_x.max(i32::from(x));
            min_y = min_y.min(i32::from(y));
            max_y = max_y.max(i32::from(y));
        }
        (max_x - min_x, max_y - min_y)
    }

    #[test]
    fn longitude_is_scaled_by_the_cosine_of_the_latitude() {
        let points = [point(600_000_000, 0), point(620_000_000, 20_000_000)];
        let outline = outlined(&points);
        let (wide, tall) = span(outline.points());
        assert!(tall >= 250, "north to south fills the box: {tall}");
        assert!(
            (wide * 2 - tall).abs() <= 4,
            "east is cos(60°) north: {wide} by {tall}"
        );
    }

    #[test]
    fn a_loop_stays_a_loop() {
        let (side_lat, side_lon) = (5_000_000, 6_000_000);
        let mut points = Vec::new();
        for i in 0..=50 {
            let step = i * 100_000;
            points.push(point(-334_500_000 + step, -706_600_000));
        }
        for i in 1..=60 {
            let step = i * 100_000;
            points.push(point(-334_500_000 + side_lat, -706_600_000 + step));
        }
        for i in 1..=50 {
            let step = side_lat - i * 100_000;
            points.push(point(-334_500_000 + step, -706_600_000 + side_lon));
        }
        for i in 1..=60 {
            let step = side_lon - i * 100_000;
            points.push(point(-334_500_000, -706_600_000 + step));
        }
        let outline = outlined(&points);
        let (wide, tall) = span(outline.points());
        assert!(outline.points().len() <= POINTS);
        assert!(wide > 240 && tall > 240, "the loop fills the box");
        let (first, last) = (outline.points()[0], *outline.points().last().unwrap());
        assert!((i32::from(first.0) - i32::from(last.0)).abs() <= 2);
        assert!((i32::from(first.1) - i32::from(last.1)).abs() <= 2);
    }

    #[test]
    fn a_straight_line_in_each_direction_does_not_divide_by_zero() {
        let cases: [([Point; 2], bool); 4] = [
            ([point(0, 0), point(1_000_000, 0)], true),
            ([point(1_000_000, 0), point(0, 0)], true),
            ([point(0, 0), point(0, 1_000_000)], false),
            ([point(0, 1_000_000), point(0, 0)], false),
        ];
        for (points, vertical) in cases {
            let outline = outlined(&points);
            let (wide, tall) = span(outline.points());
            let (first, last) = (outline.points()[0], *outline.points().last().unwrap());
            if vertical {
                assert_eq!(wide, 0, "north-south has no width");
                assert!(tall >= 250);
                assert_eq!(first.0, 128);
                assert_eq!(last.0, 128);
                assert_ne!(first.1, last.1, "the direction shows");
            } else {
                assert_eq!(tall, 0, "east-west has no height");
                assert!(wide >= 250);
                assert_eq!(first.1, 128);
                assert_eq!(last.1, 128);
                assert_ne!(first.0, last.0, "the direction shows");
            }
        }
    }

    #[test]
    fn resampling_keeps_the_first_and_last_points() {
        let mut points = Vec::new();
        for i in 0..200 {
            let t = i;
            points.push(point(
                -334_500_000 + t * 1_000 + t * t / 4,
                -706_600_000 + t * 2_000,
            ));
        }
        let total = along_m(&points).last().unwrap() as u32;
        let mut builder = Builder::new(total);
        for &point in &points {
            builder.push(point);
        }
        let outline = builder.finish();
        let drawn = outline.points();
        assert!(drawn.len() <= POINTS);
        let first = drawn[0];
        let last = *drawn.last().unwrap();
        assert_eq!(first.0, 0, "the start is westmost");
        assert_eq!(last.0, 255, "the end is eastmost");
        assert_eq!(first.1, drawn.iter().map(|&(_, y)| y).max().unwrap());
        assert_eq!(last.1, drawn.iter().map(|&(_, y)| y).min().unwrap());
    }

    #[test]
    fn a_file_of_2048_points_outlines() {
        let mut course = Box::new(Course::empty());
        let mut builder = CourseBuilder::new();
        builder.start(&mut course, &mut ());
        for i in 0..2048 {
            let lat = -334_500_000 + i * 1_000;
            builder.push(&mut course, point(lat, -706_600_000), &mut ());
        }
        builder.finish(&mut course, &mut ());
        assert_eq!(course.points().len(), 2048);
        let mut bytes = Vec::new();
        encode(&course, |piece| bytes.extend_from_slice(piece));
        let distance = course.length_m();
        let outline = read(
            bytes.len() as u32,
            |offset, out| {
                let start = offset as usize;
                out.copy_from_slice(bytes.get(start..start + out.len()).ok_or(())?);
                Ok::<(), ()>(())
            },
            distance,
        )
        .unwrap();
        assert_eq!(outline.points().len(), POINTS);
        let (wide, tall) = span(outline.points());
        assert_eq!(wide, 0);
        assert!(tall >= 250);
    }

    #[test]
    fn an_outline_keeps_its_points() {
        let outline = Outline::new(&[(0, 0), (255, 255)]).unwrap();
        assert_eq!(outline.points(), &[(0, 0), (255, 255)]);
        assert_eq!(Outline::new(&[(0, 0)]), None);
        assert_eq!(Outline::new(&[(0, 0); POINTS + 1]), None);
    }
}
