//! A ride's samples laid along its road: where each was, how far into the
//! ride and when, for the light map and the ride story.

use crate::device::Civil;
use crate::fit::Fit;
use crate::shapes::RoutePoint;
use crate::sun;

const EARTH_M: f64 = 6_371_000.0;
/// Two samples further apart than this are not joined: the receiver lost its fix.
pub const JOIN_M: f64 = 200.0;

pub fn metres(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dlat, dlon) = ((b.0 - a.0).to_radians(), (b.1 - a.1).to_radians());
    let h = (dlat / 2.0).sin().powi(2) + a.0.to_radians().cos() * b.0.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    2.0 * EARTH_M * h.sqrt().min(1.0).asin()
}

pub struct Track<'a> {
    pub fit: &'a Fit,
    /// Unix seconds of the first sample.
    pub start: Option<i64>,
    /// Kilometres ridden at each sample.
    pub km: Vec<f64>,
}

impl<'a> Track<'a> {
    pub fn new(fit: &'a Fit, start: Option<i64>) -> Track<'a> {
        let measured = fit.last(&fit.dist) > 0.0;
        let mut km = Vec::with_capacity(fit.t.len());
        let (mut ridden, mut last) = (0.0, None);
        for i in 0..fit.t.len() {
            if measured {
                if fit.dist[i].is_finite() {
                    ridden = fit.dist[i];
                }
            } else if let Some(here) = located(fit, i) {
                ridden += last.map_or(0.0, |last| metres(last, here)) / 1000.0;
                last = Some(here);
            }
            km.push(ridden);
        }
        Track { fit, start, km }
    }

    pub fn len(&self) -> usize {
        self.km.len()
    }

    pub fn place(&self, i: usize) -> Option<(f64, f64)> {
        located(self.fit, i)
    }

    /// The nearest known place to sample `i`, up to a minute away.
    pub fn near(&self, i: usize) -> Option<(f64, f64)> {
        (0..60).find_map(|d| {
            let before = i.checked_sub(d).and_then(|i| self.place(i));
            before.or_else(|| (i + d < self.len()).then(|| self.place(i + d)).flatten())
        })
    }

    pub fn unix(&self, i: usize) -> Option<f64> {
        self.start.map(|start| start as f64 + self.fit.t[i])
    }

    /// Degrees the sun stands over the rider at sample `i`.
    pub fn sun(&self, i: usize) -> Option<f64> {
        let (lat, lon) = self.place(i)?;
        Some(sun::elevation(lat, lon, self.unix(i)?))
    }

    /// The rider's clock at sample `i`, and how far into the ride it is.
    pub fn when(&self, i: usize, tz_min: i64) -> String {
        let km = format!("{:.1} km", self.km[i]);
        match self.unix(i) {
            Some(unix) => format!("{} · {km}", Civil::of(unix as i64 + tz_min * 60).clock()),
            None => km,
        }
    }
}

fn located(fit: &Fit, i: usize) -> Option<(f64, f64)> {
    let (lat, lon) = (fit.lat[i], fit.lon[i]);
    (lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat, lon) != (0.0, 0.0)).then_some((lat, lon))
}

/// A box of places drawn into the light map's 300 × 220 picture, north up.
pub struct Frame {
    west: f64,
    north: f64,
    /// Pixels to a degree of longitude, and of latitude.
    scale: (f64, f64),
    offset: (f64, f64),
}

pub const PICTURE: (f64, f64) = (300.0, 220.0);
const MARGIN: f64 = 10.0;

impl Frame {
    pub fn around(places: impl Iterator<Item = (f64, f64)>) -> Option<Frame> {
        let (mut south, mut north, mut west, mut east) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for (lat, lon) in places {
            south = south.min(lat);
            north = north.max(lat);
            west = west.min(lon);
            east = east.max(lon);
        }
        if south > north {
            return None;
        }
        let squeeze = ((south + north) / 2.0).to_radians().cos().max(0.05);
        let (wide, high) = (((east - west) * squeeze).max(0.001), (north - south).max(0.001));
        let scale = ((PICTURE.0 - 2.0 * MARGIN) / wide).min((PICTURE.1 - 2.0 * MARGIN) / high);
        let offset = (
            (PICTURE.0 - (east - west) * squeeze * scale) / 2.0,
            (PICTURE.1 - (north - south) * scale) / 2.0,
        );
        Some(Frame { west, north, scale: (squeeze * scale, scale), offset })
    }

