//! Every page a rider meets, on one ride up Route G-21 with a course, and
//! the settings that change them. `SIM_ARTIFACTS=<dir>` keeps each checkpoint
//! as a picture.
use super::climb_ahead::{G21_PACK, data, g21, g21_gpx};
use device_api::input::Role;
use device_api::server::Method;
use shell_simulator::ant::device_type;
use shell_simulator::bulk::Presence;
use shell_simulator::route::{Point, Route};
use shell_simulator::sim::{Sim, minutes, seconds};
use shell_simulator::world::{Side, Vehicle};
use tornante_domain::sensors::pedals::{Balance, Smoothness, Technique};

const HEART: u16 = 4242;
const POWER: u16 = 1234;
const SPEED: u16 = 777;
pub const RADAR: u16 = 31;

/// A C606 with the Farellones map, every sensor paired, at the foot of G-21.
pub fn rider() -> Sim {
    rider_on(g21())
}

pub fn rider_on(route: Route) -> Sim {
    let mut sim = Sim::new();
    sim.fit_bulk(Presence::Ready);
    let mut sim = sim.boot();
    sim.init_bulk();
    sim.format_files();
    let pack = std::fs::read(data(G21_PACK)).unwrap();
    sim.install_terrain(b"CHILE-TERRAIN-V1", &pack);
    sim.ant_sensor(device_type::HEART_RATE, HEART);
    sim.ant_sensor(device_type::POWER, POWER);
    sim.ant_sensor(device_type::SPEED_CADENCE, SPEED);
    sim.ride_route(route);
    sim.ride_at(0.0, 0.0, 72.0, 0.0);
    sim.set_profile(265, 165);
    sim.pair(&["HEART RATE", "POWER METER", "SPEED/CAD"]);
    sim
}

pub fn load_course(sim: &mut Sim) {
    let gpx = g21_gpx();
    sim.connect_phone();
    let (status, body) = sim.phone_request(Method::Put, "/api/course", gpx.as_bytes());
    assert_eq!(status, 200, "{body}");
    sim.disconnect_phone();
    sim.advance(seconds(1));
}

pub fn ride_to(sim: &mut Sim, metres: f64) {
    while sim.world().distance_m < metres {
        sim.advance(seconds(1));
    }
}

#[track_caller]
pub fn shows(sim: &Sim, words: &[&str]) {
    let screen = sim.screen();
    for word in words {
        assert!(
            screen.contains(word),
            "no {word}; screen:\n{}",
            screen.text()
        );
    }
}

/// Lets a toast go, then brings up `page`.
#[track_caller]
pub fn page(sim: &mut Sim, name: &str) {
    sim.advance(seconds(4));
    sim.ride_page(name);
    sim.advance(seconds(1));
    assert_eq!(sim.ride_page_name().as_deref(), Some(name));
}

#[test]
fn a_climb_with_a_course_shows_every_ride_page() {
    let mut sim = rider();
    load_course(&mut sim);
    sim.checkpoint("home");
    sim.start_ride();
    sim.ride_at(27.4, 212.0, 141.0, 88.0);
    ride_to(&mut sim, 420.0);
    page(&mut sim, "ride/main");
    shows(
        &sim,
        &["PWR 3S W", "AVG", "HEART", "CAD RPM", "SPD KM/H", "DIST KM"],
    );
    sim.checkpoint("ride");
    page(&mut sim, "ride/map");
    shows(&sim, &["PWR 3S", "HEART", "KM/H", "TO GO"]);
    sim.checkpoint("map");
    page(&mut sim, "ride/climb");
    sim.checkpoint("climb ahead");
    page(&mut sim, "ride/climb-map");
    sim.checkpoint("climb map ahead");

    sim.ride_at(14.2, 268.0, 158.0, 76.0);
    ride_to(&mut sim, 1_250.0);
    page(&mut sim, "ride/climb");
    shows(
        &sim,
        &["GRADE", "NEXT 500 M", "KM TO TOP", "M UP", "TOP IN"],
    );
    sim.checkpoint("climb");
    page(&mut sim, "ride/climb-map");
    shows(&sim, &["CLIMB", "KM TO TOP", "GRADE", "M UP"]);
    sim.checkpoint("climb map");

    sim.lap(1);
    sim.ride_at(15.0, 281.0, 162.0, 78.0);
    sim.advance(minutes(3));
    sim.lap(2);
    sim.ride_at(13.6, 262.0, 160.0, 75.0);
    sim.advance(minutes(2));
    page(&mut sim, "ride/lap");
    shows(&sim, &["LAP 3"]);
    sim.checkpoint("lap");
    sim.stop_ride();
    shows(&sim, &["Ride saved", "MIN IN POWER ZONE"]);
    sim.checkpoint("ride saved");
}

