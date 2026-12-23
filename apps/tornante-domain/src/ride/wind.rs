//! The wind the rider meets, from a weather forecast: the phone fetches it
//! for the places this names, and the device reads it at its own position,
//! time and heading.
//!
//! A forecast is the wind 10 m above open ground, for whole hours at a few
//! places. Between hours the wind turns and grows evenly, and between places
//! the nearer ones count for more. Speed and direction blend apart: a wind
//! that turns right round between two hours does not go calm on the way.
//! Nothing here knows of the trees, houses and hills round the road, so the
//! rider usually meets less than this.
//!
//! The wind blows `from` a bearing, as forecasts name it. A headwind is
//! positive and a tailwind negative; a crosswind is positive from the right.
use crate::ride::geo::{M_PER_E7, TURN, bearing, distance, east_per_e7, metres, rotation};
use libm::{roundf, sqrtf};

pub const PLACES: usize = 8;
pub const HOURS: usize = 24;
const HOUR_S: u64 = 3_600;

const MAGIC: &[u8; 4] = b"WIND";
const VERSION: u8 = 1;
const HEAD: usize = 11;
const PLACE: usize = 8;
const HOUR: usize = 3;
/// The longest forecast the phone sends.
pub const MAX_BYTES: usize = HEAD + PLACES * (PLACE + HOURS * HOUR);

/// A tenth of a degree. The phone asks a weather service about places this
/// coarse: finer than the weather, too coarse to tell where someone lives.
const STEP_E7: i32 = 1_000_000;
const LAT_MOST: i32 = 90;
const LON_MOST: i32 = 180;
/// Without a course the forecast covers this far each way.
const AROUND_M: f32 = 33_000.0;
/// A place this near the forecast's needs none of its own.
const COVERS_M: f32 = 20_000.0;
/// Farther than this from every place, the forecast says nothing.
const REACH_M: f32 = 60_000.0;
/// A place counts as at least this far, so none counts alone.
const NEAREST_M: f32 = 1_000.0;
/// A forecast this old is worth asking for again, and so is one that ends
/// within a long ride.
const REFRESH_H: u32 = 3;
const LEAST_LEFT_H: u32 = 12;

type LatLon = (i32, i32);

/// The wind of one hour: km/h, and 256ths of a turn clockwise from north.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Hour {
    speed: u8,
    gust: u8,
    from: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    at: LatLon,
    hours: [Hour; HOURS],
}

#[derive(Clone, Debug, Default)]
pub struct Forecast {
    /// Its first hour, counted from 1970.
    from_h: u32,
    hours: u8,
    places: heapless::Vec<Place, PLACES>,
}

/// The wind at a place and time, km/h.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    /// East and north towards where it comes from; only its bearing counts.
    from: (f32, f32),
    speed: f32,
    gust: f32,
}

/// The wind as the rider meets it, in whole km/h.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Met {
    pub speed: u16,
    pub gust: u16,
    /// None while the rider's heading is unknown, as at rest.
    pub head: Option<i16>,
    /// From the right positive.
    pub cross: Option<i16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

/// Places to forecast, in tenths of a degree.
pub type Wanted = heapless::Vec<(i16, i16), PLACES>;

impl Wind {
    /// The bearing it blows from, in degrees.
    pub fn from_degrees(self) -> u16 {
        let turns = u32::from(bearing((0.0, 0.0), self.from));
        (turns * 360 / u32::from(TURN)) as u16
    }

    pub fn met(self, heading: Option<u16>) -> Met {
        let (east, north) = self.from;
        let length = sqrtf(east * east + north * north);
        let scale = if length > 0.0 {
            self.speed / length
        } else {
            0.0
        };
        let (east, north) = (east * scale, north * scale);
        let along = heading.map(|heading| {
            let (sin, cos) = rotation(heading);
            (east * sin + north * cos, east * cos - north * sin)
        });
        Met {
            speed: roundf(self.speed) as u16,
            gust: roundf(self.gust) as u16,
            head: along.map(|(head, _)| roundf(head) as i16),
            cross: along.map(|(_, cross)| roundf(cross) as i16),
        }
    }
}

