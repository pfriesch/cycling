//! The Di2 battery log through the runtime: its file, the groupset facts it
//! feeds, forgetting, and never writing during a ride.
use super::*;
use crate::clock::Zone;
use crate::screens::sensors::{Action, Connection};
use crate::screens::workout::Page;
use device_api::bulk::ReadWrite;
use tornante_domain::kept::StoreError;
use tornante_domain::kept::shift_battery as kept;
use tornante_domain::sensors::ant::device_type;

const DI2: u8 = device_type::SHIFTING_DI2;
const SHIFTING: u8 = device_type::SHIFTING;
const BASE_UTC: u32 = 20_790 * 86_400;

fn di2(number: u16) -> Identity {
    Identity {
        device_type: DI2,
        device_number: number,
        transmission_type: 5,
    }
}

fn ant_shifting() -> Identity {
    Identity {
        device_type: SHIFTING,
        device_number: 555,
        transmission_type: 5,
    }
}

fn page(percent: u8) -> [u8; 8] {
    [0x00, 0xff, 2, 7, percent, 0xff, 0xff, 0xff]
}

fn connect(radio: &mut Radio, peer: Identity, now: u64) {
    radio.channels.connect(peer, now).unwrap();
    radio.channels.receive(Event::Connected(peer), now);
}

fn switch_to(radio: &mut Radio, old: Identity, peer: Identity, now: u64) {
    radio.channels.disconnect(old.device_type, now);
    radio.channels.receive(Event::Disconnected(old), now);
    connect(radio, peer, now);
}

fn observe(
    runtime: &mut Runtime,
    radio: &mut Radio,
    media: &mut impl ReadWrite,
    peer: Identity,
    data: [u8; 8],
    now: u64,
    utc: Option<u32>,
) {
    radio.data(peer.device_type, data, now);
    runtime.receive_ant(radio, now);
    runtime.log_shift_battery(utc.map(|seconds| u64::from(seconds) * 1_000), now);
    runtime.service_shift_battery(media, now);
}

/// Two hours of riding in 30 s steps, falling two points three times.
fn drain(
    runtime: &mut Runtime,
    radio: &mut Radio,
    media: &mut impl ReadWrite,
    peer: Identity,
) -> u64 {
    let mut now = 0;
    let mut percent = 90;
    for _ in 0..3 {
        for _ in 0..81 {
            now += 30_000;
            observe(
                runtime,
                radio,
                media,
                peer,
                page(percent),
                now,
                Some(BASE_UTC),
            );
        }
        percent -= 2;
        now += 30_000;
        observe(
            runtime,
            radio,
            media,
            peer,
            page(percent),
            now,
            Some(BASE_UTC),
        );
    }
    now
}

fn loaded(media: &mut impl ReadWrite) -> kept::Watch {
    let mut watch = kept::Watch::new();
    if let Some(log) = kept::load(media).unwrap() {
        watch.restore(log);
    }
    watch
}

fn view_canvas(menu: &Menu) -> tornante_draw::canvas::Canvas<'_> {
    let mut view = menu.frame(&tornante_draw::C606);
    view.prepare();
    view.canvas().clone()
}

#[test]
fn a_di2_drain_gives_a_time_left_on_the_list_and_detail() {
    let mut media = tornante_domain::testing::formatted();
    let mut runtime = restored(&[di2(1)]);
    let mut radio = Radio::new();
    runtime.service_shift_battery(&mut media, 0);
    connect(&mut radio, di2(1), 0);
    let now = drain(&mut runtime, &mut radio, &mut media, di2(1));
    runtime.refresh_sensor_menu(&radio, now);
    let groupset = runtime.menu.groupset(di2(1)).expect("a groupset");
    assert_eq!(groupset.percent, Some(84));
    assert_eq!(groupset.gears, Some((Some(2), Some(7))));
    assert_eq!(groupset.minutes_left, Some(1_708));
    assert_eq!(groupset.seen, None);
    runtime.menu.open();
    let list = view_canvas(&runtime.menu);
    assert!(list.shows("84%"));
    assert!(list.shows("Live · 2-7") || (list.shows("Live") && list.shows(" · 2-7")));
    assert!(list.shows("28 h left"));
    drop(list);
    runtime.menu.input(press(Role::Act), now);
    let detail = view_canvas(&runtime.menu);
    assert!(detail.shows("28 h of riding left"));
    assert!(detail.shows("Gear"));
    assert!(detail.shows("2 - 7"));
}