#[test]
fn a_car_behind_shows_its_distance_beside_the_page() {
    let mut sim = rider();
    sim.ant_sensor(device_type::RADAR, RADAR);
    sim.pair(&["RADAR"]);
    sim.start_ride();
    sim.ride_at(27.4, 212.0, 141.0, 88.0);
    sim.advance(seconds(30));
    page(&mut sim, "ride/main");
    sim.vehicle(Vehicle {
        range_m: 110.0,
        closing_kmh: 30.0,
        fast: false,
        side: Side::Behind,
    });
    sim.advance(seconds(6));
    let screen = sim.screen();
    let strip = screen.frame().read().into_iter().filter(|run| run.x < 34);
    let metres: u32 = strip
        .filter_map(|run| run.text.parse().ok())
        .next()
        .expect("the car's distance");
    assert!((40..90).contains(&metres), "{metres} m");
    sim.checkpoint("radar");
}

#[test]
fn a_workout_shows_its_step_and_its_target() {
    let flat = Route::loop_around(Point::new(-33.45, -70.66), 9_000.0, 20.0);
    let mut sim = rider_on(flat);
    sim.load_workout(&tornante_domain::workout::fixtures::VO2_MAX);
    sim.advance(seconds(1));
    sim.checkpoint("home with a workout");
    sim.press_home_start();
    sim.ride_at(27.0, 160.0, 128.0, 88.0);
    sim.advance(minutes(12) + seconds(20));
    sim.ride_at(33.0, 298.0, 164.0, 96.0);
    sim.advance(seconds(70));
    assert_eq!(sim.ride_page_name().as_deref(), Some("ride/workout"));
    shows(&sim, &["Work 1 of 5", "LEFT", "ON TARGET", "NEXT"]);
    sim.checkpoint("workout");
}

/// Tap the row or tile that reads `words`.
#[track_caller]
pub fn tap(sim: &mut Sim, words: &str) {
    let run = sim.screen().run(words);
    let run = run.unwrap_or_else(|| panic!("no {words}; screen:\n{}", sim.screen().text()));
    sim.tap(run.x as u16 + 4, run.y as u16 + 6);
    sim.advance(seconds(1));
}

#[test]
fn the_rider_turns_a_page_off_and_changes_a_field_on_the_device() {
    let mut sim = rider();
    sim.swipe((120, 4), (120, 160));
    sim.advance(seconds(1));
    sim.checkpoint("sheet");
    tap(&mut sim, "Settings");
    shows(
        &sim,
        &["Settings", "Display", "Controls", "Ride pages", "Bikes"],
    );
    tap(&mut sim, "Ride pages");
    shows(&sim, &["Ride pages", "Ride", "Climb", "Lap", "Map"]);
    sim.checkpoint("settings pages");
    tap(&mut sim, "Lap");
    sim.checkpoint("settings lap off");
    tap(&mut sim, "Ride");
    sim.advance(seconds(1));
    sim.checkpoint("settings ride");
    sim.press(Role::Move);
    sim.press(Role::Act);
    shows(&sim, &["Heart rate"]);
    sim.checkpoint("settings field");
    tap(&mut sim, "Grade");
    sim.advance(seconds(1));
    sim.checkpoint("settings ride changed");
    for _ in 0..3 {
        if !sim.on_home() {
            sim.press(Role::Back);
        }
    }
    sim.start_ride();
    sim.ride_at(27.4, 212.0, 141.0, 88.0);
    sim.advance(seconds(40));
    page(&mut sim, "ride/main");
    shows(&sim, &["GRADE", "CAD RPM", "SPD KM/H", "DIST KM"]);
    assert!(!sim.screen().contains("HEART"));
    sim.checkpoint("ride with the changed field");
    let first = sim.ride_page_name();
    for _ in 0..6 {
        sim.press(Role::Move);
        assert_ne!(sim.ride_page_name().as_deref(), Some("ride/lap"));
    }
    assert!(first.is_some());
}

