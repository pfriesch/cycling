//! The ride helpers: hills by the barometer, the altimeter setting, the
//! weather and daylight alerts, and the pacer.
use super::*;
use device_api::server::Method;

/// A rider with a card, on `route` at rest, with the speed sensor paired.
fn helped(route: Route) -> Sim {
    let mut sim = Sim::new();
    sim.fit_bulk(Presence::Ready);
    let mut sim = sim.boot();
    sim.init_bulk();
    sim.format_files();
    sim.ant_sensor(device_type::SPEED_CADENCE, SPEED);
    sim.ride_route(route);
    sim.ride_at(0.0, 0.0, 0.0, 0.0);
    sim.pair(&["SPEED/CAD"]);
    sim
}

fn road(profile: &[(f64, f64)]) -> Route {
    Route::profile(Point::new(-33.45, -70.66), profile)
}

fn level() -> Route {
    road(&[(0.0, 600.0), (60_000.0, 600.0)])
}

#[track_caller]
fn trip(sim: &mut Sim, command: &str) -> String {
    let (status, reply) = sim.command(command);
    assert_eq!(status, "OK", "{command}: {reply}");
    reply
}

fn trip_field(sim: &mut Sim, name: &str) -> String {
    status_field(&trip(sim, "TRIP"), name)
}

#[test]
fn a_descent_is_told_at_its_foot_and_a_climb_at_its_top() {
    let mut sim = helped(road(&[
        (0.0, 600.0),
        (300.0, 600.0),
        (1_800.0, 690.0),
        (2_600.0, 690.0),
        (4_600.0, 570.0),
        (8_000.0, 570.0),
    ]));
    sim.start_ride();
    sim.ride_at(18.0, 0.0, 0.0, 0.0);
    let topped = ride_until_shown(&mut sim, "CLIMB 9", 2_600.0);
    assert!(topped >= 1_700.0, "told at {topped} m, still climbing");
    sim.expect_text("M/H");
    sim.checkpoint("climb done");
    sim.ride_at(40.0, 0.0, 0.0, 0.0);
    let down = ride_until_shown(&mut sim, "DESCENT 1", 6_000.0);
    assert!(down >= 4_500.0, "told at {down} m, still descending");
    sim.checkpoint("descent done");
}

#[test]
fn a_known_elevation_sets_the_altitude_and_outlives_a_restart() {
    let mut sim = helped(level());
    // A low pressure system: the barometer alone reads high.
    sim.world().weather_pa = -1_200.0;
    // The average forgets the pressure from before.
    sim.advance(minutes(10));
    let raw: i32 = trip_field(&mut sim, "altitude_m").parse().unwrap();
    assert!(raw > 680, "{raw}");
    let by_gps: i32 = trip_field(&mut sim, "gps_altitude_m").parse().unwrap();
    assert!((599..=601).contains(&by_gps), "{by_gps}");
    trip(&mut sim, "TRIP ALTITUDE 603");
    assert_eq!(trip_field(&mut sim, "altitude_m"), "603");
    trip(&mut sim, "TRIP ALTITUDE GPS");
    assert_eq!(trip_field(&mut sim, "altitude_m"), by_gps.to_string());
    assert_eq!(sim.command("TRIP ALTITUDE 12000").0, "INVALID");
    sim.advance(seconds(5));
    let kept = sim.file("trip.dat").expect("trip.dat on FILES");
    assert_eq!(&kept[..5], b"TRIP\x01");

    sim.power_loss();
    sim.advance(seconds(5));
    assert_eq!(trip_field(&mut sim, "altitude_m"), by_gps.to_string());

    // The next ride is recorded with it.
    sim.start_ride();
    sim.ride_at(25.0, 0.0, 0.0, 0.0);
    sim.advance(minutes(1));
    sim.stop_ride();
    let ride = sim.bulk_rides().pop().expect("a saved ride");
    let altitude = ride.samples().last().unwrap().altitude;
    let metres = altitude.unwrap().dm() / 10;
    assert!((598..=602).contains(&metres), "{metres}");
}

