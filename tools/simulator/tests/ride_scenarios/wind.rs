//! The wind from a forecast: what the device asks the phone for, and what a
//! ride shows of what it brings.
use super::*;
use device_api::server::Method;

const LAT: f64 = 48.137;
const LON: f64 = 11.575;
/// 21 October 2026, 10:00 UTC.
const HOUR: u32 = 497_938;

/// A rider with a card at rest on a road east, the clock at `HOUR`.
fn out_east() -> Sim {
    let mut sim = Sim::new();
    sim.fit_bulk(Presence::Ready);
    let mut sim = sim.boot();
    sim.init_bulk();
    sim.format_files();
    sim.ant_sensor(device_type::SPEED_CADENCE, SPEED);
    let flat = [(0.0, 500.0), (60_000.0, 500.0)];
    sim.ride_route(Route::profile(Point::new(LAT, LON), &flat));
    sim.ride_at(0.0, 0.0, 0.0, 0.0);
    sim.pair(&["SPEED/CAD"]);
    sim.set_gps_clock(10 * 3600, (21, 10, 26));
    sim.advance(seconds(5));
    sim
}

/// Tap the row that reads `words`, MOVEd to where it is out of sight.
#[track_caller]
fn choose(sim: &mut Sim, words: &str) {
    for _ in 0..80 {
        if let Some(run) = sim.screen().run(words) {
            sim.tap(run.x as u16 + 4, run.y as u16 + 6);
            return sim.advance(seconds(1));
        }
        sim.press(Role::Move);
    }
    panic!("no {words}; screen:\n{}", sim.screen().text());
}

/// Put the four wind readings in the Ride page's four fields.
fn show_wind(sim: &mut Sim) {
    if !sim.on_home() {
        go_home(sim);
    }
    sim.swipe((120, 4), (120, 160));
    sim.advance(seconds(1));
    choose(sim, "Settings");
    choose(sim, "Ride pages");
    // The page keeps its focused field, so each choice is one field on.
    for reading in ["Headwind", "Crosswind", "Wind", "Gusts"] {
        choose(sim, "Ride");
        sim.press(Role::Move);
        sim.press(Role::Act);
        choose(sim, reading);
        sim.press(Role::Back);
    }
    go_home(sim);
}

