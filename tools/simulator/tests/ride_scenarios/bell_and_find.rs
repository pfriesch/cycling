//! The rider's bell, and the phone that looks for the device.
use super::support::*;
use device_api::input::Role;
use device_api::server::Method;
use shell_simulator::sim::{Sim, seconds};

const THANKS: [u8; 3] = [21, 10, 10];

fn played(sim: &Sim) -> usize {
    sim.device.sim().speaker.played.len()
}

/// A ride, with the paired phone in the pocket.
fn riding() -> Sim {
    let mut sim = equip(Sim::new().boot());
    sim.pair_iphone(seconds(1));
    sim.ride_at(25.0, 180.0, 140.0, 85.0);
    sim.start_ride();
    sim.advance(seconds(5));
    sim
}

#[test]
fn a_bell_rings_from_the_sheet_on_a_ride_and_goes_back_to_it() {
    let mut sim = riding();
    let from = played(&sim);
    sim.swipe((120, 4), (120, 200));
    sim.advance(seconds(1));
    sim.checkpoint("sheet with the bell");
    let bell = sim.screen().run("Bell").expect("a Bell entry");
    sim.tap(bell.x as u16 + 4, bell.y as u16);
    sim.expect_text("Coffee stop");
    sim.checkpoint("bells");
    let thanks = sim.screen().run("Thanks").expect("a Thanks row");
    sim.tap(thanks.x as u16 + 4, thanks.y as u16);
    sim.advance(seconds(3));
    assert_eq!(
        cues_since(&sim, from),
        [("bell_thanks".to_string(), THANKS.to_vec())]
    );
    assert_eq!(sim.tornante_page(), "ride");
    assert_eq!(sim.ride_state(), "recording");

    // The buttons do it all too, and start from the bell last rung.
    sim.swipe((120, 4), (120, 200));
    sim.advance(seconds(1));
    let bell = sim.screen().run("Bell").expect("a Bell entry");
    sim.tap(bell.x as u16 + 4, bell.y as u16);
    sim.press(Role::Move);
    sim.press(Role::Act);
    sim.advance(seconds(3));
    let last = cues_since(&sim, from).pop().unwrap();
    assert_eq!(last.0, "bell_stopping");
}

#[test]
fn a_bell_rings_by_command_and_by_phone_with_sounds_off() {
    let mut sim = riding();
    assert_eq!(sim.command("OPTION SOUNDS OFF").0, "OK");
    let from = played(&sim);
    assert_eq!(sim.command("BELL").0, "OK");
    sim.advance(seconds(3));
    assert_eq!(sim.command("BELL CAR_BACK").0, "OK");
    sim.advance(seconds(3));
    assert_eq!(sim.command("BELL MOO").0, "INVALID");
    let ring = |sim: &mut Sim, path| sim.phone_request(Method::Post, path, b"").0;
    assert_eq!(ring(&mut sim, "/api/bell?say=passing_left"), 204);
    sim.advance(seconds(4));
    assert_eq!(ring(&mut sim, "/api/bell?say=moo"), 400);
    let names: Vec<String> = cues_since(&sim, from).into_iter().map(|c| c.0).collect();
    assert_eq!(names, ["bell", "bell_car_back", "bell_passing_left"]);
}

#[test]
fn the_phone_finds_the_device_by_beeps_and_flashes_until_a_touch() {
    let mut sim = equip(Sim::new().boot());
    sim.connect_phone();
    sim.advance(seconds(60));
    let from = played(&sim);
    let (status, _) = sim.phone_request(Method::Post, "/api/find", b"");
    assert_eq!(status, 204);
    sim.expect_text("TAP TO STOP");
    let corner = |sim: &Sim| {
        let screen = sim.screen();
        screen.pixels[160 * screen.width + 2]
    };
    let mut flashes = 0;
    let mut last = corner(&sim);
    for _ in 0..40 {
        sim.advance(100);
        let now = corner(&sim);
        flashes += u32::from(now != last);
        last = now;
        assert_eq!(sim.device.power.0.borrow().brightness, 100);
    }
    assert!((7..=9).contains(&flashes), "one flash a second: {flashes}");
    let heard = cues_since(&sim, from);
    assert_eq!(heard[0], ("find".to_string(), vec![22, 10, 22, 10]));

    sim.tap(120, 160);
    sim.expect_no_text("TAP TO STOP");
    assert_eq!(sim.tornante_page(), "home", "the touch did nothing else");
    let quiet = played(&sim);
    sim.advance(seconds(10));
    assert_eq!(played(&sim), quiet);
}

#[test]
fn finding_ends_by_itself_and_never_starts_under_a_rider() {
    let mut sim = riding();
    assert_eq!(sim.phone_request(Method::Post, "/api/find", b"").0, 409);
    sim.expect_no_text("TAP TO STOP");
    // Parked with the ride still open, it can be found.
    sim.ride_at(0.0, 0.0, 0.0, 0.0);
    sim.advance(seconds(20));
    assert_eq!(sim.phone_request(Method::Post, "/api/find", b"").0, 204);
    sim.advance(seconds(3));
    sim.expect_text("TAP TO STOP");
    sim.advance(seconds(60));
    sim.expect_no_text("TAP TO STOP");
    assert_eq!(sim.phone_request(Method::Post, "/api/find", b"").0, 204);
    assert_eq!(sim.phone_request(Method::Delete, "/api/find", b"").0, 204);
    sim.advance(seconds(1));
    sim.expect_no_text("TAP TO STOP");
    // Riding off ends it.
    assert_eq!(sim.phone_request(Method::Post, "/api/find", b"").0, 204);
    sim.advance(seconds(1));
    sim.expect_text("TAP TO STOP");
    sim.ride_at(20.0, 180.0, 140.0, 85.0);
    sim.advance(seconds(6));
    sim.expect_no_text("TAP TO STOP");
}