impl Hour {
    fn wind(self) -> Wind {
        let (sin, cos) = rotation(u16::from(self.from) * (TURN / 256));
        let speed = f32::from(self.speed);
        Wind {
            from: (sin * speed, cos * speed),
            speed,
            gust: f32::from(self.gust),
        }
    }
}

/// `a` with `share` of the way to `b`.
fn between(a: Wind, b: Wind, share: f32) -> Wind {
    let mix = |a: f32, b: f32| a + (b - a) * share;
    Wind {
        from: (mix(a.from.0, b.from.0), mix(a.from.1, b.from.1)),
        speed: mix(a.speed, b.speed),
        gust: mix(a.gust, b.gust),
    }
}

fn apart(a: LatLon, b: LatLon) -> f32 {
    distance((0.0, 0.0), metres(a, b, east_per_e7(a.0)))
}

impl Forecast {
    pub const fn new() -> Self {
        Self {
            from_h: 0,
            hours: 0,
            places: heapless::Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.places.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// Take the forecast the phone sent in place of this one, which stays
    /// where `bytes` are none: the magic, the version, the first hour, the
    /// hours and places it has, then each place's position and its hours.
    #[inline(never)]
    pub fn receive(&mut self, bytes: &[u8]) -> Result<(), Malformed> {
        let (head, body) = bytes.split_first_chunk::<HEAD>().ok_or(Malformed)?;
        let [hours, count] = [head[9], head[10]].map(usize::from);
        let sized = (2..=HOURS).contains(&hours) && (1..=PLACES).contains(&count);
        let each = PLACE + hours * HOUR;
        if head[..4] != MAGIC[..] || head[4] != VERSION || !sized || body.len() != count * each {
            return Err(Malformed);
        }
        let position = |place: &[u8]| {
            let e7 = |at: usize| {
                i32::from_le_bytes([place[at], place[at + 1], place[at + 2], place[at + 3]])
            };
            (e7(0), e7(4))
        };
        let real = |(lat, lon): LatLon| {
            lat.unsigned_abs() <= 900_000_000 && lon.unsigned_abs() <= 1_800_000_000
        };
        if !body.chunks_exact(each).all(|place| real(position(place))) {
            return Err(Malformed);
        }
        self.from_h = u32::from_le_bytes([head[5], head[6], head[7], head[8]]);
        self.hours = head[9];
        self.places.clear();
        for bytes in body.chunks_exact(each) {
            let mut place = Place {
                at: position(bytes),
                hours: [Hour::default(); HOURS],
            };
            for (hour, bytes) in place
                .hours
                .iter_mut()
                .zip(bytes[PLACE..].as_chunks::<HOUR>().0)
            {
                *hour = Hour {
                    speed: bytes[0],
                    gust: bytes[1],
                    from: bytes[2],
                };
            }
            let _ = self.places.push(place);
        }
        Ok(())
    }

    /// The wind at `here` and `utc_s`; none outside its hours or far from
    /// its places.
    #[inline(never)]
    pub fn at(&self, here: LatLon, utc_s: u64) -> Option<Wind> {
        let since = utc_s.checked_sub(u64::from(self.from_h) * HOUR_S)?;
        let hour = usize::try_from(since / HOUR_S).ok()?;
        if hour + 1 >= usize::from(self.hours) {
            return None;
        }
        let share = (since % HOUR_S) as f32 / HOUR_S as f32;
        let (mut from, mut weights) = ((0.0, 0.0), 0.0);
        let (mut speed, mut gust) = (0.0, 0.0);
        let mut nearest = f32::INFINITY;
        for place in &self.places {
            let away = apart(here, place.at);
            nearest = nearest.min(away);
            let away = away.max(NEAREST_M) / NEAREST_M;
            let weight = 1.0 / (away * away);
            let wind = between(
                place.hours[hour].wind(),
                place.hours[hour + 1].wind(),
                share,
            );
            from = (from.0 + wind.from.0 * weight, from.1 + wind.from.1 * weight);
            speed += wind.speed * weight;
            gust += wind.gust * weight;
            weights += weight;
        }
        (nearest <= REACH_M).then(|| Wind {
            from,
            speed: speed / weights,
            gust: gust / weights,
        })
    }

    /// Whether to ask for another: this one is old, ends soon or misses one
    /// of the places `wanted`.
    pub fn lacks(&self, wanted: &Wanted, utc_s: u64) -> bool {
        let now_h = (utc_s / HOUR_S) as u32;
        let end_h = self.from_h.saturating_add(u32::from(self.hours));
        let covered = |&(lat, lon): &(i16, i16)| {
            let at = (i32::from(lat) * STEP_E7, i32::from(lon) * STEP_E7);
            let mut places = self.places.iter();
            places.any(|place| apart(at, place.at) <= COVERS_M)
        };
        !wanted.is_empty()
            && (self.is_empty()
                || now_h.abs_diff(self.from_h) >= REFRESH_H
                || end_h < now_h + LEAST_LEFT_H
                || !wanted.iter().all(covered))
    }
}

/// The places a ride from `here` along `course` needs a forecast for: here
/// and evenly along the course, or here and round about without one.
#[inline(never)]
pub fn wanted(
    here: Option<LatLon>,
    course: impl Iterator<Item = LatLon> + Clone,
    course_m: u32,
) -> Wanted {
    let mut places = Wanted::new();
    let mut want = |(lat, lon): LatLon| {
        let tenths = |e7: i32, most: i32| {
            let half = STEP_E7 / 2;
            let tenths = (e7.saturating_add(half)).div_euclid(STEP_E7);
            tenths.clamp(-most * 10, most * 10) as i16
        };
        let place = (tenths(lat, LAT_MOST), tenths(lon, LON_MOST));
        if !places.contains(&place) {
            let _ = places.push(place);
        }
    };
    if let Some(here) = here {
        want(here);
    }
    let room = PLACES - usize::from(here.is_some());
    let mut course = course.peekable();
    if let Some(&start) = course.peek() {
        let every = course_m as f32 / (room - 1) as f32;
        let (mut before, mut gone, mut due) = (start, 0.0, 0.0);
        for (index, point) in course.enumerate() {
            gone += apart(before, point);
            before = point;
            if index == 0 || gone >= due {
                want(point);
                due = gone + every;
            }
        }
        want(before);
    } else if let Some((lat, lon)) = here {
        let north = (AROUND_M / M_PER_E7) as i32;
        // Near a pole a degree of longitude is no distance: stay in range.
        let east = (AROUND_M / east_per_e7(lat).max(M_PER_E7 / 10.0)) as i32;
        let across = |lon: i32, by: i32| {
            let lon = i64::from(lon) + i64::from(by);
            let turn = 3_600_000_000;
            ((lon + turn / 2).rem_euclid(turn) - turn / 2) as i32
        };
        want((lat.saturating_add(north), lon));
        want((lat, across(lon, east)));
        want((lat.saturating_sub(north), lon));
        want((lat, across(lon, -east)));
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    const HERE: LatLon = (481_370_000, 115_750_000);
    /// 21 December 2026, 10:00 UTC.
    const TEN_H: u32 = 499_402;
    const TEN_S: u64 = TEN_H as u64 * HOUR_S;
    const NORTH: u16 = 0;
    const EAST: u16 = TURN / 4;

    /// A place where every hour is `(speed, gust, from)`.
    fn steady(at: LatLon, hour: (u8, u8, u8), hours: usize) -> (LatLon, Vec<(u8, u8, u8)>) {
        (at, std::vec![hour; hours])
    }

    /// A place and its speed, gust and direction each hour.
    type Hourly = (LatLon, Vec<(u8, u8, u8)>);

    fn encode(places: &[Hourly]) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        bytes.push(VERSION);
        bytes.extend(TEN_H.to_le_bytes());
        bytes.extend([places[0].1.len() as u8, places.len() as u8]);
        for ((lat, lon), hours) in places {
            bytes.extend(lat.to_le_bytes());
            bytes.extend(lon.to_le_bytes());
            bytes.extend(
                hours
                    .iter()
                    .flat_map(|&(speed, gust, from)| [speed, gust, from]),
            );
        }
        bytes
    }

    fn forecast(places: &[Hourly]) -> Forecast {
        let mut forecast = Forecast::new();
        forecast.receive(&encode(places)).unwrap();
        forecast
    }

    #[test]
    fn the_same_wind_is_ahead_behind_or_beside_by_the_way_ridden() {
        // From the west.
        let forecast = forecast(&[steady(HERE, (20, 35, 192), 24)]);
        let wind = forecast.at(HERE, TEN_S).unwrap();
        assert_eq!(wind.from_degrees(), 270);
        let met = |heading| {
            let met = wind.met(heading);
            assert_eq!((met.speed, met.gust), (20, 35));
            met.head.zip(met.cross)
        };
        assert_eq!(met(Some(3 * EAST)), Some((20, 0)), "west, into it");
        assert_eq!(met(Some(EAST)), Some((-20, 0)), "east, with it");
        assert_eq!(met(Some(NORTH)), Some((0, -20)), "north, from the left");
        assert_eq!(met(Some(2 * EAST)), Some((0, 20)), "south, from the right");
        assert_eq!(met(Some(TURN / 8 * 7)), Some((14, -14)), "north-west");
        assert_eq!(met(None), None, "at rest");
    }

    #[test]
    fn the_wind_turns_and_grows_between_hours() {
        let hours = [(10, 20, 0), (30, 40, 0), (30, 40, 64)];
        let forecast = forecast(&[(HERE, hours.to_vec())]);
        let half = forecast.at(HERE, TEN_S + 1_800).unwrap().met(Some(NORTH));
        assert_eq!((half.speed, half.gust, half.head), (20, 30, Some(20)));
        // From north to east it passes north-east, not calm or north.
        let turning = forecast.at(HERE, TEN_S + 5_400).unwrap();
        assert_eq!(turning.from_degrees(), 45);
        assert_eq!(turning.met(None).speed, 30);
        assert_eq!(forecast.at(HERE, TEN_S - 1), None, "before it");
        assert!(forecast.at(HERE, TEN_S + 7_199).is_some());
        assert_eq!(forecast.at(HERE, TEN_S + 7_200), None, "after it");
    }

    #[test]
    fn north_by_a_little_either_way_averages_to_north() {
        let forecast = forecast(&[(HERE, std::vec![(20, 20, 250), (20, 20, 6)])]);
        let wind = forecast.at(HERE, TEN_S + 1_800).unwrap();
        assert!(matches!(wind.from_degrees(), 0 | 359));
        assert_eq!(wind.met(Some(NORTH)).head, Some(20));
    }

    #[test]
    fn nearer_places_count_for_more_and_far_ones_for_nothing() {
        let away = (HERE.0 + 3_000_000, HERE.1);
        let forecast = forecast(&[steady(HERE, (10, 10, 0), 24), steady(away, (30, 30, 0), 24)]);
        let speed = |lat: i32| {
            let wind = forecast.at((HERE.0 + lat, HERE.1), TEN_S);
            wind.map(|wind| wind.met(None).speed)
        };
        assert_eq!(speed(0), Some(10));
        assert_eq!(speed(1_500_000), Some(20));
        assert_eq!(speed(3_000_000), Some(30));
        assert_eq!(speed(20_000_000), None, "190 km off");
    }

    #[test]
    fn what_is_no_forecast_leaves_the_last_one() {
        let good = encode(&[steady(HERE, (10, 10, 0), 24)]);
        let mut forecast = Forecast::new();
        forecast.receive(&good).unwrap();
        let most: Vec<_> = (0..PLACES)
            .map(|_| steady(HERE, (10, 10, 0), HOURS))
            .collect();
        assert_eq!(encode(&most).len(), MAX_BYTES);
        for (at, value) in [
            (0, 0),
            (4, 2),
            (9, 1),
            (9, 25),
            (9, 23),
            (10, 0),
            (10, 2),
            (14, 127),
        ] {
            let mut bad = good.clone();
            bad[at] = value;
            assert_eq!(forecast.receive(&bad), Err(Malformed), "{at} {value}");
        }
        for cut in 0..good.len() {
            assert_eq!(forecast.receive(&good[..cut]), Err(Malformed), "{cut}");
        }
        assert!(forecast.at(HERE, TEN_S).is_some());
    }

    #[test]
    fn without_a_course_it_asks_for_here_and_round_about() {
        let none = core::iter::empty();
        assert!(wanted(None, none.clone(), 0).is_empty());
        let places = wanted(Some(HERE), none.clone(), 0);
        assert_eq!(
            places,
            [(481, 116), (484, 116), (481, 120), (478, 116), (481, 111)]
        );
        // Across the antimeridian and at a pole every place is a real one.
        for here in [(0, 1_799_000_000), (899_999_999, -1_799_999_999)] {
            for (lat, lon) in wanted(Some(here), none.clone(), 0) {
                assert!(
                    lat.abs() <= 900 && lon.abs() <= 1_800,
                    "{here:?}: {lat} {lon}"
                );
            }
        }
    }

    #[test]
    fn a_course_is_covered_from_end_to_end() {
        // 200 km north, a point every 100 m.
        let course = (0..2_000).map(|i| (HERE.0 + i * 8_993, HERE.1));
        let places = wanted(Some(HERE), course.clone(), 199_900);
        // The start is here, so it is asked for once.
        assert_eq!(places.len(), PLACES - 1);
        let forecast = forecast(
            &places
                .iter()
                .map(|&(lat, lon)| {
                    let at = (i32::from(lat) * STEP_E7, i32::from(lon) * STEP_E7);
                    steady(at, (10, 10, 0), 24)
                })
                .collect::<Vec<_>>(),
        );
        for point in course {
            assert!(forecast.at(point, TEN_S).is_some(), "{point:?}");
        }
        assert!(!forecast.lacks(&places, TEN_S));
        // A short loop is one place, asked for once.
        let lap = (0..100).map(|i| (HERE.0 + (i % 50) * 1_000, HERE.1));
        assert_eq!(wanted(Some(HERE), lap, 1_100).len(), 1);
    }

    #[test]
    fn it_asks_again_when_old_ending_or_elsewhere() {
        let here = wanted(Some(HERE), core::iter::empty(), 0);
        let there = wanted(Some((HERE.0 + 10_000_000, HERE.1)), core::iter::empty(), 0);
        let covering = |hours| {
            let places = here.iter().map(|&(lat, lon)| {
                let at = (i32::from(lat) * STEP_E7, i32::from(lon) * STEP_E7);
                steady(at, (10, 10, 0), hours)
            });
            forecast(&places.collect::<Vec<_>>())
        };
        let day = covering(24);
        assert!(!day.lacks(&here, TEN_S));
        assert!(!day.lacks(&here, TEN_S + 3 * HOUR_S - 1));
        assert!(day.lacks(&here, TEN_S + 3 * HOUR_S), "three hours old");
        assert!(day.lacks(&there, TEN_S), "110 km north");
        assert!(covering(8).lacks(&here, TEN_S), "ends within the ride");
        assert!(Forecast::new().lacks(&here, TEN_S), "none yet");
        assert!(
            !Forecast::new().lacks(&Wanted::new(), TEN_S),
            "nowhere to ask for"
        );
    }
}
