//! Navigating by ear: the screen rests dark, the turns sound, and the
//! paired phone hears what to speak.
use super::support::*;
use device_api::input::Role;
use shell_simulator::sim::{Sim, seconds};

const LEGS: [(f64, f64); 3] = [(0.0, 0.0), (0.0, 1_000.0), (-600.0, 1_000.0)];

fn following(option: &str) -> Sim {
    let course = gpx_through("left", &LEGS);
    let mut sim = with_a_course(&course);
    sim.pair_iphone(seconds(1));
    assert_eq!(sim.command("OPTION SOUNDS OFF").0, "OK");
    assert_eq!(sim.command(option).0, "OK");
    let route = shell_simulator::route::Route::from_gpx(&course).unwrap();
    sim.ride_route(route);
    sim.ride_at(24.0, 180.0, 140.0, 85.0);
    sim.start_ride();
    ride_until_shown(&mut sim, "FOLLOWING COURSE", 150.0);
    sim
}

fn light(sim: &Sim) -> u8 {
    sim.device.power.0.borrow().brightness
}

#[test]
fn by_ear_the_screen_rests_dark_and_the_turn_still_sounds() {
    let mut sim = following("OPTION AUDIO_NAV ON");
    sim.advance(seconds(12));
    assert_eq!(light(&sim), 0, "dark while following");
    ride_until_only(&mut sim, "turn_soon_left", &LEFT_SOON, 760.0);
    assert_eq!(light(&sim), 0, "a turn does not light it");

    // The press that lights it does nothing else.
    let page = sim.ride_page_name();
    sim.press(Role::Move);
    assert!(light(&sim) > 0);
    assert_eq!(sim.ride_page_name(), page);
    sim.advance(seconds(12));
    assert_eq!(light(&sim), 0);

    ride_until_only(&mut sim, "turn_now_left", &LEFT_NOW, 1_000.0);
    // Standing still pauses the ride and lights the screen.
    sim.ride_at(0.0, 0.0, 0.0, 0.0);
    sim.wait_for("AUTO PAUSED", seconds(15)).unwrap();
    sim.advance(seconds(2));
    assert!(light(&sim) > 0);
    sim.ride_at(24.0, 180.0, 140.0, 85.0);
    let end = ride_until_cue(&mut sim, ARRIVAL_CUE, 1_700.0);
    assert!(end > 1_500.0);
    sim.advance(seconds(2));
    assert!(light(&sim) > 0, "arrived, so nothing is followed");
}

#[test]
fn without_it_the_screen_stays_lit_and_sounds_off_mutes_the_turns() {
    let mut sim = following("OPTION AUDIO_NAV OFF");
    let from = sim.device.sim().speaker.played.len();
    while sim.world().distance_m < 1_100.0 {
        sim.advance(seconds(5));
        assert!(light(&sim) > 0);
    }
    assert_eq!(played_since(&sim, from), Vec::<u8>::new());
    assert!(sim.device.sim().phone_server.guided.is_empty());
}

#[test]
fn the_phone_is_told_each_event_with_its_metres() {
    let mut sim = following("OPTION AUDIO_NAV ON");
    while sim.world().distance_m < 1_100.0 {
        sim.advance(seconds(1));
    }
    let words = sim.device.sim().phone_server.guided.clone();
    let what: Vec<u32> = words.iter().map(|word| word & 0x1f).collect();
    assert_eq!(what, [0x07, 0x11, 0x01], "following, left ahead, left now");
    let metres = |word: u32| word >> 8 & 0xffff;
    assert!((285..=300).contains(&metres(words[1])), "{words:x?}");
    assert!((15..=30).contains(&metres(words[2])), "{words:x?}");
    let counts: Vec<u32> = words.iter().map(|word| word >> 24).collect();
    assert_eq!(counts, [1, 2, 3]);
}
