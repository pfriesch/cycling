//! Route height profiles and the climb list through the app.
use super::*;
use crate::app::Terrain;
use crate::app::navigation::To;
use crate::screens::workout::Page;
use device_api::gps::{FixState, Snapshot as GpsSnapshot};
use device_api::positioning::{Positioning, Snapshot as PositionSnapshot, Transport};
use std::cell::Cell;

const BASE_LAT_E7: i32 = 100_000_000;
const M_PER_E7: f64 = 0.011_119_508;

fn north_point(metres: f64) -> tornante_domain::ride::course::Point {
    tornante_domain::ride::course::Point::new(BASE_LAT_E7 + (metres / M_PER_E7).round() as i32, 0)
        .unwrap()
}

/// A GPX straight north with a climb from `foot_m` for `climb_m` at
/// `grade`.
fn climb_gpx(name: &str, length_m: u64, foot_m: u64, climb_m: u64, grade: f64) -> String {
    let mut text = std::format!("<gpx><trk><name>{name}</name><trkseg>");
    for m in (0..=length_m).step_by(20) {
        let point = north_point(m as f64);
        let lat = f64::from(point.lat_e7) / 1e7;
        let up = (m.saturating_sub(foot_m)).min(climb_m) as f64;
        let ele = 100.0 + up * grade;
        text.push_str(&std::format!(
            "<trkpt lat=\"{lat:.7}\" lon=\"0.0000000\"><ele>{ele:.1}</ele></trkpt>"
        ));
    }
    text.push_str("</trkseg></trk></gpx>");
    text
}

struct Gps {
    lat: Cell<i32>,
    lon: Cell<i32>,
    speed: Cell<u32>,
    present: Cell<bool>,
}

impl Gps {
    fn new() -> Self {
        Self {
            lat: Cell::new(BASE_LAT_E7),
            lon: Cell::new(0),
            speed: Cell::new(5_000),
            present: Cell::new(true),
        }
    }

    fn north(&self, metres: f64) {
        let point = north_point(metres);
        self.lat.set(point.lat_e7);
        self.lon.set(point.lon_e7);
    }

    fn off(&self, metres: f64, east_m: f64) {
        let point = north_point(metres);
        self.lat.set(point.lat_e7);
        self.lon.set((east_m / M_PER_E7).round() as i32);
    }
}

impl Positioning for Gps {
    fn availability(&self) -> device_api::observation::Availability {
        device_api::observation::Availability::Ready
    }

    fn snapshot(&self, now: u64) -> Option<PositionSnapshot> {
        if !self.present.get() {
            return None;
        }
        Some(PositionSnapshot {
            gps: GpsSnapshot {
                state: FixState::Fresh,
                latitude_e7: Some(self.lat.get()),
                longitude_e7: Some(self.lon.get()),
                satellites: Some(8),
                hdop_tenths: Some(10),
                speed_mm_s: Some(self.speed.get()),
                epoch_ms: Some((now % 86_400_000) as u32),
                age_ms: Some(0),
                utc_ms: Some(now),
                ..GpsSnapshot::default()
            },
            transport: Transport::Receiving,
            sequence: 0,
            received_at_ms: Some(now),
            fault_at_ms: None,
        })
    }
}

fn tick_gps(phone: &mut Upload, gps: &Gps, now: u64) {
    phone.runtime.tick(
        &mut phone.journal,
        &mut MustNotWrite,
        now,
        &mut phone.sensors,
        &mut Absent,
        Observations {
            position: gps,
            network_time: Default::default(),
            input: &Absent,
            physical: no_physical_sensors(),
            light: Observation::Unavailable,
            fitted: FITTED,
        },
    );
}

fn attach_no_pack(phone: &mut Upload) {
    let arena = std::vec![0u8; crate::app::TERRAIN_ARENA_BYTES].leak();
    let terrain = std::boxed::Box::new(Terrain::new(arena, None, None));
    phone.runtime.attach_terrain(std::boxed::Box::leak(terrain));
}

fn start_ride(phone: &mut Upload) {
    phone.runtime.navigation.go(To::Page(Page::Ride));
    let now = phone.now;
    phone
        .runtime
        .input_received(press(Role::Act), now, now, &mut phone.sensors);
}

