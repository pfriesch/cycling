use super::*;
use crate::kept::course::{
    Files, delete, delete_heights, load_heights, save as save_course, save_heights,
};
use crate::kept::library::{self, New, Replace, Source};
use crate::ride::climb::{Category, STEP_MM};
use crate::ride::climb_ahead::Forecast;
use crate::ride::course::gpx::Gpx;
use crate::ride::course::{Builder, Course, key};
use crate::testing::{Region, ahead, formatted, put};
use device_api::bulk::{self, Error as MediaError, ReadWrite, SECTOR_SIZE};
use firmware_services::{files, volume};
use std::boxed::Box;
use std::format;
use std::vec::Vec;

/// A synthetic place near latitude 10, longitude 0: metres east and north.
fn at(east: f64, north: f64) -> Point {
    let (lat, lon) = (10.0f64, 0.0f64);
    let lat_e7 = ((lat + north / 111_195.0) * 1e7).round() as i32;
    let lon_e7 = ((lon + east / (111_195.0 * lat.to_radians().cos())) * 1e7).round() as i32;
    Point::new(lat_e7, lon_e7).unwrap()
}

fn straight(m: f64) -> Point {
    at(0.0, m)
}

fn built(
    points: impl IntoIterator<Item = (Point, Option<f64>)>,
) -> (Box<Course>, Box<Heights>, bool) {
    let mut course = Box::new(Course::empty());
    let mut heights = Box::new(Heights::new());
    let mut builder = Builder::new();
    builder.start(&mut course, &mut *heights);
    for (point, elevation) in points {
        builder.push(&mut course, point, &mut *heights);
        if let Some(metres) = elevation {
            heights.height((metres * 10.0).round() as i32);
        }
    }
    builder.finish(&mut course, &mut *heights);
    let ok = heights.finish(&course);
    (course, heights, ok)
}

/// A dead-straight road of `length_m` with points every `spacing_m`,
/// elevations from `elevation(metres)` when it gives one.
fn straight_route(
    length_m: f64,
    spacing_m: f64,
    elevation: impl Fn(f64) -> Option<f64>,
) -> (Box<Course>, Box<Heights>, bool) {
    let count = (length_m / spacing_m).ceil() as usize;
    let points: Vec<_> = (0..=count)
        .map(|k| {
            let m = (k as f64 * spacing_m).min(length_m);
            (straight(m), elevation(m))
        })
        .collect();
    built(points)
}

fn encoded(heights: &Heights) -> Vec<u8> {
    let mut bytes = Vec::new();
    encode(heights, |piece| bytes.extend_from_slice(piece));
    bytes
}

fn decoded(bytes: &[u8], heights: &mut Heights) -> Result<Option<()>, ()> {
    let read = |offset: u32, out: &mut [u8]| {
        let start = offset as usize;
        let piece = bytes.get(start..start + out.len()).ok_or(())?;
        out.copy_from_slice(piece);
        Ok(())
    };
    decode(bytes.len() as u32, read, heights)
}

fn file(region: &mut Region, name: &str) -> Option<Vec<u8>> {
    let mut sector = [0; SECTOR_SIZE];
    let mut store = volume::open(region, &volume::FILES, &mut sector).unwrap();
    let dir = files::mount(&mut store, &mut sector).unwrap();
    let entry = dir
        .find(&mut store, &files::Name::new(name).unwrap(), &mut sector)
        .unwrap()?;
    let mut bytes = std::vec![0; entry.length as usize];
    dir.read(&mut store, &entry, 0, &mut bytes, &mut sector)
        .unwrap();
    Some(bytes)
}

#[test]
fn zeroed_memory_is_an_empty_profile() {
    let zeroed: Box<Heights> = unsafe { Box::new_zeroed().assume_init() };
    assert!(zeroed.is_empty());
    assert_eq!(zeroed.length_mm(), 0);
    assert_eq!(zeroed.key(), 0);
    assert_eq!(zeroed.dm(0), None);
    assert_eq!(zeroed.dm(1_000), None);
    let mut copy = Heights::default();
    assert!(copy.is_empty());
    assert_eq!(copy.dm(0), None);
    copy.clear();
    assert!(copy.is_empty());
    assert!(zeroed.climbs(&Course::empty()).is_empty());
    // An empty profile does not decode: a file needs at least two samples.
    let bytes = encoded(&zeroed);
    let mut back = heights_fresh();
    assert_eq!(decoded(&bytes, &mut back), Ok(None));
    assert!(back.is_empty());
}