#[test]
fn the_phone_sends_the_sea_level_pressure_and_all_or_nothing() {
    let mut sim = helped(level());
    sim.world().weather_pa = -1_200.0;
    sim.connect_phone();
    let path = "/api/trip?sea_level=1000.35&pacer=27.5&weather=off";
    let (status, body) = sim.phone_request(Method::Put, path, b"");
    assert_eq!(status, 200, "{body}");
    for part in [
        r#""sea_level":1000.35"#,
        r#""pacer":27.5"#,
        r#""weather":"off""#,
        r#""sunset":"on""#,
    ] {
        assert!(body.contains(part), "no {part} in {body}");
    }
    let altitude: i32 = trip_field(&mut sim, "altitude_m").parse().unwrap();
    assert!((590..=615).contains(&altitude), "{altitude}");
    for (path, refusal) in [
        ("/api/trip?pacer=off&sea_level=12", 400),
        ("/api/trip?pacer=off&colour=red", 400),
        ("/api/trip", 400),
    ] {
        let (status, body) = sim.phone_request(Method::Put, path, b"");
        assert_eq!(status, refusal, "{path}: {body}");
    }
    let (_, body) = sim.phone_request(Method::Get, "/api/trip", b"");
    assert!(body.contains(r#""pacer":27.5"#), "{body}");
    sim.set_barometer(false);
    sim.advance(seconds(10));
    let (status, _) = sim.phone_request(Method::Put, "/api/trip?altitude=600", b"");
    assert_eq!(status, 409, "no pressure to set it from");
}

#[test]
fn falling_pressure_and_cooling_air_are_told_and_a_hill_is_not() {
    let mut sim = helped(road(&[
        (0.0, 600.0),
        (10_000.0, 1_100.0),
        (60_000.0, 1_100.0),
    ]));
    sim.start_ride();
    sim.ride_at(20.0, 0.0, 0.0, 0.0);
    for _ in 0..35 {
        sim.advance(minutes(1));
        sim.expect_no_text("WEATHER");
        sim.expect_no_text("STORM");
    }
    let mut told = Vec::new();
    for _ in 0..60 * 60 {
        sim.world().weather_pa -= 700.0 / 3_600.0;
        sim.world().cooler_c += 6.0 / 3_600.0;
        sim.advance(seconds(1));
        for news in ["WEATHER CHANGING", "STORM RISK"] {
            if sim.screen().contains(news) && !told.contains(&news) {
                sim.checkpoint(news);
                told.push(news);
            }
        }
    }
    assert_eq!(told, ["WEATHER CHANGING", "STORM RISK"]);
}

#[test]
fn the_light_is_told_before_it_goes() {
    let mut sim = helped(level());
    sim.option("ZONE", "CHILE");
    // Santiago, 14 October: the sun sets at about 22:58 UTC.
    sim.set_gps_clock(21 * 3600 + 50 * 60, (14, 10, 26));
    sim.advance(seconds(5));
    let light = trip(&mut sim, "TRIP");
    assert_ne!(status_field(&light, "last_light_at"), "-", "{light}");
    sim.start_ride();
    sim.ride_at(25.0, 0.0, 0.0, 0.0);
    sim.wait_for("SUNSET IN 60 MIN", minutes(15)).unwrap();
    sim.checkpoint("sunset near");
    sim.wait_for("LAST LIGHT IN 30 MIN", minutes(75)).unwrap();
    sim.checkpoint("last light near");

    trip(&mut sim, "TRIP SUNSET OFF");
    assert_eq!(trip_field(&mut sim, "sunset"), "off");
}

#[test]
fn passing_the_pacer_is_told_and_falling_behind_again() {
    let mut sim = helped(level());
    trip(&mut sim, "TRIP PACER 25");
    sim.start_ride();
    sim.ride_at(20.0, 0.0, 0.0, 0.0);
    for _ in 0..120 {
        sim.advance(seconds(1));
        sim.expect_no_text("PACER");
    }
    sim.ride_at(40.0, 0.0, 0.0, 0.0);
    sim.wait_for("AHEAD OF THE PACER", minutes(5)).unwrap();
    sim.checkpoint("ahead of the pacer");
    sim.ride_at(10.0, 0.0, 0.0, 0.0);
    sim.wait_for("BEHIND THE PACER", minutes(5)).unwrap();
    sim.checkpoint("behind the pacer");
}

#[test]
fn the_last_ride_rides_again_after_a_restart() {
    let mut sim = helped(level());
    sim.start_ride();
    sim.ride_at(30.0, 0.0, 0.0, 0.0);
    sim.advance(minutes(5));
    sim.ride_at(0.0, 0.0, 0.0, 0.0);
    sim.stop_ride();
    sim.advance(seconds(10));
    let reach: u32 = trip_field(&mut sim, "ghost_m").parse().unwrap();
    assert!((2_300..=2_500).contains(&reach), "{reach}");
    trip(&mut sim, "TRIP PACER LAST");
    sim.advance(seconds(5));
    sim.power_loss();
    sim.advance(seconds(5));
    assert_eq!(trip_field(&mut sim, "pacer"), "last");
    assert_eq!(trip_field(&mut sim, "ghost_m"), reach.to_string());
    if !sim.on_home() {
        go_home(&mut sim);
    }
    sim.start_ride();
    sim.ride_at(20.0, 0.0, 0.0, 0.0);
    sim.advance(minutes(1));
    sim.ride_at(45.0, 0.0, 0.0, 0.0);
    sim.wait_for("AHEAD OF THE PACER", minutes(3)).unwrap();
}
