//! The looks and the ways to work the screens a rider chooses: a backlight
//! and theme that follow the light, the red and high-contrast looks, the
//! glance strip, glove targets, hold to confirm and buttons only.
//! `SIM_ARTIFACTS=<dir>` keeps each checkpoint as a picture.
use super::pages::{RADAR, load_course, page, ride_to, rider, rider_on, shows, tap};
use device_api::input::Role;
use shell_simulator::ant::device_type;
use shell_simulator::route::{Point, Route};
use shell_simulator::sim::{Sim, minutes, seconds};
use shell_simulator::world::{Side, Vehicle};
use tornante_draw::theme::{Base, Palette};

const DAYLIGHT: Option<u16> = Some(4_000);
const TUNNEL: Option<u16> = Some(20);

#[track_caller]
fn option(sim: &mut Sim, name: &str, value: &str) {
    let (status, reply) = sim.command(&format!("OPTION {name} {value}"));
    assert_eq!(status, "OK", "{name} {value}: {reply}");
}

fn backlight(sim: &Sim) -> u8 {
    sim.device.power.0.borrow().brightness
}

fn base(sim: &Sim) -> Base {
    sim.device.sdk.style().base()
}

fn cruise(sim: &mut Sim) {
    sim.start_ride();
    sim.ride_at(27.4, 212.0, 141.0, 88.0);
    sim.advance(seconds(30));
}

#[test]
fn a_tunnel_dims_at_once_and_its_end_brightens_at_once() {
    let mut sim = rider();
    option(&mut sim, "AUTO_BRIGHTNESS", "ON");
    option(&mut sim, "THEME", "AUTO_RED");
    sim.set_ambient_light(DAYLIGHT);
    cruise(&mut sim);
    page(&mut sim, "ride/main");
    assert_eq!((backlight(&sim), base(&sim)), (100, Base::Day));
    sim.checkpoint("auto in daylight");

    sim.set_ambient_light(TUNNEL);
    sim.advance(seconds(5));
    assert_eq!((backlight(&sim), base(&sim)), (40, Base::Night));
    sim.checkpoint("auto in a tunnel");

    sim.set_ambient_light(DAYLIGHT);
    sim.advance(seconds(2));
    assert_eq!((backlight(&sim), base(&sim)), (100, Base::Day));

    // An underpass is over before it counts.
    sim.set_ambient_light(TUNNEL);
    sim.advance(700);
    sim.set_ambient_light(DAYLIGHT);
    for _ in 0..20 {
        sim.advance(100);
        assert_eq!((backlight(&sim), base(&sim)), (100, Base::Day));
    }

    // The dark that lasts is night.
    sim.set_ambient_light(TUNNEL);
    sim.advance(minutes(4));
    assert_eq!(base(&sim), Base::Red);
    assert!(backlight(&sim) <= 20, "{}", backlight(&sim));
    sim.checkpoint("auto at night in red");
}

#[test]
fn without_a_light_reading_the_level_stays_the_riders_own() {
    let mut sim = rider();
    option(&mut sim, "BRIGHTNESS", "60");
    option(&mut sim, "AUTO_BRIGHTNESS", "ON");
    sim.advance(seconds(5));
    assert_eq!(backlight(&sim), 60);
    sim.set_ambient_light(DAYLIGHT);
    sim.advance(seconds(20));
    assert_eq!(backlight(&sim), 100);
}

/// Every pixel of the frame gives off red light only.
#[track_caller]
fn red_only(sim: &Sim) {
    let screen = sim.screen();
    // Five of 31 steps of green or blue are too dark to cost night vision.
    let stray = |&pixel: &u16| pixel >> 5 & 0x3f > pixel >> 11 & 0x1f || pixel & 0x1f > 5;
    let at = screen.pixels.iter().position(stray);
    assert_eq!(at.map(|at| (at % screen.width, at / screen.width)), None);
}