fn heights_fresh() -> Box<Heights> {
    Box::new(Heights::new())
}

#[test]
fn a_uniform_profile_stays_within_a_metre_over_a_hundred_kilometres() {
    let (course, heights, ok) = straight_route(100_000.0, 10.0, |m| Some(100.0 + m * 0.01));
    assert!(ok);
    assert!(!heights.is_empty());
    assert!(
        course.points().len() < 2048,
        "{} points",
        course.points().len()
    );
    assert!(
        heights.step_mm > STEP_MM as u32,
        "the step doubled: {}",
        heights.step_mm
    );
    assert!(heights.len as usize <= SAMPLES);
    let expected = |mm: u64| 100.0 + (mm as f64 / 1000.0) * 0.01;
    for mm in [0u64, 12_345_000, 50_000_000, 99_000_000] {
        let got = heights.dm(mm).expect("known") as f64 / 10.0;
        let want = expected(mm);
        assert!(
            (got - want).abs() <= 1.0,
            "at {mm} mm: got {got} m, want {want} m"
        );
    }
    let end = u64::from(heights.length_mm());
    let got = heights.dm(end).expect("the end is known") as f64 / 10.0;
    assert!((got - expected(end)).abs() <= 1.0, "{got}");
    assert_eq!(heights.key(), key(&course));
    assert!(heights.dm(end + 1).is_none());
}

#[test]
fn a_summit_midway_along_a_thinned_straight_road_survives() {
    let length = 100_000.0;
    let summit = |m: f64| {
        let rise = 300.0 - ((m - 50_000.0).abs() / 2_000.0) * 300.0;
        Some(100.0 + rise.max(0.0))
    };
    let (course, heights, ok) = straight_route(length, 20.0, summit);
    assert!(ok);
    assert!(course.points().len() < 2048);
    let top = heights.dm(50_000_000).expect("the summit") as f64 / 10.0;
    assert!((top - 400.0).abs() <= 2.0, "{top} m at the summit");
    let shoulder = heights.dm(49_000_000).expect("the shoulder") as f64 / 10.0;
    assert!(
        (shoulder - 250.0).abs() <= 3.0,
        "{shoulder} m on the shoulder"
    );
}

#[test]
fn a_gap_over_five_hundred_metres_is_unknown() {
    let (_, heights, ok) = built([
        (straight(0.0), Some(100.0)),
        (straight(500.0), None),
        (straight(1_000.0), Some(200.0)),
        (straight(1_200.0), None),
    ]);
    assert!(ok);
    assert_eq!(heights.dm(0), Some(1_000));
    assert_eq!(heights.dm(1_000_000), Some(2_000));
    assert_eq!(heights.dm(500_000), None);
    assert_eq!(heights.dm(400_000), None);

    let (_, close, ok) = built([(straight(0.0), Some(100.0)), (straight(400.0), Some(140.0))]);
    assert!(ok);
    let middle = close.dm(200_000).expect("known");
    assert!((1_195..=1_205).contains(&middle), "{middle}");
}

#[test]
fn points_without_heights_give_an_empty_profile() {
    let (_, heights, ok) = built([
        (straight(0.0), None),
        (straight(100.0), None),
        (straight(200.0), None),
    ]);
    assert!(!ok);
    assert!(heights.is_empty());
    assert_eq!(heights.dm(0), None);

    let gpx = b"<gpx><trk><trkseg><trkpt lat=\"10\" lon=\"0\"/>\
        <trkpt lat=\"10.001\" lon=\"0\"/><trkpt lat=\"10.002\" lon=\"0\"/></trkseg></trk></gpx>";
    let mut course = Box::new(Course::empty());
    let mut heights = heights_fresh();
    let mut reader = Gpx::new();
    reader.start(&mut course, &mut *heights);
    reader.feed(gpx, &mut course, &mut *heights);
    assert_eq!(reader.finish(&mut course, &mut *heights), Ok(()));
    assert!(!heights.finish(&course));
    assert!(heights.is_empty());
}

