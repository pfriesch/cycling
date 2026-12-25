//! Strava segments: the phone brings them, and a ride races them against the
//! rider's own best time.
use super::*;
use device_api::server::Method;
use tornante_domain::kept::segments::testing::{Given, record};

const LAT: f64 = 48.137;
const LON: f64 = 11.575;
const HILL: u64 = 5_000_000_123;
/// Where the segment starts and ends along the road east, in metres.
const START_M: f64 = 800.0;
const END_M: f64 = 1_800.0;

/// The road: flat, then a segment of 1 km at `grade` percent, then flat.
fn road(grade: f64) -> [(f64, f64); 4] {
    let top = 500.0 + (END_M - START_M) * grade / 100.0;
    [(0.0, 500.0), (START_M, 500.0), (END_M, top), (6_000.0, top)]
}

/// The segment, its best ride taking `best_s` at an even speed.
fn hill(id: u64, grade: f64, best_s: u32) -> Vec<u8> {
    let points: Vec<Given> = (0..=20)
        .map(|i| {
            let along = (END_M - START_M) * f64::from(i) / 20.0;
            let east = (START_M + along) / (111_194.9 * LAT.to_radians().cos());
            let place = [LAT, LON + east].map(|degrees| (degrees * 1e6).round() as i32);
            let altitude = ((500.0 + along * grade / 100.0) * 10.0) as i16;
            ((place[0], place[1]), altitude, (best_s * i / 20) as u16)
        })
        .collect();
    record(id, "Côte du Vieux Moulin", best_s, best_s > 0, &points)
}

/// A rider at rest at the road's start, with the segments of `records`.
fn out_with(grade: f64, records: &[Vec<u8>]) -> Sim {
    let mut sim = Sim::new();
    sim.need(Need::Barometer);
    sim.fit_bulk(Presence::Ready);
    let mut sim = sim.boot();
    sim.init_bulk();
    sim.format_files();
    sim.ant_sensor(device_type::SPEED_CADENCE, SPEED);
    sim.ant_sensor(device_type::POWER, POWER);
    sim.ride_route(Route::profile(Point::new(LAT, LON), &road(grade)));
    sim.ride_at(0.0, 0.0, 0.0, 0.0);
    sim.pair(&["SPEED/CAD", "POWER METER"]);
    sim.connect_phone();
    for record in records {
        let (status, body) = sim.phone_request(Method::Put, "/api/segments", record);
        assert_eq!(status, 204, "{body}");
    }
    sim.disconnect_phone();
    sim.advance(seconds(1));
    sim
}

fn shown_page(sim: &Sim) -> String {
    sim.ride_page_name().unwrap_or_default()
}

#[test]
fn a_segment_opens_its_page_and_races_the_best_time() {
    let mut sim = out_with(0.5, &[hill(HILL, 0.5, 150)]);
    sim.start_ride();
    // 1 km in 120 s, half a minute faster than the best.
    sim.ride_at(30.0, 230.0, 0.0, 88.0);
    ride_to(&mut sim, 450.0);
    assert_eq!(shown_page(&sim), "ride/main");
    ride_to(&mut sim, 600.0);
    assert_eq!(shown_page(&sim), "ride/segment");
    sim.expect_text("COTE DU VIEUX MOULIN");
    sim.expect_text("STARTS IN M");
    sim.expect_text("2:30");
    sim.checkpoint("the segment's start ahead");

    ride_to(&mut sim, 1_400.0);
    sim.expect_text("AHEAD OF PR");
    // A flat segment's page has its speeds beside the route: 1 km in
    // 2:30, a hair under 24 km/h.
    sim.expect_text("PR KM/H");
    sim.expect_text("23.9");
    sim.checkpoint("ahead of the best time");

    ride_to(&mut sim, 1_830.0);
    sim.expect_text("NEW PR");
    let time = ["1:59", "2:00", "2:01"];
    assert!(
        time.iter().any(|time| sim.screen().text().contains(time)),
        "{}",
        sim.screen().text()
    );
    sim.checkpoint("the best time beaten");
    sim.advance(seconds(20));
    assert_eq!(shown_page(&sim), "ride/main", "back where the rider was");
}