#[test]
fn the_record_survives_a_restart_and_shows_its_date_out_of_range() {
    let mut media = tornante_domain::testing::formatted();
    {
        let mut runtime = restored(&[di2(1)]);
        runtime.preferences.options.zone = Zone::utc(0);
        let mut radio = Radio::new();
        runtime.service_shift_battery(&mut media, 0);
        connect(&mut radio, di2(1), 0);
        drain(&mut runtime, &mut radio, &mut media, di2(1));
    }
    // A second saved Di2 is the active one, so the first is out of range.
    let spare = di2(2);
    let mut restarted = restored(&[di2(1), spare]);
    restarted.preferences.options.zone = Zone::utc(0);
    let mut radio = Radio::new();
    restarted.service_shift_battery(&mut media, 0);
    restarted.refresh_sensor_menu(&radio, 0);
    let groupset = restarted.menu.groupset(di2(1)).expect("the kept groupset");
    assert_eq!(groupset.percent, Some(84));
    assert_eq!(groupset.minutes_left, Some(1_708));
    assert_eq!(groupset.seen, Some((3, "Dec")));
    assert_eq!(groupset.gears, None);
    restarted.open_sensors(&mut radio, 0);
    assert_eq!(
        restarted.menu.diagnostics().page,
        crate::screens::sensors::Page::Sensors
    );
    restarted.menu.open();
    let list = view_canvas(&restarted.menu);
    let time = list.find("28 h left").expect("time left on the row");
    assert_eq!(time.color, tornante_draw::theme::DARK.sub);
    assert!(list.shows("Not in range"));
    drop(list);
    restarted.menu.input(press(Role::Act), 0);
    let detail = view_canvas(&restarted.menu);
    assert!(detail.shows("28 h left, seen 3 Dec"));
}

#[test]
fn nothing_is_written_while_a_ride_records() {
    let mut media = tornante_domain::testing::formatted();
    let mut runtime = restored(&[di2(1)]);
    let mut journal = Journal::erased();
    let mut radio = Radio::new();
    for _ in 0..SECTORS {
        tick(&mut runtime, &mut journal, &mut radio, 0);
    }
    runtime.service_shift_battery(&mut media, 10_000);
    switch_to(&mut radio, di2(1), di2(1), 10_000);
    observe(
        &mut runtime,
        &mut radio,
        &mut media,
        di2(1),
        page(90),
        30_000,
        Some(BASE_UTC),
    );
    assert_eq!(loaded(&mut media).known(di2(1)).unwrap().percent, 90);

    runtime.navigation.go(To::Page(Page::Ride));
    runtime.input_received(press(Role::Act), 40_000, 40_000, &mut radio);
    let mut now = 40_000;
    while runtime.ride.internal().status() != tornante_domain::ride::log::Status::Recording {
        tick(&mut runtime, &mut journal, &mut radio, now);
        now += 50;
        assert!(now < 45_000, "the ride never started");
    }
    assert!(runtime.recorder_busy());
    radio.data(DI2, page(80), now);
    runtime.receive_ant(&mut radio, now);
    runtime.log_shift_battery(Some(u64::from(BASE_UTC) * 1_000), now);
    runtime.service_shift_battery(&mut media, now);
    assert_eq!(
        loaded(&mut media).known(di2(1)).unwrap().percent,
        90,
        "the file waits for the ride to end"
    );
}

#[test]
fn a_foreign_file_is_left_alone() {
    let mut media = tornante_domain::testing::formatted();
    tornante_domain::testing::put(&mut media, "shift.dat", b"VSHB\x02\x00");
    let mut runtime = restored(&[di2(1)]);
    let mut radio = Radio::new();
    runtime.service_shift_battery(&mut media, 0);
    connect(&mut radio, di2(1), 0);
    observe(
        &mut runtime,
        &mut radio,
        &mut media,
        di2(1),
        page(90),
        30_000,
        Some(BASE_UTC),
    );
    observe(
        &mut runtime,
        &mut radio,
        &mut media,
        di2(1),
        page(80),
        60_000,
        Some(BASE_UTC),
    );
    assert_eq!(kept::load(&mut media), Err(StoreError::Foreign));
}