/// From the page settings: puts each reading in a field of its own, then
/// goes home.
fn put_in_fields(sim: &mut Sim, choices: &[&str]) {
    // The page keeps its focused field, so each choice is one field on.
    for choice in choices {
        for _ in 0..12 {
            if sim.screen().run("Ride").is_some() {
                break;
            }
            sim.press(Role::Move);
        }
        tap(sim, "Ride");
        sim.press(Role::Move);
        sim.press(Role::Act);
        for _ in 0..60 {
            if sim.screen().contains(choice) {
                break;
            }
            sim.press(Role::Move);
        }
        tap(sim, choice);
        sim.advance(seconds(1));
        sim.press(Role::Back);
    }
    for _ in 0..3 {
        if !sim.on_home() {
            sim.press(Role::Back);
        }
    }
}

#[test]
fn a_spider_power_meter_fills_the_pedalling_fields() {
    let mut sim = rider();
    let meter = sim.ant_sensor(device_type::POWER, POWER);
    meter.balance = Balance::from_code(0x80 | 52);
    meter.technique = Some(Technique {
        effectiveness: None,
        smoothness: Some(Smoothness::Combined(45)),
    });
    sim.swipe((120, 4), (120, 160));
    sim.advance(seconds(1));
    tap(&mut sim, "Settings");
    tap(&mut sim, "Ride pages");
    put_in_fields(
        &mut sim,
        &["L/R balance", "Pedal smoothness", "Torque effect."],
    );
    sim.start_ride();
    sim.ride_at(29.0, 212.0, 141.0, 88.0);
    sim.advance(minutes(1));
    page(&mut sim, "ride/main");
    shows(&sim, &["L/R %", "48/52", "SMOOTH %", "23", "TORQ EFF %"]);
    sim.checkpoint("ride with the pedalling fields");
    // Out of range, its numbers go rather than stand still.
    sim.ant_sensor(device_type::POWER, POWER).present = false;
    sim.advance(seconds(8));
    assert!(!sim.screen().contains("48/52"));
}

#[test]
fn the_rider_sets_the_helpers_and_rides_with_their_fields() {
    let mut sim = rider();
    sim.swipe((120, 4), (120, 160));
    sim.advance(seconds(1));
    tap(&mut sim, "Settings");
    tap(&mut sim, "Ride pages");
    for _ in 0..12 {
        if sim.screen().contains("Helpers") {
            break;
        }
        sim.press(Role::Move);
    }
    tap(&mut sim, "Helpers");
    shows(&sim, &["Pacer", "Altitude", "Weather", "Sunset", "On"]);
    sim.checkpoint("settings helpers");
    tap(&mut sim, "Altitude");
    shows(&sim, &["Use GPS", "10 m up", "1 m down", "Reset"]);
    sim.checkpoint("settings altitude");
    // Half a minute of fixes averages out the receiver.
    sim.advance(seconds(15));
    tap(&mut sim, "Use GPS");
    sim.press(Role::Back);
    tap(&mut sim, "Pacer");
    sim.checkpoint("settings pacer");
    tap(&mut sim, "18 km/h");
    shows(&sim, &["Helpers", "18 km/h"]);
    sim.checkpoint("settings helpers set");
    sim.press(Role::Back);
    put_in_fields(&mut sim, &["Pacer time", "Vertical speed", "Time to dark"]);
    sim.start_ride();
    sim.ride_at(21.0, 212.0, 141.0, 88.0);
    sim.advance(minutes(2));
    page(&mut sim, "ride/main");
    shows(&sim, &["PACER", "VERT M/H", "DARK IN"]);
    sim.checkpoint("ride with the helpers");
}
