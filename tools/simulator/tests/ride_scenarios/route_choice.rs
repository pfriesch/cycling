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

/// Two kept routes with shapes that cannot be mistaken for straight lines:
/// the bend loop and a triangle, the triangle loaded.
fn with_shaped_routes() -> Sim {
    let mut sim = with_a_course(&gpx_through("Lake loop", &COURSE_LOOP));
    let triangle = gpx_through(
        "Triangle",
        &[(0.0, 0.0), (0.0, 1_400.0), (1_600.0, 900.0), (0.0, 0.0)],
    );
    sim.connect_phone();
    let (status, body) = sim.phone_request(Method::Put, "/api/course", triangle.as_bytes());
    assert_eq!(status, 200, "{body}");
    sim.disconnect_phone();
    sim.advance(seconds(1));
    sim
}

/// The pixels of route row `row`'s thumbnail that differ from its raised
/// card, relative to the thumbnail's box; empty before its outline is read.
fn thumbnail_ink(sim: &Sim, row: usize) -> Vec<(usize, usize)> {
    use tornante_draw::scaled::Scaled;
    use tornante_draw::theme::{DARK, LAYOUT};
    let screen = sim.screen();
    let at = Scaled::fitting(screen.width, screen.height).expect("a panel Tornante lays out");
    let px = |units: u8| at.unit(usize::from(units));
    let gutter = px(LAYOUT.space.gutter);
    let off = px(LAYOUT.space.ring) + px(LAYOUT.space.rule).max(1);
    let tight = px(LAYOUT.space.tight);
    let row_height = at.unit(usize::from(LAYOUT.space.item) + usize::from(LAYOUT.space.rule));
    let top = px(LAYOUT.space.tight) + px(LAYOUT.space.top_line) + row * row_height;
    let card_top = top + off;
    let card_bottom = top + row_height - off;
    let card_height = card_bottom - card_top;
    let side = card_height.saturating_sub(2 * tight);
    let right = screen.width - 2 * gutter;
    let left = right.saturating_sub(side);
    let x_start = left.saturating_sub(2);
    // Keep clear of the card's rounded right corners, which show black.
    let x_end = (screen.width - gutter - px(LAYOUT.radius.card)).min(right);
    let mut ink = Vec::new();
    for y in card_top..card_bottom {
        for x in x_start..x_end {
            if screen.pixels[y * screen.width + x] != DARK.raised {
                ink.push((x - x_start, y - card_top));
            }
        }
    }
    ink
}

fn assert_shaped_routes(sim: &mut Sim) {
    for attempt in 0..10 {
        let lake = thumbnail_ink(sim, 1);
        let triangle = thumbnail_ink(sim, 2);
        if lake.is_empty() || triangle.is_empty() {
            if attempt == 9 {
                panic!(
                    "the route outlines were never read; screen:\n{}",
                    sim.screen().text()
                );
            }
            sim.advance(seconds(1));
            continue;
        }
        assert!(
            lake.len() > 20,
            "the lake route draws its outline: {} pixels",
            lake.len()
        );
        assert!(
            triangle.len() > 20,
            "the triangle draws its outline: {} pixels",
            triangle.len()
        );
        assert_ne!(
            lake, triangle,
            "each route row draws its own shape, not the other route's"
        );
        return;
    }
}

#[test]
fn the_routes_show_their_shapes_from_home_and_on_a_ride() {
    let mut sim = with_shaped_routes();
    tap(&mut sim, "TRIANGLE");
    sim.expect_text("No route");
    sim.expect_text("LAKE LOOP");
    sim.expect_text("TRIANGLE");
    assert_shaped_routes(&mut sim);
    sim.checkpoint("routes with their shapes");

    sim.press(Role::Back);
    assert!(sim.on_home(), "{}", sim.screen().text());
    sim.start_ride();
    sim.advance(seconds(1));
    sim.swipe((120, 4), (120, 200));
    sim.advance(seconds(1));
    tap(&mut sim, "Route");
    sim.expect_text("No route");
    assert_shaped_routes(&mut sim);
    sim.checkpoint("routes with their shapes on a ride");
}