#[test]
fn a_slower_ride_is_behind_and_leaves_the_best_time() {
    let mut sim = out_with(0.5, &[hill(HILL, 0.5, 100)]);
    sim.start_ride();
    sim.ride_at(30.0, 230.0, 0.0, 88.0);
    ride_to(&mut sim, 1_400.0);
    sim.expect_text("BEHIND PR");
    sim.checkpoint("behind the best time");
    ride_to(&mut sim, 1_830.0);
    sim.expect_text("FINISHED");
    sim.expect_text("VS PR");
    sim.stop_ride();
    sim.connect_phone();
    let (_, listed) = sim.phone_request(Method::Get, "/api/segments", b"");
    assert!(listed.contains(r#""best_s":100"#), "{listed}");
}

#[test]
fn a_rider_who_pages_away_is_told_and_left_alone() {
    let mut sim = out_with(0.5, &[hill(HILL, 0.5, 150)]);
    sim.start_ride();
    sim.ride_at(30.0, 230.0, 0.0, 88.0);
    ride_to(&mut sim, 600.0);
    ride_page(&mut sim, "ride/map");
    ride_until_shown(&mut sim, "SEGMENT STARTED", 900.0);
    assert_eq!(shown_page(&sim), "ride/map");
    ride_until_shown(&mut sim, "SEGMENT PR", 1_900.0);
    assert_eq!(shown_page(&sim), "ride/map");
}

#[test]
fn a_segment_of_flats_and_climbs_shows_both_drawings() {
    let mut sim = out_with(2.0, &[hill(HILL, 2.0, 150)]);
    sim.start_ride();
    sim.ride_at(30.0, 230.0, 0.0, 88.0);
    ride_to(&mut sim, 1_400.0);
    sim.expect_text("AHEAD OF PR");
    sim.expect_text("TO GO M");
    sim.expect_text("GRADE");
    sim.checkpoint("a segment between flat and mountain");
}

#[test]
fn a_climbs_page_takes_over_from_a_segment_that_ends_on_it() {
    // The segment is the first half of the climb.
    let mut sim = out_with(7.0, &[hill(HILL, 7.0, 0)]);
    let top = 500.0 + 2_000.0 * 0.07;
    let road = [
        (0.0, 500.0),
        (START_M, 500.0),
        (2_800.0, top),
        (6_000.0, top),
    ];
    sim.ride_route(Route::profile(Point::new(LAT, LON), &road));
    sim.start_ride();
    sim.ride_at(18.0, 260.0, 0.0, 80.0);
    ride_to(&mut sim, 1_500.0);
    assert_eq!(shown_page(&sim), "ride/segment", "before the climb's page");
    sim.expect_text("SEGMENT TIME");
    // A mountain's has the grade.
    sim.expect_text("GRADE");
    sim.expect_no_text("KM/H");
    sim.checkpoint("a segment without a best time");
    ride_to(&mut sim, 1_830.0);
    sim.expect_text("FIRST TIME");
    sim.advance(seconds(20));
    assert_eq!(shown_page(&sim), "ride/climb");
}

#[test]
fn the_phone_lists_and_removes_segments_and_a_boot_keeps_them() {
    let mut sim = out_with(0.5, &[hill(HILL, 0.5, 150), hill(7, 0.5, 90)]);
    sim.power_loss();
    sim.advance(seconds(5));
    sim.connect_phone();
    let list = |sim: &mut Sim| sim.phone_request(Method::Get, "/api/segments", b"").1;
    assert_eq!(
        list(&mut sim),
        concat!(
            r#"{"max":12,"segments":["#,
            r#"{"id":"5000000123","name":"COTE DU VIEUX MOULIN","best_s":150},"#,
            r#"{"id":"7","name":"COTE DU VIEUX MOULIN","best_s":90}]}"#
        )
    );
    let mut broken = hill(8, 0.5, 90);
    broken[70] ^= 1;
    let (status, body) = sim.phone_request(Method::Put, "/api/segments", &broken);
    assert_eq!((status, body.as_str()), (422, r#"{"error":"format"}"#));
    let (status, _) = sim.phone_request(Method::Delete, "/api/segments?id=9", b"");
    assert_eq!(status, 404);
    let (status, _) = sim.phone_request(Method::Delete, "/api/segments?id=5000000123", b"");
    assert_eq!(status, 204);
    assert_eq!(
        list(&mut sim),
        r#"{"max":12,"segments":[{"id":"7","name":"COTE DU VIEUX MOULIN","best_s":90}]}"#
    );
    for id in 20..31 {
        let (status, body) = sim.phone_request(Method::Put, "/api/segments", &hill(id, 0.5, 90));
        assert_eq!(status, 204, "{body}");
    }
    let (status, body) = sim.phone_request(Method::Put, "/api/segments", &hill(40, 0.5, 90));
    assert_eq!(
        (status, body.as_str()),
        (409, r#"{"error":"library_full"}"#)
    );
    let (status, _) = sim.phone_request(Method::Delete, "/api/segments", b"");
    assert_eq!(status, 204);
    assert_eq!(list(&mut sim), r#"{"max":12,"segments":[]}"#);
}
