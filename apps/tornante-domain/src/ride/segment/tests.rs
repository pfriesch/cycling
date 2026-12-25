use super::*;
use crate::kept::segments::{put, testing};
use crate::testing::formatted;
use std::boxed::Box;
use std::vec::Vec;

/// Metres north and east of a point in the Alps, in 1e-6 degrees.
fn micro((north, east): (f64, f64)) -> (i32, i32) {
    let lat = 46.5 + north / 111_195.08;
    let lon = 10.45 + east / (111_195.08 * 46.5f64.to_radians().cos());
    ((lat * 1e6).round() as i32, (lon * 1e6).round() as i32)
}

fn e7(at: (f64, f64)) -> (i32, i32) {
    let (lat, lon) = micro(at);
    (lat * 10, lon * 10)
}

/// North for a kilometre at 5%, a point every 100 m; the best ride took 3
/// minutes: the first half in 60 s, the second in 120 s.
fn hill(splits: bool) -> Vec<u8> {
    let points: Vec<_> = (0..=10)
        .map(|k| {
            let s = if k <= 5 { k * 12 } else { 60 + (k - 5) * 24 };
            let s = if splits { s } else { 0 };
            (
                micro((f64::from(k) * 100.0, 0.0)),
                5_000 + k as i16 * 50,
                s as u16,
            )
        })
        .collect();
    testing::record(7, "Hill", 180, splits, &points)
}

fn kept(records: &[Vec<u8>]) -> Box<Segments> {
    let mut region = formatted();
    let mut segments = Box::new(Segments::new());
    for record in records {
        put(&mut region, &mut segments, record).unwrap();
    }
    segments
}

struct Ride {
    segments: Box<Segments>,
    chase: Chase,
    now: u64,
    at: (f64, f64),
    events: Vec<Event>,
}

impl Ride {
    fn from(records: &[Vec<u8>], at: (f64, f64)) -> Self {
        let mut ride = Self {
            segments: kept(records),
            chase: Chase::new(),
            now: 1_000,
            at,
            events: Vec::new(),
        };
        ride.fix();
        ride
    }

    fn fix(&mut self) {
        let fix = Some((e7(self.at), self.now));
        self.events
            .extend(self.chase.observe(&self.segments, fix, self.now));
    }

    /// Ride straight to `to` at `speed` metres a second, a fix a second.
    fn to(&mut self, to: (f64, f64), speed: f64) {
        loop {
            let (north, east) = (to.0 - self.at.0, to.1 - self.at.1);
            let left = north.hypot(east);
            if left < 0.01 {
                return;
            }
            let share = (speed / left).min(1.0);
            self.at = (self.at.0 + north * share, self.at.1 + east * share);
            self.now += 1_000;
            self.fix();
        }
    }

    fn shown(&self) -> Option<Leg> {
        let shown = self.chase.shown(&self.segments, self.now)?;
        Some(shown.leg)
    }

    fn finish(&self) -> Finish {
        match self.events.last() {
            Some(Event::Finished(finish)) => *finish,
            events => panic!("no finish last: {events:?}"),
        }
    }
}

#[test]
fn a_segment_is_announced_timed_and_finished() {
    let mut ride = Ride::from(&[hill(true)], (-500.0, 0.0));
    ride.to((-100.0, 0.0), 8.0);
    assert_eq!(ride.events, [Event::Near]);
    let Some(Leg::Before { start_mm }) = ride.shown() else {
        panic!("{:?}", ride.shown());
    };
    assert!((99_000..=101_000).contains(&start_mm), "{start_mm}");
    // 1,000 m at 7 m/s from a start and an end that fall between fixes.
    ride.to((1_100.0, 3.0), 7.0);
    let finish = ride.finish();
    assert_eq!(ride.events.len(), 3, "{:?}", ride.events);
    assert!((142_000..=143_700).contains(&finish.time_ms), "{finish:?}");
    assert_eq!(finish.before_s, Some(180));
    assert!(finish.best());
    assert_eq!(ride.shown(), Some(Leg::After(finish)));
    ride.to((1_300.0, 3.0), 7.0);
    assert_eq!(ride.shown(), None);
}

#[test]
fn the_gap_is_to_where_the_best_ride_was_at_the_same_place() {
    let ahead_at = |splits, metres| {
        let mut ride = Ride::from(&[hill(splits)], (-50.0, 0.0));
        ride.to((metres, 0.0), 5.0);
        match ride.shown() {
            Some(Leg::On { ahead_s, .. }) => ahead_s.unwrap(),
            shown => panic!("{shown:?}"),
        }
    };
    // 500 m at 5 m/s takes 100 s; the best was there after 60, or after 90
    // had it been ridden evenly.
    assert_eq!(ahead_at(true, 500.0), -40);
    assert_eq!(ahead_at(false, 500.0), -10);
    // 900 m take 180 s; the best took 156.
    assert_eq!(ahead_at(true, 900.0), -24);
}