#[test]
fn the_red_look_gives_off_red_light_on_every_page() {
    let mut sim = rider();
    load_course(&mut sim);
    option(&mut sim, "THEME", "RED");
    option(&mut sim, "GLANCE", "ON");
    sim.advance(seconds(1));
    red_only(&sim);
    sim.checkpoint("red home");
    sim.swipe((120, 4), (120, 160));
    sim.advance(seconds(1));
    red_only(&sim);
    sim.checkpoint("red sheet");
    sim.press(Role::Back);
    sim.start_ride();
    sim.ride_at(14.2, 268.0, 158.0, 76.0);
    ride_to(&mut sim, 1_250.0);
    sim.lap(1);
    for name in [
        "ride/main",
        "ride/lap",
        "ride/map",
        "ride/climb",
        "ride/climb-map",
    ] {
        page(&mut sim, name);
        red_only(&sim);
        sim.checkpoint(&format!("red {}", name.replace('/', " ")));
    }
}

#[test]
fn the_glance_strip_stays_through_every_ride_page() {
    let mut sim = rider();
    load_course(&mut sim);
    sim.ant_sensor(device_type::RADAR, RADAR);
    sim.pair(&["RADAR"]);
    option(&mut sim, "GLANCE", "ON");
    sim.start_ride();
    sim.ride_at(14.2, 268.0, 158.0, 76.0);
    ride_to(&mut sim, 1_250.0);
    sim.lap(1);
    // The road tips the speed between 14.1 and 14.2.
    for name in [
        "ride/main",
        "ride/lap",
        "ride/map",
        "ride/climb",
        "ride/climb-map",
    ] {
        page(&mut sim, name);
        let strip = strip(&sim);
        assert_eq!(strip.len(), 6, "{name}: {strip:?}");
        for reading in ["14.", "158", "BPM", "268", "W", "CLEAR"] {
            assert!(
                strip.iter().any(|run| run.starts_with(reading)),
                "{name}: {strip:?}"
            );
        }
        sim.checkpoint(&format!("glance {}", name.replace('/', " ")));
    }
    page(&mut sim, "ride/map");
    sim.vehicle(Vehicle {
        range_m: 110.0,
        closing_kmh: 30.0,
        fast: false,
        side: Side::Behind,
    });
    sim.advance(seconds(6));
    let strip = strip(&sim);
    let metres = strip.iter().rev().find_map(|run| run.parse::<u32>().ok());
    assert!((40..90).contains(&metres.unwrap()), "{strip:?}");
    assert_eq!(strip.last().unwrap(), "M");
    sim.checkpoint("glance with a car behind");
}

/// What the strip reads, from the left.
fn strip(sim: &Sim) -> Vec<String> {
    let screen = sim.screen();
    let runs = screen.frame().read().into_iter();
    let mut runs: Vec<_> = runs.filter(|run| run.y > screen.height - 23).collect();
    runs.sort_by_key(|run| run.x);
    runs.into_iter().map(|run| run.text.to_string()).collect()
}

#[test]
fn a_workout_keeps_its_page_over_the_glance_strip() {
    let flat = Route::loop_around(Point::new(-33.45, -70.66), 9_000.0, 20.0);
    let mut sim = rider_on(flat);
    option(&mut sim, "GLANCE", "ON");
    sim.load_workout(&tornante_domain::workout::fixtures::VO2_MAX);
    sim.advance(seconds(1));
    sim.press_home_start();
    sim.ride_at(27.0, 160.0, 128.0, 88.0);
    sim.advance(minutes(3));
    assert_eq!(sim.ride_page_name().as_deref(), Some("ride/workout"));
    shows(&sim, &["LEFT", "NEXT", "BPM"]);
    sim.checkpoint("glance ride workout");
}

/// The stops on the sheet before Settings.
const TO_SETTINGS: usize = 5;