#[test]
fn the_profile_file_round_trips_and_refuses_damage_and_truncation() {
    let (_, heights, ok) = straight_route(1_000.0, 20.0, |m| Some(50.0 + m * 0.02));
    assert!(ok);
    let bytes = encoded(&heights);
    let mut back = heights_fresh();
    assert_eq!(decoded(&bytes, &mut back), Ok(Some(())));
    assert_eq!(back.key(), heights.key());
    assert_eq!(back.length_mm(), heights.length_mm());
    assert_eq!(back.is_empty(), heights.is_empty());
    for mm in [0, 123_000, 500_000, u64::from(heights.length_mm())] {
        assert_eq!(back.dm(mm), heights.dm(mm), "at {mm} mm");
    }
    for at in 0..bytes.len() {
        let mut damaged = bytes.clone();
        damaged[at] ^= 1;
        let mut out = heights_fresh();
        assert_eq!(decoded(&damaged, &mut out), Ok(None), "byte {at}");
        assert!(out.is_empty(), "byte {at}");
    }
    for length in 0..bytes.len() {
        let mut out = heights_fresh();
        assert_eq!(
            decoded(&bytes[..length], &mut out),
            Ok(None),
            "{length} bytes"
        );
        assert!(out.is_empty(), "{length} bytes");
    }
    let mut longer = bytes.clone();
    longer.push(0);
    let mut out = heights_fresh();
    assert_eq!(decoded(&longer, &mut out), Ok(None));
    // A corrupt but resealed step that is not a power-of-two multiple of
    // 20 m still fails validation.
    for step in [0u32, 1, 20_001, 30_000] {
        let mut other = bytes.clone();
        put_u32(&mut other, 12, step);
        let body = other.len() - 4;
        let crc = firmware_services::checksum::crc32(&other[..body]);
        put_u32(&mut other, body, crc);
        let mut out = heights_fresh();
        assert_eq!(decoded(&other, &mut out), Ok(None), "step {step}");
        assert!(out.is_empty());
    }
}

#[test]
fn a_cut_write_or_another_courses_file_reads_as_none() {
    let (first_course, first, ok) = straight_route(800.0, 20.0, |m| Some(20.0 + m * 0.01));
    assert!(ok);
    let (second_course, second, ok) =
        built([(straight(0.0), Some(200.0)), (straight(400.0), Some(240.0))]);
    assert!(ok);
    let mut region = formatted();
    save_course(&mut region, Files::LEGACY, &first_course).unwrap();
    save_heights(&mut region, Files::LEGACY, &first).unwrap();
    let mut out = heights_fresh();
    assert_eq!(
        load_heights(&mut region, Files::LEGACY, key(&first_course), &mut out),
        Ok(true)
    );
    assert_eq!(out.key(), key(&first_course));
    assert_eq!(
        load_heights(&mut region, Files::LEGACY, key(&second_course), &mut out),
        Ok(false)
    );
    assert!(out.is_empty());
    for at in 0..encoded(&first).len() {
        let mut damaged = encoded(&first);
        damaged[at] ^= 0x20;
        let mut region = formatted();
        put(&mut region, "course-heights.dat", &damaged);
        let mut out = heights_fresh();
        assert_eq!(
            load_heights(&mut region, Files::LEGACY, key(&first_course), &mut out),
            Ok(false),
            "byte {at}"
        );
        assert!(out.is_empty());
    }

    let mut seen_new = false;
    for writes in 0.. {
        let mut media = Cut {
            region: region.clone(),
            writes,
        };
        let done = save_heights(&mut media, Files::LEGACY, &second).is_ok();
        let mut out = heights_fresh();
        let got = load_heights(
            &mut media.region,
            Files::LEGACY,
            key(&second_course),
            &mut out,
        )
        .unwrap();
        if got {
            assert_eq!(out.key(), key(&second_course));
            for mm in [0, 200_000, 400_000] {
                assert_eq!(out.dm(mm), Some(second.dm(mm).unwrap()));
            }
            seen_new = true;
        } else {
            assert!(out.is_empty());
        }
        if done {
            assert!(got, "{writes} writes");
            break;
        }
    }
    assert!(seen_new);
    let mut out = heights_fresh();
    assert_eq!(
        load_heights(&mut region, Files::LEGACY, key(&first_course), &mut out),
        Ok(true),
        "the old file is untouched until the commit"
    );
}

