use super::*;
use device_api::server::Method;
use firmware_services::why::{Fields, Value};

const SANTIAGO: &[u8] =
    include_bytes!("../../../../packages/terrain/tests/data/santiago-centro.terrain");

/// A JSON answer of the device's phone API.
fn json(sim: &mut Sim, method: Method, path: &str, body: &[u8]) -> serde_json::Value {
    let (status, text) = sim.phone_request(method, path, body);
    assert!((200..300).contains(&status), "{path}: {status} {text}");
    serde_json::from_str(&text).unwrap_or_default()
}

/// Puts the key that routes to the next saved place where the main ride page
/// shows the cadence.
fn place_key_for_cadence(sim: &mut Sim) {
    let screens = json(sim, Method::Get, "/api/screens", b"");
    let catalogue = json(sim, Method::Get, "/api/screens/catalogue", b"");
    let leaf = |name: &str, label: &str| {
        let tiles = catalogue["tiles"].as_array().unwrap();
        let tile = tiles
            .iter()
            .find(|tile| tile["tile"] == name && tile["label"] == label)
            .unwrap_or_else(|| panic!("no {name}({label})"));
        let kind = catalogue["kinds"]["leaf"].as_u64().unwrap() + tile["id"].as_u64().unwrap();
        [kind as u8, tile["arg"].as_u64().unwrap() as u8]
    };
    let main = screens["screens"]
        .as_array()
        .unwrap()
        .iter()
        .find(|screen| screen["name"] == "ride/main")
        .unwrap();
    let hex = main["nodes"].as_str().unwrap();
    let mut nodes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect();
    let (cadence, key) = (leaf("field", "CAD RPM"), leaf("function", "PLACE"));
    let node = nodes
        .chunks_mut(4)
        .find(|node| node[..2] == cadence)
        .expect("the main page shows the cadence");
    node[..2].copy_from_slice(&key);
    let path = format!("/api/screens/ride/main?base={}", screens["revision"]);
    json(sim, Method::Put, &path, &nodes);
}

/// A free ride through central Santiago with the map installed, a place
/// saved 4 km away and these phone settings.
fn free_ride(settings: &str) -> Sim {
    let mut sim = Sim::new();
    sim.fit_bulk(Presence::Ready);
    let mut sim = equip(sim.boot());
    sim.init_bulk();
    sim.format_files();
    sim.install_terrain(b"CHILE-TERRAIN-V1", SANTIAGO);
    sim.connect_phone();
    json(
        &mut sim,
        Method::Put,
        &format!("/api/settings?{settings}"),
        b"",
    );
    let place = "/api/places?name=Home&lat_e7=-334250000&lon_e7=-706290000";
    json(&mut sim, Method::Put, place, b"");
    place_key_for_cadence(&mut sim);
    sim.disconnect_phone();
    let road = gpx_through("road", &[(0.0, 0.0), (0.0, 6_000.0)]);
    sim.ride_route(Route::from_gpx(&road).unwrap());
    sim.pair(&["SPEED/CAD"]);
    sim.ride_at(25.0, 180.0, 140.0, 85.0);
    sim.start_ride();
    sim.advance(seconds(30));
    sim
}

/// Presses the key for the way to the saved place; the metres of it and of
/// its main roads.
fn route_home(sim: &mut Sim) -> (u32, u32) {
    sim.ride_page("ride/main");
    let key = sim.screen().find("PLACE").into_iter().next().unwrap();
    sim.tap(key.x as u16, key.y as u16);
    sim.advance(seconds(30));
    let mut routed = String::new();
    let mut sink = |_, field, value: Value<'_>| {
        if let ("routed", Value::Debug(value)) = (field, value) {
            routed = format!("{value:?}");
        }
    };
    sim.device.sdk.state(&mut Fields::new(&mut sink));
    let metres = |name: &str| {
        let (_, rest) = routed
            .split_once(name)
            .unwrap_or_else(|| panic!("no route: {routed}"));
        let number = rest.split([',', ' ', '}']).next().unwrap();
        number.parse::<f32>().unwrap() as u32
    };
    (metres("length_m: "), metres("major_m: "))
}

#[test]
fn the_way_to_a_saved_place_keeps_to_the_roads_the_rider_chose() {
    let (any_m, any_major_m) = route_home(&mut free_ride("route_surface=any&route_traffic=any"));
    let mut sim = free_ride("route_surface=paved&route_traffic=quiet");
    let (quiet_m, quiet_major_m) = route_home(&mut sim);
    assert!(any_m > 3_000, "{any_m}");
    assert!(
        quiet_major_m * 2 < any_major_m && quiet_m < any_m * 3 / 2,
        "quiet {quiet_m} m, {quiet_major_m} m on main roads; any {any_m} m, {any_major_m} m"
    );
    sim.ride_page("ride/map");
    assert!(course_pixels(&sim) > 100, "the map draws the route");
}