#[test]
fn a_route_climb_is_pinned_and_graded_without_a_pack() {
    let mut phone = Upload::new();
    let gpx = climb_gpx("Hill", 2_000, 500, 600, 0.10);
    assert_eq!(phone.send(Method::Put, gpx.as_bytes(), 512).0, 200);
    let plan = phone.runtime.climb_plan();
    assert_eq!(plan.len(), 1, "the route's own list applies");

    attach_no_pack(&mut phone);
    start_ride(&mut phone);
    let gps = Gps::new();
    let mut now = phone.now;
    let mut followed = false;
    for step in 0..20u64 {
        now += 1_000;
        gps.north(step as f64 * 5.0);
        tick_gps(&mut phone, &gps, now);
        let status = phone.runtime.look_ahead(&mut phone.files, now);
        if phone.runtime.following() {
            followed = true;
        }
        if followed && phone.runtime.course_climb() {
            break;
        }
        assert_eq!(status, terrain::Status::NoPack, "no pack is mounted");
    }
    assert!(followed, "the rider follows the uploaded course");
    let pin = crate::app::lookahead::pinned_of(&phone.runtime.lookahead)
        .expect("a route climb is pinned");
    let summary = pin.summary();
    assert!(
        (580_000..=620_000).contains(&summary.length_mm),
        "{summary:?}"
    );
    assert!((580..=620).contains(&summary.gain_dm), "{summary:?}");
    assert!(phone.runtime.forecast().usable());
    assert_eq!(phone.runtime.forecast().confidence, 100);
    let grade = phone.runtime.forecast().grade(0, 500_000);
    assert!(grade.is_some_and(|grade| grade > 0), "{grade:?}");
    assert!(
        pin.top_mm > pin.foot_mm,
        "the foot and top are on the ride's odometer"
    );
}

fn climb_plan_text(phone: &mut Upload) -> String {
    let (status, body) = phone.request(Method::Get, "/api/climbs", "", b"", 1);
    assert_eq!(status, 200, "{body}");
    body
}