/// Hold a finger on what reads `words`, then lift.
#[track_caller]
fn rest(sim: &mut Sim, words: &str, ms: u64) {
    let run = sim.screen().run(words);
    let run = run.unwrap_or_else(|| panic!("no {words}; screen:\n{}", sim.screen().text()));
    sim.long_press(run.x as u16 + 4, run.y as u16 + 6, ms);
    sim.advance(seconds(1));
}

#[test]
fn the_rider_sets_the_looks_and_controls_on_the_device() {
    let mut sim = rider();
    sim.swipe((120, 4), (120, 160));
    sim.advance(seconds(1));
    tap(&mut sim, "Settings");
    tap(&mut sim, "Display");
    sim.checkpoint("settings display");
    tap(&mut sim, "High contrast");
    tap(&mut sim, "Colors");
    let style = sim.device.sdk.style();
    assert!(style.contrast());
    assert_eq!(style.palette(), Palette::RedGreen);
    sim.checkpoint("settings display in high contrast");
    sim.press(Role::Back);
    tap(&mut sim, "Controls");
    tap(&mut sim, "Large targets");
    sim.checkpoint("settings controls with large targets");
    tap(&mut sim, "Hold to confirm");
    sim.checkpoint("settings controls with hold to confirm");

    sim.advance(seconds(5));

    // From here a tap does nothing and a rest acts, once.
    let options = sim.command("OPTION").1;
    tap(&mut sim, "Hold to confirm");
    assert_eq!(sim.command("OPTION").1, options, "a tap");
    let run = sim.screen().run("Hold to confirm").unwrap();
    sim.finger_at(run.x as u16 + 4, run.y as u16 + 6);
    sim.advance(500);
    sim.finger_at(run.x as u16 + 4, run.y as u16 + 6);
    sim.checkpoint("a finger resting to confirm");
    sim.lift_finger();
    sim.advance(seconds(1));
    assert_eq!(sim.command("OPTION").1, options, "half a rest");
    sim.checkpoint("the finger lifted too soon");
    let blank = sim.screen().pixels[..240].iter().all(|&pixel| pixel == 0);
    assert!(blank, "the bar goes with the finger");
    rest(&mut sim, "Hold to confirm", 1_200);
    assert!(sim.command("OPTION").1.contains("dwell=off"));
}

#[test]
fn with_buttons_only_the_panel_is_dead_and_three_keys_reach_everything() {
    let mut sim = rider();
    option(&mut sim, "BUTTONS_ONLY", "ON");
    let home = sim.screen().text();
    sim.swipe((120, 4), (120, 160));
    sim.tap(120, 200);
    sim.advance(seconds(1));
    assert_eq!(sim.screen().text(), home, "touch does nothing");

    sim.hold(Role::Move, 2_000);
    sim.advance(seconds(1));
    shows(&sim, &["Settings"]);
    sim.checkpoint("buttons only sheet");
    // MOVE goes round the sheet; ACT runs what is ringed.
    for _ in 0..TO_SETTINGS {
        sim.press(Role::Move);
    }
    sim.checkpoint("buttons only sheet at settings");
    sim.press(Role::Act);
    shows(&sim, &["Display", "Controls", "Ride pages"]);
    sim.press(Role::Move);
    sim.press(Role::Act);
    shows(&sim, &["Buttons only", "Large targets"]);
    sim.checkpoint("buttons only settings");
    for _ in 0..3 {
        if !sim.on_home() {
            sim.press(Role::Back);
        }
    }

    // The same hold opens the sheet over a ride.
    cruise(&mut sim);
    page(&mut sim, "ride/main");
    sim.hold(Role::Move, 2_000);
    sim.advance(seconds(1));
    shows(&sim, &["Settings"]);
    sim.checkpoint("buttons only sheet over a ride");
    sim.press(Role::Back);
    sim.advance(seconds(1));
    assert!(!sim.screen().contains("Settings"));
    assert_eq!(sim.ride_page_name().as_deref(), Some("ride/main"));
}