#[test]
fn a_stop_keeps_the_clock_running() {
    let mut ride = Ride::from(&[hill(true)], (-50.0, 0.0));
    ride.to((500.0, 0.0), 10.0);
    for _ in 0..60 {
        ride.now += 1_000;
        ride.fix();
    }
    ride.to((1_050.0, 0.0), 10.0);
    let finish = ride.finish();
    assert!((158_000..=162_000).contains(&finish.time_ms), "{finish:?}");
}

#[test]
fn a_segment_counts_only_in_its_own_direction_and_on_its_road() {
    let mut back = Ride::from(&[hill(true)], (1_300.0, 0.0));
    back.to((-200.0, 0.0), 8.0);
    assert!(!back.events.contains(&Event::Started), "{:?}", back.events);
    let mut beside = Ride::from(&[hill(true)], (-200.0, 60.0));
    beside.to((1_200.0, 60.0), 8.0);
    assert!(!beside.events.contains(&Event::Started));
}

#[test]
fn turning_off_gives_the_segment_up() {
    let mut ride = Ride::from(&[hill(true)], (-50.0, 0.0));
    ride.to((400.0, 0.0), 8.0);
    ride.to((400.0, 200.0), 8.0);
    assert_eq!(ride.events.last(), Some(&Event::Left));
    assert_eq!(ride.shown(), None);
}

#[test]
fn a_short_detour_does_not() {
    let mut ride = Ride::from(&[hill(true)], (-50.0, 0.0));
    ride.to((400.0, 0.0), 8.0);
    ride.to((440.0, 60.0), 8.0);
    ride.to((480.0, 0.0), 8.0);
    ride.to((1_050.0, 0.0), 8.0);
    assert!(matches!(ride.events.last(), Some(Event::Finished(_))));
}

#[test]
fn a_loop_ends_where_it_started_only_after_the_lap() {
    let corners = [
        (0.0, 0.0),
        (400.0, 0.0),
        (400.0, 400.0),
        (0.0, 400.0),
        (0.0, 0.0),
        (60.0, 0.0),
    ];
    let points: Vec<_> = corners.iter().map(|&at| (micro(at), 0, 0)).collect();
    let mut ride = Ride::from(
        &[testing::record(9, "Lap", 0, false, &points)],
        (-60.0, 0.0),
    );
    for &corner in &corners[1..5] {
        ride.to(corner, 10.0);
        assert!(matches!(ride.shown(), Some(Leg::On { .. })), "{corner:?}");
    }
    ride.to((100.0, 0.0), 10.0);
    let finish = ride.finish();
    // 1,660 m at 10 m/s, and the seconds the corners round to.
    assert!((165_000..=168_000).contains(&finish.time_ms), "{finish:?}");
    assert_eq!(finish.before_s, None);
    assert!(finish.best());
}

#[test]
fn a_new_best_is_the_one_to_beat_next_time() {
    let mut ride = Ride::from(&[hill(true)], (-50.0, 0.0));
    ride.to((1_050.0, 0.0), 10.0);
    ride.chase.keep_best(&mut ride.segments);
    let segment = ride.segments.get(0).unwrap();
    assert_eq!(segment.best_s(), Some(100));
    assert_eq!(segment.best_ms_at(500_000).unwrap().div_ceil(1_000), 50);
    assert_eq!(segment.points().last().unwrap().best_s, 100);
}

#[test]
fn a_slower_ride_leaves_the_best() {
    let mut ride = Ride::from(&[hill(true)], (-50.0, 0.0));
    ride.to((1_050.0, 0.0), 4.0);
    assert!(!ride.finish().best());
    ride.chase.keep_best(&mut ride.segments);
    assert_eq!(ride.segments.get(0).unwrap().best_s(), Some(180));
}

#[test]
fn the_best_rides_place_and_time_agree() {
    let segments = kept(&[hill(true)]);
    let segment = segments.get(0).unwrap();
    for along_mm in (0..1_000_000).step_by(50_000) {
        let ms = segment.best_ms_at(along_mm).unwrap();
        let back = segment.best_along_mm(ms).unwrap();
        assert!(back.abs_diff(along_mm) < 100, "{along_mm} gives {back}");
    }
    assert_eq!(segment.average_grade_tenths(), 50);
    assert_eq!(segment.grade_tenths(500_000), 50);
    assert!(segment.altitude_dm(550_000).abs_diff(5_275) <= 1);
}

impl Ride {
    fn stand(&mut self, seconds: u32) {
        for _ in 0..seconds {
            self.now += 1_000;
            self.fix();
        }
    }

    fn starts(&self) -> usize {
        let started = self.events.iter().filter(|&&event| event == Event::Started);
        started.count()
    }
}

#[test]
fn a_stop_by_either_line_costs_its_time_and_no_start() {
    let mut ride = Ride::from(&[hill(true)], (-50.0, 0.0));
    ride.to((-3.0, 0.0), 10.0);
    ride.stand(20);
    ride.to((997.0, 0.0), 10.0);
    ride.stand(60);
    ride.to((1_050.0, 0.0), 10.0);
    let finish = ride.finish();
    assert!((159_000..=162_000).contains(&finish.time_ms), "{finish:?}");
}

