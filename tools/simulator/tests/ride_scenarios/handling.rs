//! Lean, braking, the road and a wheel on a stand, from the simulated motion
//! sensor to the terminal, the journal and the pages.
use super::*;
use device_api::server::Method;
use shell_simulator::motion::{Ground, MotionSensor};
use tornante_domain::ride::road::Surface;

/// A value of a `name=value` reply.
#[track_caller]
fn value(sim: &mut Sim, command: &str, name: &str) -> String {
    let (status, reply) = sim.command(command);
    assert_eq!(status, "OK", "{command}: {reply}");
    reply
        .split_whitespace()
        .find_map(|word| word.strip_prefix(name)?.strip_prefix('='))
        .unwrap_or_else(|| panic!("no {name} in {reply}"))
        .to_owned()
}

#[track_caller]
fn number(sim: &mut Sim, command: &str, name: &str) -> i32 {
    let value = value(sim, command, name);
    value.parse().unwrap_or_else(|_| panic!("{name}={value}"))
}

/// Change speed evenly to `to_kmh` over `ms`.
fn ramp(sim: &mut Sim, to_kmh: f64, ms: u64) {
    let from = sim.world().speed_kmh;
    let steps = ms / 50;
    for step in 1..=steps {
        sim.world().speed_kmh = from + (to_kmh - from) * step as f64 / steps as f64;
        sim.advance(50);
    }
}

/// A rider on a 200 m circle, ridden anticlockwise, at rest with the motion
/// sensor settled and a ride started.
fn circling() -> Sim {
    circle(rider())
}

fn circle(mut sim: Sim) -> Sim {
    sim.pair(&["SPEED/CAD"]);
    sim.ride_route(Route::loop_around(Point::new(-33.45, -70.66), 200.0, 0.0));
    sim.world().motion = Some(MotionSensor::default());
    sim.advance(seconds(10));
    sim.start_ride();
    sim
}

#[test]
fn a_ride_records_its_lean_and_braking() {
    let mut sim = circling();
    for _ in 0..4 {
        ramp(&mut sim, 36.0, 6_000);
        sim.advance(seconds(4));
        // 36 km/h in 2.5 s is 0.41 g.
        ramp(&mut sim, 0.0, 2_500);
        sim.advance(seconds(4));
    }
    assert_eq!(value(&mut sim, "RIDE LEAN", "forward"), "learned");
    let brake = number(&mut sim, "RIDE LEAN", "max_brake_cg");
    assert!((34..=48).contains(&brake), "{brake} for 0.41 g");
    assert!(number(&mut sim, "RIDE LEAN", "hard_brakes") >= 1);

    ramp(&mut sim, 36.0, 6_000);
    sim.advance(seconds(10));
    // 10 m/s round 31.8 m is 17.8 degrees.
    let lean = number(&mut sim, "RIDE LEAN", "lean_deg");
    assert!((-20..=-16).contains(&lean), "{lean}");
    sim.advance(seconds(5));
    sim.stop_ride();

    let ride = &sim.rides()[0];
    let leaning = |s: &&Sample| (s.handling.lean_deg).is_some_and(|deg| (-21..=-15).contains(&deg));
    assert!(ride.samples().filter(leaning).count() >= 10);
    let hardest = ride.samples().filter_map(|s| s.handling.accel_cg).min();
    assert_eq!(hardest, Some(-brake as i8), "the journal has the hardest");
}