struct Cut {
    region: Region,
    writes: usize,
}

impl ReadWrite for Cut {
    fn entropy(&mut self) -> u64 {
        self.region.entropy()
    }
    fn owned_info(&mut self) -> Result<bulk::OwnedInfo, MediaError> {
        self.region.owned_info()
    }
    fn owned_read(&mut self, index: u64, out: &mut [u8]) -> Result<(), MediaError> {
        self.region.owned_read(index, out)
    }
    fn owned_write(&mut self, index: u64, input: &[u8]) -> Result<(), MediaError> {
        for (index, input) in (index..).zip(bulk::sectors(input)?) {
            if self.writes == 0 {
                return Err(MediaError::Failed);
            }
            self.writes -= 1;
            self.region.owned_write(index, input)?;
        }
        Ok(())
    }
}

#[test]
fn replacing_and_removing_a_course_leaves_no_heights_file() {
    let (mut course, heights, ok) = straight_route(800.0, 20.0, |m| Some(30.0 + m * 0.01));
    assert!(ok);
    course.set_name(b"FIRST");
    let mut region = formatted();
    let (library, entry) = library::add(
        &mut region,
        &mut course,
        None,
        Some(&heights),
        New {
            source: Source::Gpx,
            ascent_m: 0,
            replace: Replace::Nothing,
            activate: true,
        },
    )
    .unwrap();
    assert_eq!(library.entries().len(), 1);
    let first_slot = entry.files.number();
    let first_name = format!("course-{first_slot}-heights.dat");
    assert!(file(&mut region, &first_name).is_some());
    let mut stored = heights_fresh();
    assert_eq!(
        load_heights(&mut region, entry.files, entry.key, &mut stored),
        Ok(true)
    );
    assert_eq!(stored.key(), entry.key);
    for mm in [0, 400_000, u64::from(heights.length_mm())] {
        assert_eq!(stored.dm(mm), heights.dm(mm), "at {mm} mm");
    }

    let (mut second, _, ok) = built([(straight(0.0), Some(100.0)), (straight(300.0), Some(130.0))]);
    assert!(ok);
    second.set_name(b"SECOND");
    let (_, second_entry) = library::add(
        &mut region,
        &mut second,
        None,
        None,
        New {
            source: Source::Gpx,
            ascent_m: 0,
            replace: Replace::Course(entry.id),
            activate: true,
        },
    )
    .unwrap();
    assert_eq!(file(&mut region, &first_name), None);
    let second_name = format!("course-{}-heights.dat", second_entry.files.number());
    assert_eq!(file(&mut region, &second_name), None);

    // Removing a course removes its heights too.
    let (mut third, third_heights, ok) =
        built([(straight(0.0), Some(70.0)), (straight(400.0), Some(110.0))]);
    assert!(ok);
    third.set_name(b"THIRD");
    let (_, third_entry) = library::add(
        &mut region,
        &mut third,
        None,
        Some(&third_heights),
        New {
            source: Source::Gpx,
            ascent_m: 0,
            replace: Replace::Course(second_entry.id),
            activate: true,
        },
    )
    .unwrap();
    let third_name = format!("course-{}-heights.dat", third_entry.files.number());
    assert!(file(&mut region, &third_name).is_some());
    library::remove(&mut region, third_entry.id).unwrap();
    assert_eq!(file(&mut region, &third_name), None);
    let mut out = heights_fresh();
    assert_eq!(
        load_heights(&mut region, third_entry.files, key(&third), &mut out),
        Ok(false)
    );
    assert!(out.is_empty());
    // Direct deletion removes the heights file as well.
    save_heights(&mut region, Files::LEGACY, &heights).unwrap();
    assert!(file(&mut region, "course-heights.dat").is_some());
    delete(&mut region, Files::LEGACY).unwrap();
    assert_eq!(file(&mut region, "course-heights.dat"), None);
    delete_heights(&mut region, Files::LEGACY).unwrap();
}