/// 1 km out and back on one road.
fn out_and_back() -> Vec<u8> {
    let out = (0..=10).chain((0..10).rev());
    let points: Vec<_> = out
        .map(|k| (micro((f64::from(k) * 100.0, 0.0)), 0, 0))
        .collect();
    testing::record(8, "Out and back", 0, false, &points)
}

#[test]
fn the_way_out_is_not_taken_for_the_way_back() {
    let mut ride = Ride::from(&[out_and_back()], (-50.0, 0.0));
    ride.to((400.0, 0.0), 10.0);
    ride.stand(60);
    // And a tunnel without a fix.
    ride.now += 60_000;
    ride.at = (800.0, 0.0);
    ride.fix();
    let Some(Leg::On { along_mm, .. }) = ride.shown() else {
        panic!("{:?}", ride.shown());
    };
    assert!((790_000..=810_000).contains(&along_mm), "{along_mm}");
    ride.to((1_000.0, 0.0), 10.0);
    ride.to((-50.0, 0.0), 10.0);
    assert!(
        matches!(ride.events.last(), Some(Event::Finished(_))),
        "{:?}",
        ride.events
    );
}

#[test]
fn every_lap_of_a_loop_is_timed() {
    let corners = [
        (0.0, 0.0),
        (200.0, 0.0),
        (200.0, 400.0),
        (-200.0, 400.0),
        (-200.0, 0.0),
        (0.0, 0.0),
    ];
    let loops = |past: f64| {
        let ends = corners
            .iter()
            .copied()
            .chain((past > 0.0).then_some((past, 0.0)));
        let points: Vec<_> = ends.map(|at| (micro(at), 0, 0)).collect();
        testing::record(9, "Lap", 0, false, &points)
    };
    // The end on the start line, and a little past it.
    for past in [0.0, 30.0] {
        let mut ride = Ride::from(&[loops(past)], (-60.0, 0.0));
        ride.to((0.0, 0.0), 10.0);
        for _ in 0..4 {
            for &corner in &corners[1..] {
                ride.to(corner, 9.7);
            }
        }
        ride.to((100.0, 0.0), 9.7);
        let laps: Vec<_> = (ride.events.iter())
            .filter_map(|event| match event {
                Event::Finished(finish) => Some(finish.seconds()),
                _ => None,
            })
            .collect();
        assert_eq!(
            (laps.len(), ride.starts()),
            (4, 5),
            "{past}: {:?}",
            ride.events
        );
        let took = 164..=(170 + past as u32 / 8);
        assert!(
            laps.iter().all(|lap| took.contains(lap)),
            "{past}: {laps:?}"
        );
    }
}

#[test]
fn coming_back_to_the_line_starts_the_clock_again() {
    let mut ride = Ride::from(&[hill(true)], (-50.0, 0.0));
    ride.to((30.0, 0.0), 5.0);
    ride.to((-20.0, 0.0), 5.0);
    ride.to((1_050.0, 0.0), 10.0);
    let finish = ride.finish();
    assert!((99_000..=101_000).contains(&finish.time_ms), "{finish:?}");
    assert_eq!(ride.starts(), 1);
}

#[test]
fn a_bend_in_the_approach_announces_the_start_once() {
    let mut ride = Ride::from(&[hill(true)], (-280.0, 0.0));
    ride.to((-200.0, 0.0), 8.0);
    ride.to((-240.0, 20.0), 8.0);
    ride.to((-100.0, 0.0), 8.0);
    assert_eq!(ride.events, [Event::Near]);
    // Riding away from it ends it.
    ride.to((-260.0, 0.0), 8.0);
    assert_eq!(ride.shown(), None);
}

#[test]
fn a_best_ride_that_stood_at_the_start_is_still_somewhere() {
    let mut segments = kept(&[hill(true)]);
    segments.items[0].points[0].best_s = 3;
    assert_eq!(segments.get(0).unwrap().best_along_mm(0), Some(0));
}

#[test]
fn a_segments_climbing_says_what_road_it_is() {
    let of = |heights: &[i16]| {
        let points: Vec<_> = (heights.iter().enumerate())
            .map(|(k, &m)| (micro((k as f64 * 500.0, 0.0)), 5_000 + m * 10, 0))
            .collect();
        let segments = kept(&[testing::record(1, "Road", 0, false, &points)]);
        segments.get(0).unwrap().terrain()
    };
    assert_eq!(of(&[0, 30, 60]), Terrain::Mountain);
    assert_eq!(of(&[60, 30, 0]), Terrain::Mountain);
    assert_eq!(of(&[0, 2, 0, 3]), Terrain::Flat);
    // A climb after a flat, and a hill up and down.
    assert_eq!(of(&[0, 1, 0, 1, 40]), Terrain::Both);
    assert_eq!(of(&[0, 40, 0]), Terrain::Both);
}