/// The device's places, as the phone reads them.
#[track_caller]
fn wanted(sim: &mut Sim) -> Vec<(f64, f64)> {
    let (status, body) = sim.phone_request(Method::Get, "/api/wind", b"");
    assert_eq!(status, 200, "{body}");
    let places = body
        .strip_prefix(r#"{"want":["#)
        .and_then(|body| body.strip_suffix("]}"))
        .unwrap_or_else(|| panic!("{body}"));
    let numbers: Vec<f64> = places
        .split(['[', ']', ','])
        .filter(|text| !text.is_empty())
        .map(|text| text.parse().unwrap())
        .collect();
    numbers.chunks(2).map(|pair| (pair[0], pair[1])).collect()
}

/// A day at `places`, each hour `(speed, gust, from)` in km/h and degrees.
fn day(places: &[(f64, f64)], hour: impl Fn(u32) -> (u8, u8, u16)) -> Vec<u8> {
    let mut bytes = b"WIND\x01".to_vec();
    bytes.extend(HOUR.to_le_bytes());
    bytes.extend([24, places.len() as u8]);
    for (lat, lon) in places {
        for degrees in [lat, lon] {
            bytes.extend(((degrees * 1e7).round() as i32).to_le_bytes());
        }
        for (speed, gust, from) in (0..24).map(&hour) {
            bytes.extend([speed, gust, (u32::from(from) * 256 / 360) as u8]);
        }
    }
    bytes
}

#[track_caller]
fn bring(sim: &mut Sim, bytes: &[u8]) {
    let (status, body) = sim.phone_request(Method::Put, "/api/wind", bytes);
    assert_eq!(status, 204, "{body}");
}

fn wind_field(sim: &mut Sim, name: &str) -> String {
    let (status, reply) = sim.command("TRIP");
    assert_eq!(status, "OK", "{reply}");
    status_field(&reply, name)
}

#[test]
fn the_wind_is_read_by_the_way_ridden_and_the_time() {
    let mut sim = out_east();
    show_wind(&mut sim);
    sim.connect_phone();
    let places = wanted(&mut sim);
    assert_eq!(places.len(), 5, "here and round about: {places:?}");
    assert_eq!(places[0], (48.1, 11.6), "no finer than a tenth of a degree");
    // North of ahead for the first hour, then round to behind.
    let hour = |hour| {
        if hour < 2 {
            (20, 34, 45)
        } else {
            (20, 34, 250)
        }
    };
    bring(&mut sim, &day(&places, hour));
    assert_eq!(wanted(&mut sim), [], "one is enough");
    sim.disconnect_phone();
    go_home(&mut sim);
    assert_eq!(wind_field(&mut sim, "wind_kmh"), "20");
    let from: u16 = wind_field(&mut sim, "wind_from").parse().unwrap();
    assert!((43..=45).contains(&from), "{from}");

    sim.start_ride();
    sim.ride_at(28.0, 0.0, 0.0, 0.0);
    sim.advance(minutes(2));
    sim.expect_text("HEADWIND");
    sim.expect_text("LEFT WIND");
    sim.checkpoint("headwind");
    sim.advance(minutes(125));
    sim.expect_text("TAILWIND");
    sim.expect_text("RIGHT WIND");
    sim.checkpoint("tailwind");
}

#[test]
fn a_ride_without_a_forecast_shows_none() {
    let mut sim = out_east();
    show_wind(&mut sim);
    sim.start_ride();
    sim.ride_at(28.0, 0.0, 0.0, 0.0);
    sim.advance(minutes(2));
    sim.expect_text("--");
    assert_eq!(wind_field(&mut sim, "wind_kmh"), "-");
    sim.checkpoint("no forecast");
}

#[test]
fn a_course_is_asked_for_along_its_way() {
    let mut sim = out_east();
    sim.connect_phone();
    let mut gpx = String::from("<gpx><trk><trkseg>");
    for step in 0..=80 {
        let lat = LAT + f64::from(step) * 0.01;
        gpx += &format!(r#"<trkpt lat="{lat:.5}" lon="{LON}"></trkpt>"#);
    }
    gpx += "</trkseg></trk></gpx>";
    let (status, body) = sim.phone_request(Method::Put, "/api/course", gpx.as_bytes());
    assert_eq!(status, 200, "{body}");
    let places = wanted(&mut sim);
    let ends = (places[0].0, places.last().unwrap().0);
    assert_eq!(ends, (48.1, 48.9), "{places:?}");
    assert!(places.iter().all(|place| place.1 == 11.6), "{places:?}");
}

#[test]
fn turned_off_it_asks_for_nothing_and_forgets() {
    let mut sim = out_east();
    sim.connect_phone();
    let places = wanted(&mut sim);
    bring(&mut sim, &day(&places, |_| (20, 34, 0)));
    let (status, _) = sim.phone_request(Method::Put, "/api/wind", b"WIND\x02");
    assert_eq!(status, 422, "a format it does not know");
    let (status, _) = sim.phone_request(Method::Put, "/api/wind", &[0; 700]);
    assert_eq!(status, 413);
    sim.advance(seconds(2));
    assert_eq!(wind_field(&mut sim, "wind_kmh"), "20", "the last one stays");
    let (_, body) = sim.phone_request(Method::Put, "/api/trip?wind=off", b"");
    assert!(body.contains(r#""wind":"off""#), "{body}");
    assert!(body.contains(r#""wind_kmh":null"#), "{body}");
    assert_eq!(wanted(&mut sim), []);
    sim.advance(seconds(5));
    sim.power_loss();
    sim.advance(seconds(5));
    assert_eq!(wind_field(&mut sim, "wind"), "off", "kept over a restart");
}