    fn point(&self, (lat, lon): (f64, f64)) -> (f64, f64) {
        (self.offset.0 + (lon - self.west) * self.scale.0, self.offset.1 + (self.north - lat) * self.scale.1)
    }

    /// Adds the stroke from `a` to `b` to `path`, carrying on from `a` when
    /// `path` already ends there.
    pub fn stroke(&self, path: &mut String, a: (f64, f64), b: (f64, f64)) {
        let ((ax, ay), (bx, by)) = (self.point(a), self.point(b));
        let from = format!("{ax:.1} {ay:.1}");
        if !path.ends_with(&from) {
            path.push_str(&format!("M{from}"));
        }
        path.push_str(&format!(" L{bx:.1} {by:.1}"));
    }
}

/// The camera that fits `places` in the phone's map, with room for the pins
/// that stand on them.
pub fn camera(places: &[(f64, f64)]) -> (f64, f64, f64) {
    let bound = |pick: fn(&(f64, f64)) -> f64| {
        places.iter().map(pick).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
    };
    if places.is_empty() {
        return (0.0, 0.0, 2.0);
    }
    let ((south, north), (west, east)) = (bound(|p| p.0), bound(|p| p.1));
    let latitude = (south + north) / 2.0;
    let high = (north - south).max(0.0002) / latitude.to_radians().cos().abs().max(0.2);
    let zoom_x = (320.0 * 360.0 / (256.0 * (east - west).max(0.0002))).log2();
    let zoom_y = (150.0 * 360.0 / (256.0 * high)).log2();
    (latitude, (west + east) / 2.0, zoom_x.min(zoom_y).clamp(2.0, 16.0))
}

/// `places` thinned to about `most` points, both ends kept.
pub fn thinned(places: &[(f64, f64)], most: usize) -> Vec<RoutePoint> {
    let stride = places.len().div_ceil(most).max(1);
    let last = places.len().saturating_sub(1);
    places
        .iter()
        .enumerate()
        .filter(|(i, _)| i % stride == 0 || *i == last)
        .map(|(_, &(latitude, longitude))| RoutePoint { latitude, longitude })
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A ride due north from 48° N 11° E at 5 m/s, a sample a second.
    pub fn northward(seconds: usize) -> Fit {
        let none = vec![f64::NAN; seconds];
        Fit {
            t: (0..seconds).map(|i| i as f64).collect(),
            lat: (0..seconds).map(|i| 48.0 + i as f64 * 5.0 / 111_194.9).collect(),
            lon: vec![11.0; seconds],
            dist: (0..seconds).map(|i| i as f64 * 0.005).collect(),
            speed: vec![18.0; seconds],
            heart: none.clone(),
            cadence: none.clone(),
            power: none.clone(),
            balance: none.clone(),
            grade: none.clone(),
            altitude: none.clone(),
            light: none.clone(),
            temperature: none.clone(),
            vehicles: none.clone(),
            road: none.clone(),
            pothole: none,
            ..Fit::default()
        }
    }

    #[test]
    fn distance_comes_from_the_places_when_the_ride_has_none() {
        let mut fit = northward(201);
        fit.dist = vec![f64::NAN; 201];
        fit.lat[100] = f64::NAN;
        let track = Track::new(&fit, None);
        assert!((track.km[200] - 1.0).abs() < 0.001);
        assert_eq!(track.place(100), None);
        assert!(track.near(100).is_some());
        assert_eq!(track.when(200, 60), "1.0 km");
    }

    #[test]
    fn a_frame_keeps_north_up_and_everything_inside() {
        let places = [(48.0, 11.0), (48.1, 11.0), (48.1, 11.4)];
        let frame = Frame::around(places.into_iter()).unwrap();
        let mut path = String::new();
        frame.stroke(&mut path, places[0], places[1]);
        frame.stroke(&mut path, places[1], places[2]);
        assert_eq!(path.matches('M').count(), 1, "one unbroken line: {path}");
        for place in places {
            let (x, y) = frame.point(place);
            assert!((0.0..=PICTURE.0).contains(&x) && (0.0..=PICTURE.1).contains(&y));
        }
        assert!(frame.point(places[1]).1 < frame.point(places[0]).1);
        assert!(Frame::around(std::iter::empty()).is_none());
    }
}