#[test]
fn a_ride_logs_the_road_and_its_potholes_where_they_were() {
    let mut sim = circling();
    // Faster, a sensor at 100 Hz cannot hold the pitch of cobbles.
    ramp(&mut sim, 20.0, 5_000);
    for (ground, surface) in [
        (Ground::Smooth, "smooth"),
        (Ground::Rough, "rough"),
        (Ground::Cobbles, "cobbles"),
        (Ground::Gravel, "gravel"),
        (Ground::Smooth, "smooth"),
    ] {
        sim.world().motion.as_mut().unwrap().ground = ground;
        sim.advance(seconds(8));
        let (_, report) = sim.command("RIDE ROAD");
        assert!(
            report.starts_with(&format!("surface={surface} ")),
            "{report}"
        );
    }
    let mut holes = Vec::new();
    for _ in 0..3 {
        holes.push(sim.world().position().unwrap());
        sim.world().motion.as_mut().unwrap().jolt_g = 2.5;
        sim.advance(seconds(5));
    }
    assert_eq!(number(&mut sim, "RIDE ROAD", "potholes"), 3);
    let (_, report) = sim.command("RIDE ROAD");
    assert_eq!(report.matches("pothole:").count(), 3, "{report}");
    sim.stop_ride();

    let ride = &sim.rides()[0];
    let jolted: Vec<_> = ride
        .samples()
        .filter(|s| s.road.is_some_and(|road| road.pothole().is_some()))
        .collect();
    assert_eq!(jolted.len(), 3, "each pothole is in one sample");
    for (sample, hole) in jolted.iter().zip(&holes) {
        assert_eq!(sample.road.unwrap().pothole(), Some(10), "2.5 g");
        let (lat, lon) = sample.location_e7.unwrap();
        let at = Point::new(f64::from(lat) / 1e7, f64::from(lon) / 1e7);
        let off = shell_simulator::route::distance_m(at, *hole);
        assert!(off < 25.0, "logged {off:.0} m from the hole");
    }
    for surface in Surface::ALL {
        let on = |s: &&Sample| s.road.is_some_and(|road| road.surface() == Some(surface));
        assert!(ride.samples().filter(on).count() >= 4, "{surface:?}");
    }
}

#[test]
fn without_a_motion_sensor_a_ride_has_gps_lean_and_no_road() {
    let mut sim = circling();
    sim.world().motion = None;
    ramp(&mut sim, 36.0, 5_000);
    sim.advance(seconds(10));
    assert_eq!(value(&mut sim, "RIDE ROAD", "surface"), "none");
    let lean = number(&mut sim, "RIDE LEAN", "lean_deg");
    assert!((-20..=-16).contains(&lean), "{lean}");
    sim.stop_ride();
    assert!(sim.rides()[0].samples().all(|s| s.road.is_none()));
}

/// The speed sensor's page, open and past the moment ACT ignores.
fn wheel_page(shake_g: f64) -> Sim {
    let mut sim = rider();
    sim.pair(&["SPEED/CAD"]);
    let mut sensor = MotionSensor::default();
    sensor.wheel_shake_g = shake_g;
    sim.world().motion = Some(sensor);
    sim.advance(seconds(10));
    sim.home("SENSORS");
    sim.open_sensor_detail("SPEED/CAD");
    sim.advance(seconds(1));
    sim.checkpoint("speed sensor page");
    sim
}

/// Spin the wheel on the stand to 30 km/h and let it run down over `ms`.
fn spin(sim: &mut Sim, ms: u64) {
    sim.press(Role::Act);
    sim.wait_for("Lift and spin wheel", seconds(2)).unwrap();
    sim.checkpoint("wheel check asks for a spin");
    ramp(sim, 30.0, 1_000);
    sim.wait_for("Hold the bike still", seconds(5)).unwrap();
    sim.checkpoint("wheel check measures");
    ramp(sim, 0.0, ms);
}

#[test]
fn a_free_wheel_a_rubbing_one_and_a_shaking_one_are_told_apart() {
    for (shake_g, ms, verdict) in [
        (0.0, 60_000, "Wheel spins free"),
        (0.0, 12_000, "Wheel drags"),
        (0.06, 60_000, "Wheel shakes"),
        (0.06, 12_000, "Drags and shakes"),
    ] {
        let mut sim = wheel_page(shake_g);
        spin(&mut sim, ms);
        sim.wait_for(verdict, seconds(8))
            .unwrap_or_else(|e| panic!("{e}: {:?}", sim.command("RIDE SPIN")));
        sim.checkpoint(verdict);
    }
}

#[test]
fn a_wheel_check_gives_up_and_stops_when_asked() {
    let mut sim = wheel_page(0.0);
    sim.press(Role::Act);
    sim.wait_for("Lift and spin wheel", seconds(2)).unwrap();
    sim.press(Role::Act);
    sim.wait_gone("Lift and spin wheel", seconds(2)).unwrap();
    assert_eq!(value(&mut sim, "RIDE SPIN", "state"), "idle");
    assert_eq!(value(&mut sim, "RIDE SPIN START", "state"), "waiting");
    assert_eq!(sim.command("RIDE SPIN START").0, "BUSY");
    sim.wait_for("Wheel not spun", seconds(62)).unwrap();
    assert_eq!(value(&mut sim, "RIDE SPIN STOP", "state"), "idle");
}