#[test]
fn the_climb_list_follows_the_active_route_and_falls_back_without_heights() {
    let mut phone = Upload::new();
    let first = climb_gpx("First", 2_000, 500, 600, 0.10);
    assert_eq!(phone.send(Method::Put, first.as_bytes(), 512).0, 200);
    let body = climb_plan_text(&mut phone);
    assert!(body.contains(r#""name":"CLIMB 1""#), "{body}");
    assert!(body.contains(r#""length_m":600"#), "{body}");
    assert!(body.contains(r#""gain_m":60"#), "{body}");

    let second = climb_gpx("Second", 2_000, 300, 1_000, 0.08);
    let (status, body) = phone.request(Method::Put, "/api/courses", "", second.as_bytes(), 512);
    assert_eq!(status, 201, "{body}");
    let id = phone.runtime.courses().unwrap().entries()[1].id;
    assert!(climb_plan_text(&mut phone).contains(r#""gain_m":60"#));
    phone
        .runtime
        .select_course(&mut phone.files, Some(id), phone.now)
        .unwrap();
    let body = climb_plan_text(&mut phone);
    assert!(body.contains(r#""length_m":10"#), "{body}");
    assert!(body.contains(r#""gain_m":80"#), "{body}");

    // With the route's own list shown an indexed write refuses; unindexed
    // writes still act on the uploaded plan.
    let query = "index=0&name=X&lat_e7=100000000&lon_e7=0&length_m=1&gain_m=1&category=0";
    assert_eq!(
        phone.request(Method::Put, "/api/climbs", query, b"", 1),
        (409, String::from(r#"{"error":"route"}"#))
    );
    assert_eq!(
        phone.request(Method::Delete, "/api/climbs", "index=0", b"", 1),
        (409, String::from(r#"{"error":"route"}"#))
    );
    let extra = "name=EXTRA&lat_e7=100000000&lon_e7=0&length_m=10&gain_m=5&category=0";
    assert_eq!(
        phone.request(Method::Put, "/api/climbs", extra, b"", 1).0,
        204
    );
    assert_eq!(
        phone.request(Method::Delete, "/api/climbs", "", b"", 1).0,
        204
    );
    assert!(climb_plan_text(&mut phone).contains(r#""gain_m":80"#));

    // A route without elevations has no heights: the uploaded plan shows.
    assert_eq!(
        phone.request(Method::Put, "/api/climbs", extra, b"", 1).0,
        204
    );
    let flat = "<gpx><trk><name>Flat</name><trkseg>\
        <trkpt lat=\"10\" lon=\"0\"/><trkpt lat=\"10.01\" lon=\"0\"/></trkseg></trk></gpx>";
    assert_eq!(phone.send(Method::Put, flat.as_bytes(), 512).0, 200);
    let body = climb_plan_text(&mut phone);
    assert!(body.contains(r#""name":"EXTRA""#), "{body}");
    assert!(!body.contains(r#""name":"CLIMB 1""#), "{body}");
}

#[test]
fn a_refused_upload_brings_the_active_routes_heights_back() {
    let mut phone = Upload::new();
    let gpx = climb_gpx("Kept", 2_000, 500, 600, 0.10);
    assert_eq!(phone.send(Method::Put, gpx.as_bytes(), 512).0, 200);
    assert!(climb_plan_text(&mut phone).contains(r#""gain_m":60"#));
    let bad = "<gpx><trk><trkseg>\
        <trkpt lat=\"-93\" lon=\"0\"/><trkpt lat=\"10\" lon=\"0\"/></trkseg></trk></gpx>";
    let (status, body) = phone.send(Method::Put, bad.as_bytes(), 64);
    assert_eq!(status, 422, "{body}");
    phone.runtime.service_course(&mut phone.files, phone.now);
    let body = climb_plan_text(&mut phone);
    assert!(body.contains(r#""gain_m":60"#), "{body}");
    assert!(phone.runtime.course().is_some());
    let track = phone.runtime.track.as_deref().expect("a track");
    assert!(!track.heights.is_empty());
}

#[test]
fn going_off_course_without_a_pack_drops_the_route_pin() {
    let mut phone = Upload::new();
    let gpx = climb_gpx("Hill", 2_000, 500, 600, 0.10);
    assert_eq!(phone.send(Method::Put, gpx.as_bytes(), 512).0, 200);
    attach_no_pack(&mut phone);
    start_ride(&mut phone);
    let gps = Gps::new();
    let mut now = phone.now;
    let mut pinned = false;
    for step in 0..20u64 {
        now += 1_000;
        gps.north(step as f64 * 5.0);
        tick_gps(&mut phone, &gps, now);
        phone.runtime.look_ahead(&mut phone.files, now);
        if phone.runtime.course_climb() {
            pinned = true;
            break;
        }
    }
    assert!(pinned, "a climb is pinned before riding off");
    let mut off_course = false;
    for step in 0..30u64 {
        now += 1_000;
        gps.off(100.0 + step as f64 * 5.0, 200.0);
        tick_gps(&mut phone, &gps, now);
        phone.runtime.look_ahead(&mut phone.files, now);
        if matches!(
            phone
                .runtime
                .track
                .as_deref()
                .unwrap()
                .follower
                .shown(now)
                .sign,
            tornante_domain::ride::course::nav::Sign::OffCourse { .. }
        ) {
            off_course = true;
            break;
        }
    }
    assert!(off_course, "the rider is off the course");
    phone.runtime.look_ahead(&mut phone.files, now);
    assert!(
        crate::app::lookahead::pinned_of(&phone.runtime.lookahead).is_none(),
        "the route's pin is dropped without a pack"
    );
    assert_eq!(phone.runtime.forecast().len, 0);
}

#[test]
fn route_heights_survive_a_restart() {
    let mut phone = Upload::new();
    let gpx = climb_gpx("Restart", 2_000, 500, 600, 0.10);
    assert_eq!(phone.send(Method::Put, gpx.as_bytes(), 512).0, 200);
    let expected = *phone.runtime.climb_plan();
    assert_eq!(expected.len(), 1);
    let mut runtime = booted(tornante_domain::sensors::ble_profile::Profile::HeartRate);
    attach_course_room(&mut runtime);
    runtime.service_course(&mut phone.files, 0);
    assert!(runtime.course().is_some());
    let plan = runtime.climb_plan();
    assert_eq!(plan.len(), 1);
    assert_eq!(plan.get(0).unwrap().gain_m, expected.get(0).unwrap().gain_m);
    assert_eq!(
        plan.get(0).unwrap().length_m,
        expected.get(0).unwrap().length_m
    );
    let track = runtime.track.as_deref().expect("a track");
    assert!(!track.heights.is_empty());
}

#[test]
fn a_full_climb_plan_of_the_longest_climbs_reads_whole_and_routes_to_one() {
    let mut phone = Upload::new();
    let query = "name=CLIMB%201&lat_e7=-80000000&lon_e7=-1700000000\
        &length_m=65535&gain_m=9999&category=5";
    for _ in 0..tornante_domain::kept::climbs::CAPACITY {
        let (status, body) = phone.request(Method::Put, "/api/climbs", query, b"", 1);
        assert_eq!(status, 204, "{body}");
    }
    let body = climb_plan_text(&mut phone);
    assert_eq!(body.matches("\"index\"").count(), 8, "{body}");
    assert!(body.contains(r#""name":"CLIMB 1""#), "{body}");
    assert!(body.ends_with("\"category\":5}]}"), "{body}");
    // The phone app asks for a route to a climb with POST; there is no ride.
    let (status, body) = phone.request(Method::Post, "/api/climbs/route", "index=0", b"", 1);
    assert_eq!((status, body.as_str()), (409, r#"{"error":"ride"}"#));
}