#[test]
fn only_the_eight_biggest_climbs_are_kept_in_route_order() {
    // Ten 600 m climbs at 5% to 14%, separated by 1.4 km flats.
    let road = |m: f64| {
        let index = (m / 2_000.0).floor() as usize;
        let into = m - index as f64 * 2_000.0;
        let mut height = 0.0;
        for k in 0..index {
            height += 600.0 * (0.05 + 0.01 * k as f64);
        }
        height += into.min(600.0) * (0.05 + 0.01 * index as f64);
        Some(100.0 + height)
    };
    let (course, heights, ok) = straight_route(20_000.0, 20.0, road);
    assert!(ok);
    let climbs = heights.climbs(&course);
    assert_eq!(climbs.len(), 8);
    let mut previous = None;
    for index in 0..8 {
        let climb = climbs.get(index).unwrap();
        assert_eq!(climb.name(), format!("CLIMB {}", index + 1));
        let start = climb.lat_e7 as f64;
        if let Some(last) = previous {
            assert!(start >= last, "route order");
        }
        previous = Some(start);
        assert!(climb.gain_m >= 40, "{climb:?}");
    }
    // The two smallest climbs (30 m and 36 m) are dropped.
    let retained: Vec<u16> = (0..8)
        .map(|index| climbs.get(index).unwrap().gain_m)
        .collect();
    assert!(retained.iter().all(|&gain| gain >= 40), "{retained:?}");
}

#[test]
fn an_open_climb_at_the_finish_counts() {
    let road = |m: f64| {
        if m < 1_000.0 {
            Some(200.0)
        } else {
            Some(200.0 + (m - 1_000.0) * 0.10)
        }
    };
    let (course, heights, ok) = straight_route(1_800.0, 20.0, road);
    assert!(ok);
    let climbs = heights.climbs(&course);
    assert_eq!(climbs.len(), 1);
    let climb = climbs.get(0).unwrap();
    assert_eq!(climb.name(), "CLIMB 1");
    assert!(climb.gain_m >= 78 && climb.gain_m <= 82, "{climb:?}");
    assert!(climb.length_m >= 780 && climb.length_m <= 820, "{climb:?}");
    assert_eq!(climb.category, Category::Uncategorised as u8);
}

#[test]
fn a_foot_takes_its_course_position_and_category() {
    let road = |m: f64| {
        if m < 500.0 {
            Some(100.0)
        } else {
            Some(100.0 + (m - 500.0).min(1_000.0) * 0.12)
        }
    };
    let (course, heights, ok) = straight_route(2_000.0, 20.0, road);
    assert!(ok);
    let climbs = heights.climbs(&course);
    assert_eq!(climbs.len(), 1);
    let climb = climbs.get(0).unwrap();
    assert_eq!(climb.category, Category::Four as u8);
    let first = course.points()[0];
    let last = *course.points().last().unwrap();
    let lat = climb.lat_e7 as f64;
    let (lo, hi) = (
        first.lat_e7.min(last.lat_e7) as f64,
        first.lat_e7.max(last.lat_e7) as f64,
    );
    assert!(lat >= lo && lat <= hi, "{climb:?}");
    assert!(climb.lon_e7 == first.lon_e7, "{climb:?}");
}

fn route_climb(
    length_m: f64,
    foot_m: f64,
    climb_m: f64,
    grade: f64,
) -> (Box<Course>, Box<Heights>) {
    let road = move |m: f64| {
        let up = (m - foot_m).clamp(0.0, climb_m);
        Some(100.0 + up * grade)
    };
    let (course, heights, ok) = straight_route(length_m, 20.0, road);
    assert!(ok);
    (course, heights)
}