/// Give `page` the main page with these fields in place of its own four, as a
/// phone does.
fn show_the_fields(sim: &mut Sim, page: &str, labels: [&str; 4]) {
    let json = |sim: &mut Sim, path: &str| -> serde_json::Value {
        let (status, text) = sim.phone_request(Method::Get, path, b"");
        assert_eq!(status, 200, "{text}");
        serde_json::from_str(&text).unwrap()
    };
    let screens = json(sim, "/api/screens");
    let catalogue = json(sim, "/api/screens/catalogue");
    let main = (screens["screens"].as_array().unwrap().iter())
        .find(|screen| screen["name"] == "ride/main")
        .unwrap();
    let text = main["nodes"].as_str().unwrap();
    let mut nodes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect();
    let field = |label: &str| {
        let tiles = catalogue["tiles"].as_array().unwrap();
        let tile = (tiles.iter())
            .find(|tile| tile["tile"] == "field" && tile["label"] == label)
            .unwrap_or_else(|| panic!("no field {label}"));
        let part = |name: &str| tile[name].as_u64().unwrap() as u8;
        (part("id"), part("arg"))
    };
    let kind = |name: &str| catalogue["kinds"][name].as_u64().unwrap() as u8;
    let (leaf, hero) = (kind("leaf"), kind("hero"));
    let mut wanted = labels.into_iter();
    for node in nodes.chunks_mut(4) {
        if node[0] & !hero == leaf + field("LEAN DEG").0
            && let Some(label) = wanted.next()
        {
            node[1] = field(label).1;
        }
    }
    let base = &screens["revision"];
    let path = format!("/api/screens/ride/{page}?base={base}");
    let (status, reply) = sim.phone_request(Method::Put, &path, &nodes);
    assert_eq!(status, 200, "{reply}");
}

#[test]
fn the_ride_page_shows_the_handling_and_road_fields() {
    let mut sim = rider();
    sim.connect_phone();
    let own = ["ROUGH G", "POTHOLES", "SPD KM/H", "CAD RPM"];
    show_the_fields(&mut sim, "custom", own);
    let main = ["LEAN DEG", "MAX LEAN", "ACCEL G", "BRAKE MAX G"];
    show_the_fields(&mut sim, "main", main);
    let mut sim = circle(sim);
    for _ in 0..4 {
        ramp(&mut sim, 36.0, 6_000);
        sim.advance(seconds(4));
        ramp(&mut sim, 0.0, 2_500);
        sim.advance(seconds(4));
    }
    ramp(&mut sim, 36.0, 6_000);
    sim.world().motion.as_mut().unwrap().ground = Ground::Rough;
    sim.world().motion.as_mut().unwrap().jolt_g = 2.5;
    sim.advance(seconds(12));
    sim.checkpoint("handling and road fields");
    let mut shown = sim.screen().text();
    sim.ride_page("ride/custom");
    sim.checkpoint("road fields on the rider's own page");
    shown.push_str(&sim.screen().text());
    for reading in [
        "LEAN DEG\nMAX LEAN\n18\n18\n",
        "BRAKE MAX G\n",
        "ROUGH G\nPOTHOLES\n",
    ] {
        assert!(shown.contains(reading), "{reading:?} in {shown}");
    }
    // The road's roughness is still settling when the page is turned.
    assert!(shown.contains("POTHOLES\n0.3"), "rough: {shown}");
    let (_, holes) = shown.split_once("POTHOLES\n").unwrap();
    assert_eq!(holes.lines().nth(1), Some("1"), "one pothole: {shown}");
}

#[test]
fn a_ride_with_the_motion_sensor_replays_exactly() {
    fn scenario(sim: &mut Sim) {
        sim.world().motion = Some(MotionSensor::default());
        sim.pair(&["SPEED/CAD"]);
        sim.advance(seconds(10));
        sim.start_ride();
        ramp(sim, 30.0, 5_000);
        sim.world().motion.as_mut().unwrap().jolt_g = 2.5;
        sim.advance(seconds(30));
        ramp(sim, 0.0, 2_500);
        sim.stop_ride();
        let holes = |s: &&Sample| s.road.is_some_and(|road| road.pothole().is_some());
        assert_eq!(sim.rides()[0].samples().filter(holes).count(), 1);
    }
    assert_replays_exactly(equip(hashed().boot()), scenario, false);
}
