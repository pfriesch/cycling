//! Di2 hood buttons, the shift coach and the battery log through the runtime.
use super::*;
use crate::screens::ride::RidePage;
use crate::screens::workout::Page;
use tornante_domain::ride::log::Status;
use tornante_draw::chrome::{Toast, Tone};

const DI2: u8 = 128;
const CADENCE: u8 = 122;

fn peer(device_type: u8) -> Identity {
    Identity {
        device_type,
        device_number: 4242,
        transmission_type: 5,
    }
}

/// A recording ride with a Di2 whose first button page was heard.
struct Riding {
    runtime: Runtime,
    journal: Journal,
    radio: Radio,
    now: u64,
    sequence: u8,
    channels: [u8; 4],
}

impl Riding {
    fn new() -> Self {
        let mut runtime = restored(&[peer(DI2), peer(CADENCE)]);
        let (mut journal, mut radio) = (Journal::erased(), Radio::new());
        for _ in 0..SECTORS {
            tick(&mut runtime, &mut journal, &mut radio, 0);
        }
        for now in (0..1_000).step_by(10) {
            radio.channels.tick(now);
            tick(&mut runtime, &mut journal, &mut radio, now);
        }
        runtime.navigation.go(To::Page(Page::Home));
        runtime.input_received(press(Role::Act), 1_000, 1_000, &mut radio);
        let mut riding = Self {
            runtime,
            journal,
            radio,
            now: 1_000,
            sequence: 0,
            channels: [0xf0; 4],
        };
        riding.step();
        assert_eq!(riding.status(), Status::Recording);
        riding.runtime.navigation.clear_toast();
        riding.send_buttons();
        riding
    }

    fn status(&self) -> Status {
        self.runtime.ride.active().status()
    }

    fn step(&mut self) {
        self.now += 10;
        self.radio.channels.tick(self.now);
        tick(
            &mut self.runtime,
            &mut self.journal,
            &mut self.radio,
            self.now,
        );
    }

    fn send_buttons(&mut self) {
        let [one, two, three, four] = self.channels;
        let page = [0x04, two, one, four, three, 0xff, 0xff, 0xff];
        self.radio.data(DI2, page, self.now);
        self.step();
    }

    /// One D-Fly event: 1 short, 2 long, 3 held, 4 double, 0 release.
    fn hood(&mut self, channel: usize, event: u8) {
        self.sequence = (self.sequence + 1) % 16;
        self.channels[channel - 1] = event << 4 | self.sequence;
        self.now += 500;
        self.send_buttons();
    }

    fn laps(&self) -> bool {
        self.runtime.notices.lap_toast(self.now).is_some()
    }

    fn rang(&mut self) -> bool {
        let rang = self.runtime.cues.busy();
        self.runtime.cues = crate::app::cues::Cues::new();
        rang
    }
}

#[test]
fn channel_one_turns_the_ride_pages_both_ways_and_a_repeated_page_turns_none() {
    let mut riding = Riding::new();
    let first = riding.runtime.navigation.ride_page();
    riding.hood(1, 1);
    let second = riding.runtime.navigation.ride_page();
    assert_ne!(first, second);
    riding.send_buttons();
    assert_eq!(riding.runtime.navigation.ride_page(), second);
    riding.hood(1, 4);
    assert_eq!(riding.runtime.navigation.ride_page(), first);
    riding.hood(4, 4);
    assert_eq!(riding.runtime.navigation.ride_page(), second);
    riding.hood(4, 1);
    assert_eq!(riding.runtime.navigation.ride_page(), first);
    assert_eq!(riding.status(), Status::Recording);
}

#[test]
fn channel_two_laps_only_while_recording() {
    let mut riding = Riding::new();
    riding.now += 5_000;
    riding.hood(2, 1);
    assert!(riding.laps());
    riding.runtime.notices.clear_lap_toast();
    let now = riding.now + 1_000;
    riding
        .runtime
        .input_received(press(Role::Act), now, now, &mut riding.radio);
    riding.now = now;
    // The lap is still being written when the pause is asked for.
    for _ in 0..50 {
        riding.step();
    }
    assert_eq!(riding.status(), Status::Paused);
    riding.now += 5_000;
    riding.hood(2, 1);
    assert!(!riding.laps());
    assert_eq!(riding.runtime.navigation.page(), Page::Ride);
    assert_eq!(riding.status(), Status::Paused);
}

#[test]
fn a_long_press_rings_with_sounds_off_and_goes_on_while_held() {
    let mut riding = Riding::new();
    riding.runtime.preferences.options.sounds = false;
    riding.rang();
    let page = riding.runtime.navigation.ride_page();
    for channel in 1..=4 {
        riding.hood(channel, 2);
        assert!(riding.rang(), "{channel}");
        riding.hood(channel, 3);
        assert!(riding.rang(), "{channel} held");
        riding.hood(channel, 0);
        assert!(!riding.rang(), "{channel} released");
    }
    assert_eq!(riding.runtime.navigation.ride_page(), page);
    riding.hood(3, 1);
    assert!(riding.rang());
}

