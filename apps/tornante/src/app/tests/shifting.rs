//! A saved Di2 through the runtime and a radio fake: its gears, and asking
//! it for its gear counts.
use super::*;
use tornante_domain::sensors::shifting::COUNTS_REQUEST;

const DI2: u8 = 128;

fn di2() -> Identity {
    Identity {
        device_type: DI2,
        device_number: 4242,
        transmission_type: 5,
    }
}

fn ant_shifting() -> Identity {
    Identity {
        device_type: 34,
        device_number: 555,
        transmission_type: 5,
    }
}

/// Runs from `from` to `to`, the Di2 sending its gears every second and
/// the bridge taking and answering each send, as the C606's does.
fn ride(runtime: &mut Runtime, radio: &mut Radio, from: u64, to: u64) {
    for now in (from..to).step_by(10) {
        if now % 1_000 == 0 {
            radio.data(DI2, [0x00, 0xff, 2, 7, 85, 0xff, 0xff, 0xff], now);
        }
        if let Some((id, _, _)) = radio.channels.pending_send() {
            radio.channels.send_submitted(id, now);
            radio.channels.send_reply(id, true, now);
        }
        radio.channels.tick(now);
        advance(runtime, radio, now);
    }
}

fn asked(radio: &Radio) -> usize {
    radio
        .requests
        .iter()
        .filter(|op| matches!(op, AntOperation::Send { data, .. } if *data == COUNTS_REQUEST))
        .count()
}

#[test]
fn a_di2_is_asked_for_its_counts_every_ten_seconds_until_they_arrive() {
    let mut runtime = restored(&[di2()]);
    let mut radio = Radio::new();
    ride(&mut runtime, &mut radio, 0, 25_000);
    assert_eq!(asked(&radio), 3, "at the first page, then 10 s and 20 s on");
    radio.data(DI2, [0x11, 0xff, 2, 12, 0xff, 0xff, 0xff, 0xff], 25_000);
    ride(&mut runtime, &mut radio, 25_010, 60_000);
    assert_eq!(asked(&radio), 3, "never again once the counts are known");
}

#[test]
fn a_silent_di2_is_not_asked() {
    let mut runtime = restored(&[di2()]);
    let mut radio = Radio::new();
    for now in (0..30_000).step_by(10) {
        radio.channels.tick(now);
        advance(&mut runtime, &mut radio, now);
    }
    assert_eq!(asked(&radio), 0);
}

#[test]
fn a_new_di2_session_asks_for_the_counts_again() {
    let mut runtime = restored(&[di2()]);
    let mut radio = Radio::new();
    ride(&mut runtime, &mut radio, 0, 15_000);
    assert_eq!(asked(&radio), 2, "at the first page and 10 s on");
    radio
        .channels
        .receive(device_api::ant::Event::Disconnected(di2()), 15_000);
    ride(&mut runtime, &mut radio, 15_010, 36_000);
    assert_eq!(
        asked(&radio),
        4,
        "the new session learns no counts, so it asks again"
    );
}

#[test]
fn a_di2_alone_keeps_its_gears_and_they_reach_the_sample() {
    let mut runtime = restored(&[di2()]);
    let mut radio = Radio::new();
    ride(&mut runtime, &mut radio, 0, 5_000);
    let shifting = runtime.readings.shifting(4_990).unwrap();
    assert_eq!((shifting.front, shifting.rear), (Some(2), Some(7)));
    let gears = runtime.readings.live.gears;
    assert_eq!((gears.front, gears.rear), (Some(2), Some(7)));
}

#[test]
fn an_ant_shifting_sensor_gives_sram_gears_and_feeds_the_gear_ratio() {
    let mut runtime = restored(&[ant_shifting()]);
    let mut radio = Radio::new();
    for now in (0..5_000).step_by(10) {
        if now % 1_000 == 0 {
            // Front 2 of 2 and rear 3 of 12, both zero-based on the wire.
            radio.data(34, [0x01, 0, 0xff, 1 << 5 | 2, 2 << 5 | 12, 0, 0, 0], now);
        }
        radio.channels.tick(now);
        advance(&mut runtime, &mut radio, now);
    }
    let shifting = runtime.readings.shifting(4_990).unwrap();
    assert_eq!((shifting.front, shifting.rear), (Some(2), Some(3)));
    assert_eq!(
        shifting.counts,
        Some(tornante_domain::sensors::shifting::Counts { front: 2, rear: 12 })
    );
    assert_eq!(asked(&radio), 0, "ANT+ shifting needs no counts request");
    let mut options = runtime.preferences.options;
    assert!(options.drivetrain.set_front(&[34, 50]));
    assert!(options.drivetrain.set_rear(&[34, 30, 12]));
    assert_eq!(options.drivetrain.ratio_hundredths(2, 3), Some(417));
}

#[test]
fn the_sensor_menu_reads_the_live_di2s_battery_and_gears() {
    let mut runtime = restored(&[di2()]);
    let mut radio = Radio::new();
    ride(&mut runtime, &mut radio, 0, 5_000);
    runtime
        .navigation
        .go(To::Page(crate::screens::workout::Page::Sensors));
    runtime.refresh_sensor_menu(&radio, 4_990);
    let groupset = runtime.menu.groupset(di2()).expect("the live Di2");
    assert_eq!(groupset.percent, Some(85));
    assert_eq!(groupset.gears, Some((Some(2), Some(7))));
    assert_eq!(groupset.minutes_left, None);
    assert_eq!(groupset.seen, None);
    let own = runtime.menu.own();
    assert_eq!(own.percent, runtime.readings.live.battery_percent);
    assert_eq!(own.charging, runtime.readings.battery.charging());
    assert_eq!(
        own.minutes_left,
        runtime.readings.battery_life.minutes_left(4_990)
    );
}