#[test]
fn forgetting_removes_the_record_even_before_the_file_was_read() {
    let mut media = tornante_domain::testing::formatted();
    {
        let mut runtime = restored(&[di2(1)]);
        let mut radio = Radio::new();
        runtime.service_shift_battery(&mut media, 0);
        connect(&mut radio, di2(1), 0);
        observe(
            &mut runtime,
            &mut radio,
            &mut media,
            di2(1),
            page(90),
            30_000,
            Some(BASE_UTC),
        );
        assert!(loaded(&mut media).known(di2(1)).is_some());
    }
    let mut runtime = restored(&[di2(1)]);
    let mut radio = Radio::new();
    runtime.request_sensor(Action::Forget(di2(1)), &mut radio, 0);
    runtime.service_shift_battery(&mut media, 0);
    assert!(loaded(&mut media).known(di2(1)).is_none());

    // And once the file is already read.
    let mut runtime = restored(&[di2(1)]);
    let mut radio = Radio::new();
    runtime.service_shift_battery(&mut media, 0);
    connect(&mut radio, di2(1), 0);
    observe(
        &mut runtime,
        &mut radio,
        &mut media,
        di2(1),
        page(90),
        30_000,
        Some(BASE_UTC),
    );
    assert!(loaded(&mut media).known(di2(1)).is_some());
    runtime.request_sensor(Action::Forget(di2(1)), &mut radio, 60_000);
    runtime.service_shift_battery(&mut media, 60_000);
    assert!(loaded(&mut media).known(di2(1)).is_none());
}

#[test]
fn a_forgotten_di2s_last_report_makes_no_new_record() {
    let mut media = tornante_domain::testing::formatted();
    let mut runtime = restored(&[di2(1)]);
    let mut radio = Radio::new();
    runtime.service_shift_battery(&mut media, 0);
    connect(&mut radio, di2(1), 0);
    let report = page(90);
    observe(
        &mut runtime,
        &mut radio,
        &mut media,
        di2(1),
        report,
        30_000,
        None,
    );
    runtime.request_sensor(Action::Forget(di2(1)), &mut radio, 30_100);
    assert!(
        runtime.readings.di2_battery(30_200).is_some(),
        "still fresh"
    );
    runtime.log_shift_battery(None, 30_200);
    runtime.service_shift_battery(&mut media, 30_200);
    assert!(loaded(&mut media).known(di2(1)).is_none());
}

#[test]
fn an_ant_shifting_sensor_never_makes_a_record() {
    let mut media = tornante_domain::testing::formatted();
    let mut runtime = restored(&[ant_shifting()]);
    let mut radio = Radio::new();
    runtime.service_shift_battery(&mut media, 0);
    connect(&mut radio, ant_shifting(), 0);
    observe(
        &mut runtime,
        &mut radio,
        &mut media,
        ant_shifting(),
        [0x01, 0, 0xff, (1 << 5) | 2, (2 << 5) | 12, 0, 0, 0],
        30_000,
        Some(BASE_UTC),
    );
    assert!(runtime.shift_battery.known(ant_shifting()).is_none());
    assert!(runtime.readings.shifting(30_000).is_some());
    assert_eq!(kept::load(&mut media), Ok(None));
}

#[test]
fn two_saved_groupsets_keep_their_own_values() {
    let mut media = tornante_domain::testing::formatted();
    let (a, b) = (di2(1), di2(2));
    let mut runtime = restored(&[a, b]);
    runtime.preferences.options.zone = Zone::utc(0);
    runtime.preferences.sensors.used(a);
    let mut radio = Radio::new();
    runtime.service_shift_battery(&mut media, 0);
    connect(&mut radio, a, 0);
    observe(
        &mut runtime,
        &mut radio,
        &mut media,
        a,
        page(90),
        30_000,
        Some(BASE_UTC),
    );
    runtime.preferences.sensors.used(b);
    switch_to(&mut radio, a, b, 60_000);
    observe(
        &mut runtime,
        &mut radio,
        &mut media,
        b,
        page(60),
        90_000,
        Some(BASE_UTC),
    );
    let watch = loaded(&mut media);
    assert_eq!(watch.known(a).unwrap().percent, 90);
    assert_eq!(watch.known(b).unwrap().percent, 60);
    assert_eq!(runtime.shift_battery.known(a).unwrap().percent, 90);
    assert_eq!(runtime.shift_battery.known(b).unwrap().percent, 60);

    runtime.refresh_sensor_menu(&radio, 90_000);
    let first = runtime.menu.groupset(a).expect("the first groupset");
    let second = runtime.menu.groupset(b).expect("the second groupset");
    assert_eq!(first.percent, Some(90));
    assert_eq!(first.gears, None);
    assert_eq!(first.seen, Some((3, "Dec")));
    assert_eq!(second.percent, Some(60));
    assert_eq!(second.gears, Some((Some(2), Some(7))));
    assert_eq!(second.seen, None);
    assert!(!matches!(
        runtime.sensor_tiles(&radio, 90_000)[0].map(|s| s.connection),
        Some(Connection::Live)
    ));
}