#[test]
fn a_short_press_closes_a_warning_first_and_leaves_plain_news_alone() {
    let mut riding = Riding::new();
    let page = riding.runtime.navigation.ride_page();
    let now = riding.now;
    let warn = Toast::new("HR HIGH", Tone::Warn);
    riding.runtime.navigation.show(warn, 4_000, now);
    riding.hood(1, 1);
    assert_eq!(riding.runtime.navigation.ride_page(), page);
    assert!(riding.runtime.navigation.toast_shown().is_none());
    // A lap's toast covers the next warning, which stays for later.
    riding.now += 5_000;
    riding.hood(2, 1);
    riding.runtime.navigation.show(warn, 9_000, riding.now);
    riding.hood(1, 1);
    assert_ne!(riding.runtime.navigation.ride_page(), page);
    riding.hood(4, 1);
    assert!(riding.runtime.navigation.toast_shown().is_some());
    riding.runtime.notices.clear_lap_toast();
    let news = Toast::new("EAT AND DRINK", Tone::Info);
    riding.runtime.navigation.show(news, 4_000, riding.now);
    riding.hood(1, 1);
    assert_ne!(riding.runtime.navigation.ride_page(), page);
}

#[test]
fn a_press_at_end_ride_keeps_the_ride_and_one_at_turn_off_stays_on() {
    let mut riding = Riding::new();
    let now = riding.now + 1_000;
    riding
        .runtime
        .input_received(press(Role::Act), now, now, &mut riding.radio);
    riding.now = now;
    riding.step();
    riding.runtime.navigation.go(To::Page(Page::EndRide));
    riding.hood(2, 1);
    assert_eq!(riding.runtime.navigation.page(), Page::Ride);
    assert_eq!(riding.status(), Status::Paused);
    riding.runtime.power.sheet = crate::app::power::Sheet::Confirm {
        since: riding.now,
        unsaved: 0,
    };
    riding.hood(1, 4);
    assert!(
        riding.runtime.power.view().is_some(),
        "a double is no answer"
    );
    riding.hood(1, 1);
    assert!(riding.runtime.power.view().is_none());
    assert!(!riding.runtime.shutdown_due());
}

#[test]
fn a_new_di2_session_does_not_act_on_the_last_press_again() {
    let mut riding = Riding::new();
    riding.hood(1, 1);
    let page = riding.runtime.navigation.ride_page();
    riding
        .radio
        .channels
        .receive(Event::Disconnected(peer(DI2)), riding.now);
    for _ in 0..500 {
        riding.step();
    }
    riding.send_buttons();
    assert_eq!(riding.runtime.navigation.ride_page(), page);
}

/// Slow cranks in the middle of the cassette for `seconds`; whether the
/// coach was heard meanwhile.
fn grind(riding: &mut Riding, seconds: u64) -> bool {
    let mut told = false;
    for second in 0..seconds {
        riding
            .radio
            .data(DI2, [0x00, 0xff, 2, 7, 85, 0xff, 0xff, 0xff], riding.now);
        // One crank turn a second: 60 rpm.
        let time = ((second + 1) * 1024) as u16;
        let turns = (second + 1) as u16;
        let ([a, b], [c, d]) = (time.to_le_bytes(), turns.to_le_bytes());
        riding
            .radio
            .data(CADENCE, [0, 0xff, 0xff, 0xff, a, b, c, d], riding.now);
        for _ in 0..100 {
            riding.step();
            told |= (riding.runtime.navigation.toast_shown())
                .is_some_and(|(toast, _)| toast.text() == b"SHIFT EASIER");
        }
    }
    told
}

#[test]
fn the_coach_speaks_on_the_ride_page_unless_turned_off() {
    let mut riding = Riding::new();
    riding.runtime.navigation.go(To::RidePage(RidePage::Main));
    // The advice is due while the note that no sensor gives a speed is up,
    // and waits for it.
    assert!(grind(&mut riding, 12));
    assert!(riding.runtime.shift_coach.advice().is_some());

    let mut quiet = Riding::new();
    quiet.runtime.preferences.options.shift_coach = false;
    assert!(!grind(&mut quiet, 12));
    assert!(quiet.runtime.shift_coach.advice().is_some(), "the field");
}

#[test]
fn the_battery_log_is_read_grown_and_kept_over_a_restart() {
    let mut media = tornante_domain::testing::formatted();
    let report = |percent: u8, now| Observation::Fresh {
        value: (percent, 3_900),
        received_ms: now,
    };
    let mut first = booted(Profile::HeartRate);
    first.log_battery(report(90, 0), Some(false), None, 0);
    assert!(
        first.battery_log.log().sessions().is_empty(),
        "nothing is logged before the file was read"
    );
    first.service_battery_log(&mut media, 0);
    for minute in 0..=10u64 {
        let now = minute * 60_000;
        first.log_battery(report(90 - minute as u8, now), Some(false), None, now);
        first.service_battery_log(&mut media, now);
    }
    // Two more points are too few to write, until Tornante turns off.
    first.log_battery(report(78, 660_000), Some(false), None, 660_000);
    first.service_battery_log(&mut media, 660_000);
    let kept = |media: &mut _| {
        let log = tornante_domain::kept::battery_log::load(media);
        log.unwrap().unwrap().sessions()[0].to
    };
    assert_eq!(kept(&mut media), 80);
    first.power.sheet = crate::app::power::Sheet::TurningOff {
        started: None,
        progress: 0,
        drawn: false,
        failed: 0,
        due: false,
    };
    first.service_battery_log(&mut media, 660_010);
    assert_eq!(kept(&mut media), 78);
    let mut second = booted(Profile::HeartRate);
    second.service_battery_log(&mut media, 0);
    let log = second.battery_log.log();
    assert_eq!((log.sessions().len(), log.sessions()[0].to), (1, 78));
    let mut reply = std::string::String::new();
    assert_eq!(second.charges_command(&mut reply), "OK");
    assert!(reply.contains("kept=1 use=90-78%/11min/3900mV"), "{reply}");
}
