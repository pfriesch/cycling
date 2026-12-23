//! Which route to ride, asked as a ride starts from Home.
use super::support::*;
use device_api::input::Role;
use device_api::server::Method;
use shell_simulator::sim::{Sim, seconds};

/// Two routes kept, the second one loaded.
fn with_two_routes() -> Sim {
    let mut sim = with_a_course(&gpx_through("Lake loop", &COURSE_LOOP));
    let hill = gpx_through("Hill", &[(0.0, 0.0), (0.0, 7_000.0)]);
    sim.connect_phone();
    let (status, body) = sim.phone_request(Method::Put, "/api/course", hill.as_bytes());
    assert_eq!(status, 200, "{body}");
    sim.disconnect_phone();
    sim.advance(seconds(1));
    sim
}

/// The kept courses, as the terminal lists them.
fn kept(sim: &mut Sim) -> String {
    let (status, listed) = sim.command("COURSE");
    assert_eq!(status, "OK", "{listed}");
    listed
}

#[test]
fn ride_asks_which_route_and_starts_on_the_one_loaded() {
    let mut sim = with_two_routes();
    sim.press_home_start();
    assert!(sim.choosing_route(), "{}", sim.screen().text());
    assert_eq!(sim.ride_state(), "ready", "nothing records yet");
    sim.expect_text("LAKE LOOP");
    sim.expect_text("HILL");
    sim.checkpoint("which route to ride");
    sim.press(Role::Act);
    sim.wait_for("RECORDING", seconds(2)).unwrap();
    sim.stop_ride();
    assert!(kept(&mut sim).contains("active=2 "));
}

#[test]
fn a_tap_on_another_route_loads_it_and_starts() {
    let mut sim = with_two_routes();
    sim.press_home_start();
    let lake = sim.screen().run("LAKE LOOP").expect("the first route");
    sim.tap(lake.x as u16 + 4, lake.y as u16);
    sim.wait_for("RECORDING", seconds(2)).unwrap();
    sim.checkpoint("riding the route tapped");
    sim.stop_ride();
    assert!(kept(&mut sim).contains("active=1 "));
}

#[test]
fn no_route_rides_without_one_and_keeps_them_for_the_next_ride() {
    let mut sim = with_two_routes();
    sim.press_home_start();
    sim.press(Role::Move);
    sim.press(Role::Act);
    sim.wait_for("RECORDING", seconds(2)).unwrap();
    sim.stop_ride();
    let kept = kept(&mut sim);
    assert!(kept.contains("active=0 "), "{kept}");
    assert!(
        kept.contains("LAKE_LOOP") && kept.contains("HILL"),
        "{kept}"
    );
}

#[test]
fn back_starts_nothing() {
    let mut sim = with_two_routes();
    sim.press_home_start();
    sim.press(Role::Back);
    assert!(sim.on_home(), "{}", sim.screen().text());
    assert_eq!(sim.ride_state(), "ready");
}

#[test]
fn a_ride_started_from_the_terminal_leaves_the_page_and_keeps_the_route() {
    let mut sim = with_two_routes();
    sim.press_home_start();
    assert!(sim.choosing_route());
    let (status, reply) = sim.command("RIDE START");
    assert!(matches!(status, "OK" | "ACCEPTED"), "{status} {reply}");
    sim.advance(seconds(2));
    assert_eq!(sim.tornante_page(), "ride");
    assert_eq!(sim.ride_state(), "recording");
    assert!(kept(&mut sim).contains("active=2 "));
}