#[test]
fn follow_route_sees_a_climb_ahead_and_keeps_it_to_the_top() {
    let (_, heights) = route_climb(5_000.0, 500.0, 1_000.0, 0.08);
    let mut forecast = Forecast::default();
    let length = u64::from(heights.length_mm());
    assert!(forecast.follow_route(&heights, length));
    assert!(forecast.usable());
    let climb = forecast.upcoming().expect("the climb ahead");
    assert!(
        (440_000..=560_000).contains(&climb.summary.start_mm),
        "{climb:?}"
    );
    assert!((760..=840).contains(&climb.summary.gain_dm), "{climb:?}");
    assert_eq!(forecast.confidence, 100);
    assert_eq!(forecast.end, terrain::End::DeadEnd);

    // Within the same 20 m step the forecast does no work.
    let before = forecast.clone();
    assert!(!forecast.follow_route(&heights, length - 10_000));
    assert_eq!(forecast, before);

    // On the climb: the detector sees it from the rider, then climbed_onto
    // keeps the climb under way near its top.
    assert!(forecast.follow_route(&heights, length - 1_000_000));
    let under_way = forecast.current().expect("climbing");
    assert!(under_way.summary.gain_dm > 0);
    assert!(forecast.follow_route(&heights, length - 1_400_000));
    let top = forecast.current().expect("still on the climb near its top");
    assert!(top.summary.length_mm <= 200_000, "{top:?}");
    assert!(top.open || top.summary.gain_dm <= 100);
}

#[test]
fn follow_route_empties_before_the_route_and_on_an_unknown_height() {
    let (_, heights) = route_climb(2_000.0, 500.0, 500.0, 0.08);
    let mut forecast = Forecast::default();
    let length = u64::from(heights.length_mm());
    assert!(forecast.follow_route(&heights, length));
    assert!(forecast.usable());
    // Before the route's start.
    assert!(forecast.follow_route(&heights, length + 1));
    assert_eq!(forecast.len, 0);
    assert_eq!(forecast.climbs, [None; 3]);
    assert!(!forecast.follow_route(&heights, length + 1));

    // An unknown height here empties the forecast.
    let (_, gap, ok) = built([
        (straight(0.0), Some(100.0)),
        (straight(2_000.0), Some(200.0)),
    ]);
    assert!(ok);
    let gap_length = u64::from(gap.length_mm());
    assert!(forecast.follow_route(&heights, length - 100_000));
    assert!(forecast.usable());
    let there = gap_length / 2;
    assert_eq!(gap.dm(there), None);
    assert!(forecast.follow_route(&gap, gap_length - there));
    assert_eq!(forecast.len, 0);
    assert_eq!(forecast.end, terrain::End::Uncertain);
    assert_eq!(forecast.confidence, 0);

    // Forget clears the route-step memory.
    let (_, heights) = route_climb(2_000.0, 500.0, 500.0, 0.08);
    let length = u64::from(heights.length_mm());
    assert!(forecast.follow_route(&heights, length));
    assert!(!forecast.follow_route(&heights, length));
    forecast.forget();
    assert!(forecast.follow_route(&heights, length));
}

#[test]
fn follow_route_hands_back_to_the_terrain_update() {
    let (_, heights) = route_climb(3_000.0, 500.0, 500.0, 0.08);
    let length = u64::from(heights.length_mm());
    let road = |m: f64| m.min(1_000.0) * 0.02;
    let mut forecast = Forecast::default();
    assert!(forecast.update(&ahead(7, 5, road)));
    assert!(!forecast.update(&ahead(7, 5, road)));
    assert!(forecast.follow_route(&heights, length));
    assert_eq!(forecast.generation, 7, "the terrain generation stays");
    assert!(
        forecast.update(&ahead(7, 5, road)),
        "same generation is taken"
    );
    assert!(!forecast.update(&ahead(7, 5, road)));
    assert!(forecast.update(&ahead(8, 5, road)));
}

