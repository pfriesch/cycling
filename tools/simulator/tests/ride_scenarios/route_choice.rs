//! Choosing the route to follow, from Home and on a ride.
use super::support::*;
use device_api::input::Role;
use device_api::server::Method;
use shell_simulator::route::Route;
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

fn tap(sim: &mut Sim, words: &str) {
    let run = sim.screen().run(words).expect(words);
    sim.tap(run.x as u16 + 4, run.y as u16);
    sim.advance(seconds(1));
}

#[test]
fn ride_starts_at_once_on_the_route_loaded() {
    let mut sim = with_two_routes();
    sim.expect_text("HILL");
    sim.checkpoint("home with a route loaded");
    sim.start_ride();
    sim.stop_ride();
    assert!(kept(&mut sim).contains("active=2 "));
}

#[test]
fn the_route_row_on_home_opens_the_routes_and_shows_the_choice() {
    let mut sim = with_two_routes();
    tap(&mut sim, "HILL");
    sim.expect_text("No route");
    sim.checkpoint("the routes from home");
    tap(&mut sim, "LAKE LOOP");
    assert!(sim.on_home(), "{}", sim.screen().text());
    sim.expect_text("LAKE LOOP");
    assert!(kept(&mut sim).contains("active=1 "));

    // The buttons reach it too: MOVE to the widget, then the row.
    sim.press(Role::Move);
    sim.press(Role::Move);
    sim.checkpoint("the route row focused");
    sim.press(Role::Act);
    sim.expect_text("No route");
    sim.press(Role::Move);
    sim.press(Role::Move);
    sim.press(Role::Act);
    sim.advance(seconds(1));
    assert!(sim.on_home(), "{}", sim.screen().text());
    sim.expect_text("Choose a route");
    sim.checkpoint("home without a route");
    let kept = kept(&mut sim);
    assert!(kept.contains("active=0 "), "{kept}");
    assert!(kept.contains("LAKE_LOOP"), "{kept}");
}

#[test]
fn a_route_chosen_on_a_ride_that_arrived_is_followed() {
    let straight = gpx_through("Straight", &[(0.0, 0.0), (0.0, 7_000.0)]);
    let mut sim = with_a_course(&straight);
    let short = gpx_through("Short", &[(0.0, 0.0), (0.0, 600.0)]);
    sim.connect_phone();
    let (status, body) = sim.phone_request(Method::Put, "/api/course", short.as_bytes());
    assert_eq!(status, 200, "{body}");
    sim.disconnect_phone();
    sim.advance(seconds(1));
    sim.ride_route(Route::from_gpx(&straight).unwrap());
    sim.pair(&["POWER METER", "SPEED/CAD"]);
    sim.ride_at(25.0, 180.0, 0.0, 85.0);
    sim.start_ride();
    ride_until_shown(&mut sim, "FOLLOWING COURSE", 150.0);
    ride_until_cue(&mut sim, ARRIVAL_CUE, 700.0);
    sim.advance(seconds(5));

    sim.swipe((120, 4), (120, 200));
    sim.advance(seconds(1));
    sim.checkpoint("the sheet with the route");
    tap(&mut sim, "Route");
    sim.expect_text("No route");
    tap(&mut sim, "STRAIGHT");
    assert_eq!(sim.tornante_page(), "ride");
    assert_eq!(sim.ride_state(), "recording");
    sim.expect_text("ROUTE LOADED");
    sim.checkpoint("back on the ride");
    let at = sim.world().distance_m;
    ride_until_shown(&mut sim, "FOLLOWING COURSE", at + 200.0);
}