#[test]
fn a_gpx_track_after_a_route_keeps_the_tracks_first_height() {
    // A route of two points, then a track with one point: the route stays
    // and the abandoned track's height never reaches its profile.
    let gpx = "<gpx><rte>\
        <rtept lat=\"10\" lon=\"0\"><ele>100</ele></rtept>\
        <rtept lat=\"10.01\" lon=\"0\"><ele>200</ele></rtept>\
        </rte>\
        <trk><trkseg>\
        <trkpt lat=\"12\" lon=\"1\"><ele>900</ele></trkpt>\
        </trkseg></trk></gpx>";
    let mut course = Box::new(Course::empty());
    let mut heights = heights_fresh();
    let mut reader = Gpx::new();
    reader.start(&mut course, &mut *heights);
    reader.feed(gpx.as_bytes(), &mut course, &mut *heights);
    assert_eq!(reader.finish(&mut course, &mut *heights), Ok(()));
    assert!(heights.finish(&course));
    assert_eq!(heights.dm(0), Some(1_000));
    let end = u64::from(heights.length_mm());
    assert_eq!(heights.dm(end), Some(2_000));

    // A track of two points replaces the route; its first point's height
    // waits until the track is kept, then reaches the new profile.
    let gpx = "<gpx><rte>\
        <rtept lat=\"10\" lon=\"0\"><ele>100</ele></rtept>\
        <rtept lat=\"10.01\" lon=\"0\"><ele>200</ele></rtept>\
        </rte>\
        <trk><trkseg>\
        <trkpt lat=\"12\" lon=\"1\"><ele>900</ele></trkpt>\
        <trkpt lat=\"12.01\" lon=\"1\"><ele>1000</ele></trkpt>\
        </trkseg></trk></gpx>";
    let mut course = Box::new(Course::empty());
    let mut heights = heights_fresh();
    let mut reader = Gpx::new();
    reader.start(&mut course, &mut *heights);
    reader.feed(gpx.as_bytes(), &mut course, &mut *heights);
    assert_eq!(reader.finish(&mut course, &mut *heights), Ok(()));
    assert!(heights.finish(&course));
    assert_eq!(heights.dm(0), Some(9_000));
    let end = u64::from(heights.length_mm());
    assert_eq!(heights.dm(end), Some(10_000));
}

#[test]
fn a_climb_past_the_forecast_shows_whole_from_before_its_foot_to_its_top() {
    use crate::ride::climb_ahead::follow;
    // 12 km (just past the forecast), 22 km, and 11 km up to the finish.
    for (length_m, climb_m) in [
        (14_000.0, 12_000.0),
        (24_000.0, 22_000.0),
        (11_500.0, 11_000.0),
    ] {
        let (_, heights) = route_climb(length_m, 500.0, climb_m, 0.07);
        let length = u64::from(heights.length_mm());
        let mut forecast = Forecast::default();
        let mut pinned = None;
        let ahead_of_route = 3_000_000;
        let mut looked = 0;
        for at_m in (0..500 + climb_m as u64).step_by(20) {
            let (at, odometer) = (at_m * 1000, ahead_of_route + at_m * 1000);
            let fresh = forecast.follow_route(&heights, length - at);
            follow(&mut pinned, fresh.then_some(&forecast), odometer);
            let Some(pin) = &mut pinned else {
                assert!(at_m < 100, "no pin at {at_m} m of {climb_m}");
                continue;
            };
            if fresh {
                pin.survey(&heights, length - at, odometer);
            }
            let whole = pin.summary();
            let (long, gain) = (
                whole.length_mm as f64 / 1e3,
                f64::from(whole.gain_dm) / 10.0,
            );
            assert!(
                (long - climb_m).abs() < 150.0,
                "{long} at {at_m} m of {climb_m}"
            );
            assert!(
                (gain - climb_m * 0.07).abs() < 8.0,
                "{gain} at {at_m} m of {climb_m}"
            );
            let left = f64::from(pin.altitude_dm(pin.top_mm) - pin.altitude_dm(odometer)) / 10.0;
            let due = (500.0 + climb_m - at_m as f64).min(climb_m) * 0.07;
            assert!((left - due).abs() < 8.0, "{left} not {due} at {at_m} m");
            assert!(
                pin.steepest_tenths()
                    .is_some_and(|t| (65..=75).contains(&t))
            );
            looked += 1;
        }
        assert!(looked > 500, "{looked}");
    }
}
