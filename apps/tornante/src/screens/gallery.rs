use super::format::{Goes, Shows};
use super::home::{Course, Home, Strip, Today};
use super::phone::Shown;
use super::power::Sheet;
use super::ride::laps::LapSheet;
use super::ride::{ClimbLent, Outlook, RidePage};
use super::sensors::{Connection, Glance, Groupset, Menu, Own, SETTLE_MS, Selected};
use super::workout::{Page, View};
use crate::clock::Local;
use crate::compose::builtin::{Laids, ScreenId};
use device_api::ant::{DISCOVERY_CAPACITY, Identity};
use device_api::input::Role;
use firmware_shell::input::Input;
use std::string::String;
use std::vec::Vec;
use tornante_domain::ride::climb::Summary;
use tornante_domain::ride::climb_ahead::{self, Forecast, Pinned};
use tornante_domain::ride::course::nav::{Distance, Glyph, Sign};
use tornante_domain::ride::laps::Laps;
use tornante_domain::ride::log::{Sample, Status};
use tornante_domain::ride::segment::{Finish, Leg, Terrain};
use tornante_domain::ride::totals::Totals;
use tornante_domain::sensors::ant::{
    Battery as SensorBattery, BatteryStatus, Product, device_type,
};
use tornante_domain::sensors::radar;
use tornante_domain::sensors::saved::SAVED_CAPACITY;
use tornante_domain::workout::fixtures::{FTP_TWENTY, VO2_MAX};
use tornante_domain::workout::player::Player;
use tornante_domain::workout::shape::Shape;
use tornante_draw::chrome::{Battery, Gps, Row, Toast, Tone};
use tornante_draw::panels::ALL;
use tornante_draw::theme::{Base, Palette, Style};
use tornante_draw::{Device, look};

type Fill = fn(&mut View<'static>);

const MORNING: Local = Local(9 * 3600 + 41 * 60);

const PAGES: &[(&str, &str, Fill)] = &[
    ("brand", "reveal", |v| {
        v.page = Page::Boot;
        v.reveal = tornante_draw::brand::DONE / 2;
    }),
    ("brand", "boot", |v| {
        v.page = Page::Boot;
        v.reveal = tornante_draw::brand::DONE;
    }),
    ("home", "no-sensors", |v| home(v)),
    ("home", "sensors-course", |v| {
        home(v);
        sensors_and_course(v);
    }),
    ("home-today", "sensors-course", |v| {
        home(v);
        sensors_and_course(v);
        planned(v);
    }),
    ("home-today", "alone", |v| {
        home(v);
        planned(v);
    }),
    ("home", "toast", |v| {
        home(v);
        v.toast = Some(Toast::new("RIDE SAVED", Tone::Good));
    }),
    ("home", "low-battery", |v| {
        home(v);
        v.battery = Some(Battery {
            percent: 12,
            charging: false,
            phase: 0,
        });
    }),
    ("sensors", "list-many", |v| {
        v.page = Page::Sensors;
        v.show_sensors(list_many());
    }),
    ("sensors", "list-di2-low", |v| {
        v.page = Page::Sensors;
        v.show_sensors(list_di2_low());
    }),
    ("sensors", "list-di2-not-in-range", |v| {
        v.page = Page::Sensors;
        v.show_sensors(list_di2_not_in_range());
    }),
    ("sensor-detail", "di2-healthy", |v| {
        v.page = Page::Sensors;
        v.show_sensors(di2_detail(Di2Case::Healthy));
    }),
    ("sensor-detail", "di2-low", |v| {
        v.page = Page::Sensors;
        v.show_sensors(di2_detail(Di2Case::Low));
    }),
    ("sensor-detail", "di2-learning", |v| {
        v.page = Page::Sensors;
        v.show_sensors(di2_detail(Di2Case::Learning));
    }),
    ("sensor-detail", "di2-not-in-range", |v| {
        v.page = Page::Sensors;
        v.show_sensors(di2_detail(Di2Case::NotInRange));
    }),
    ("sensor-detail", "power-meter", |v| {
        v.page = Page::Sensors;
        let meter = sensor(
            device_type::POWER,
            1234,
            Connection::Live,
            Some(SensorBattery {
                status: BatteryStatus::Good,
                millivolts: None,
                identifier: 0,
            }),
            Some(212),
        );
        v.show_sensors(detail(meter, None, false));
    }),
    ("sensor-detail", "sensor-unknown", |v| {
        v.page = Page::Sensors;
        let mut radar = sensor(device_type::RADAR, 42, Connection::Live, None, None);
        radar.product = Product {
            manufacturer: Some(263),
            model: None,
        };
        v.show_sensors(detail(radar, None, false));
    }),
    ("sensor-detail", "speed-sensor", |v| {
        v.page = Page::Sensors;
        let speed = sensor(
            device_type::SPEED,
            1234,
            Connection::Live,
            Some(SensorBattery {
                status: BatteryStatus::Good,
                millivolts: Some(2_900),
                identifier: 0,
            }),
            Some(8_333),
        );
        v.show_sensors(detail(speed, None, false));
    }),
    ("sensor-detail", "forget", |v| {
        v.page = Page::Sensors;
        let mut meter = sensor(
            device_type::POWER,
            5512,
            Connection::Live,
            Some(SensorBattery {
                status: BatteryStatus::Good,
                millivolts: None,
                identifier: 0,
            }),
            Some(212),
        );
        meter.product = Product {
            manufacturer: Some(263),
            model: None,
        };
        v.show_sensors(detail(meter, None, true));
    }),
    ("ride-main", "ready", |v| {
        ride(v, RidePage::Main, Status::Ready)
    }),
    ("ride-main", "free-ride", |v| {
        ride(v, RidePage::Main, Status::Recording);
    }),
    ("ride-main", "radar", |v| {
        ride(v, RidePage::Main, Status::Recording);
        v.radar_paired = true;
        for (slot, range_mm) in [48_000, 130_000].into_iter().enumerate() {
            v.graphics.radar.targets[slot] = Some(radar::Target {
                threat: radar::Threat::Approach,
                side: radar::Side::Behind,
                range_mm,
                closing_speed_cm_s: 900,
            });
        }
        v.graphics.radar.status = radar::Status::Ready;
    }),
    ("ride-main", "toast", |v| {
        ride(v, RidePage::Main, Status::Recording);
        v.toast = Some(Toast::new("LAP 2 10:04", Tone::Info));
    }),
    ("ride-main", "no-readings", |v| {
        ride(v, RidePage::Main, Status::Recording);
        v.sample = Default::default();
        v.power_3s = None;
        v.gps = Gps::Searching;
    }),
    ("ride-climb", "flat", |v| {
        ride(v, RidePage::Climb, Status::Recording);
        v.show_climb(ClimbLent::NONE);
    }),
    ("ride-climb", "climbing", |v| {
        ride(v, RidePage::Climb, Status::Recording);
        v.show_climb(ClimbLent {
            climbing: Some(Summary {
                start_mm: 1_000_000,
                start_altitude_dm: 6_000,
                gain_dm: 420,
                length_mm: 700_000,
                time_ms: 180_000,
                steepest_tenths: Some(81),
            }),
            ..ClimbLent::NONE
        });
    }),
    ("ride-climb", "course", |v| {
        course_climb(v, RidePage::Climb, 2_100);
    }),
    ("ride-climb", "course-turn", |v| {
        course_climb(v, RidePage::Climb, 2_100);
        v.nav = turn(120);
    }),
    ("ride-climb", "course-ahead", |v| {
        course_climb(v, RidePage::Climb, 0);
    }),
    ("ride-climb-map", "ahead", |v| {
        course_climb(v, RidePage::ClimbMap, 0);
    }),
    ("ride-climb-map", "on", |v| {
        course_climb(v, RidePage::ClimbMap, 2_100);
    }),
    ("ride-climb-map", "radar", |v| {
        course_climb(v, RidePage::ClimbMap, 2_100);
        v.radar_paired = true;
    }),
    ("ride-climb-map", "turn", |v| {
        course_climb(v, RidePage::ClimbMap, 2_100);
        v.nav = turn(60);
    }),
    ("ride-segment", "mountain-near", |v| {
        segment(
            v,
            Terrain::Mountain,
            Some(151),
            Leg::Before { start_mm: 180_000 },
        );
    }),
    ("ride-segment", "mountain-ahead", |v| {
        segment(v, Terrain::Mountain, Some(151), on(620, 78, 91));
    }),
    ("ride-segment", "mountain-behind", |v| {
        segment(v, Terrain::Mountain, Some(151), on(620, 104, 91));
    }),
    ("ride-segment", "mountain-no-best", |v| {
        segment(v, Terrain::Mountain, None, on(620, 104, 0));
    }),
    ("ride-segment", "mountain-best", |v| {
        segment(v, Terrain::Mountain, Some(151), finish(146_300, Some(151)));
    }),
    ("ride-segment", "mountain-radar", |v| {
        segment(v, Terrain::Mountain, Some(3_751), on(620, 1_704, 1_091));
        v.radar_paired = true;
    }),
    ("ride-segment", "flat-near", |v| {
        segment(
            v,
            Terrain::Flat,
            Some(151),
            Leg::Before { start_mm: 180_000 },
        );
    }),
    ("ride-segment", "flat-ahead", |v| {
        segment(v, Terrain::Flat, Some(151), on(620, 78, 91));
    }),
    ("ride-segment", "flat-behind", |v| {
        segment(v, Terrain::Flat, Some(151), on(620, 104, 91));
    }),
    ("ride-segment", "flat-no-best", |v| {
        segment(v, Terrain::Flat, None, on(620, 104, 0));
    }),
    ("ride-segment", "flat-best", |v| {
        segment(v, Terrain::Flat, Some(151), finish(146_300, Some(151)));
    }),
    ("ride-segment", "flat-radar", |v| {
        segment(v, Terrain::Flat, Some(3_751), on(620, 1_704, 1_091));
        v.radar_paired = true;
    }),
    ("ride-segment", "both-near", |v| {
        segment(
            v,
            Terrain::Both,
            Some(151),
            Leg::Before { start_mm: 180_000 },
        );
    }),
    ("ride-segment", "both-ahead", |v| {
        segment(v, Terrain::Both, Some(151), on(620, 78, 91));
    }),
    ("ride-segment", "both-behind", |v| {
        segment(v, Terrain::Both, Some(151), on(620, 104, 91));
    }),
    ("ride-segment", "both-no-best", |v| {
        segment(v, Terrain::Both, None, on(620, 104, 0));
    }),
    ("ride-segment", "both-best", |v| {
        segment(v, Terrain::Both, Some(151), finish(146_300, Some(151)));
    }),
    ("ride-segment", "both-radar", |v| {
        segment(v, Terrain::Both, Some(3_751), on(620, 1_704, 1_091));
        v.radar_paired = true;
    }),
    ("ride-segment", "slower", |v| {
        segment(v, Terrain::Mountain, Some(151), finish(163_000, Some(151)));
    }),
    ("ride-lap", "fourth", |v| laps(v)),
    ("ride-lap", "radar", |v| {
        laps(v);
        v.radar_paired = true;
    }),
    ("ride-main", "turn", |v| {
        ride(v, RidePage::Main, Status::Recording);
        v.nav = turn(120);
    }),
    ("ride-main", "off-course", |v| {
        ride(v, RidePage::Main, Status::Recording);
        v.nav = Sign::OffCourse {
            back: Distance::from_mm(180_000),
        };
    }),
    ("ride-main", "turn-around", |v| {
        ride(v, RidePage::Main, Status::Recording);
        v.nav = Sign::TurnAround;
    }),
    ("ride-main", "arrived", |v| {
        ride(v, RidePage::Main, Status::Recording);
        v.nav = Sign::Arrived;
    }),
    ("ride-main", "no-power-meter", |v| {
        ride(v, RidePage::Main, Status::Recording);
        v.power_3s = None;
        v.sample.power_watts = None;
        v.totals = leak(Totals::new());
    }),
    ("ride-workout", "ftp-twenty", |v| {
        ride(v, RidePage::Workout, Status::Recording);
        workout(v, Player::new(FTP_TWENTY));
    }),
    ("ride-workout", "interval", |v| {
        ride(v, RidePage::Workout, Status::Recording);
        workout(v, interval(240));
    }),
    ("ride-workout", "too-low", |v| {
        ride(v, RidePage::Workout, Status::Recording);
        v.radar_paired = true;
        workout(v, interval(190));
    }),
    ("ride-workout", "done", |v| {
        ride(v, RidePage::Workout, Status::Recording);
        let mut player = Player::new(FTP_TWENTY);
        while !player.done() {
            player.skip();
        }
        workout(v, player);
    }),
    ("ride-map", "no-track", |v| {
        ride(v, RidePage::Map, Status::Recording);
        v.show_map(None);
    }),
    ("ride-custom", "free-ride", |v| {
        ride(v, RidePage::Custom, Status::Recording)
    }),
    ("ride-custom2", "free-ride", |v| {
        ride(v, RidePage::Custom2, Status::Recording)
    }),
    ("ride-custom3", "free-ride", |v| {
        ride(v, RidePage::Custom3, Status::Recording)
    }),
    ("ride-custom4", "free-ride", |v| {
        ride(v, RidePage::Custom4, Status::Recording)
    }),
    ("ride-custom5", "free-ride", |v| {
        ride(v, RidePage::Custom5, Status::Recording)
    }),
    ("ride-custom6", "free-ride", |v| {
        ride(v, RidePage::Custom6, Status::Recording)
    }),
    ("paused", "free-ride", |v| {
        ride(v, RidePage::Main, Status::Paused);
        v.pause_screen = true;
        v.paused_secs = 95;
    }),
    ("paused", "auto", |v| {
        ride(v, RidePage::Main, Status::Paused);
        v.auto_paused = true;
        v.pause_screen = true;
    }),
    ("end-ride", "free-ride", |v| {
        ride(v, RidePage::Main, Status::Paused);
        v.page = Page::EndRide;
    }),
    ("ride-done", "no-power", |v| {
        done(v, &Default::default());
        v.totals = leak(Totals::new());
    }),
    ("ride-done", "zones", |v| {
        let time = tornante_domain::ride::zones::ZoneTime {
            power_ms: [18, 47, 29, 19, 7, 2, 1].map(|minutes| minutes * 60_000),
            ..Default::default()
        };
        done(v, &time);
    }),
    ("history", "rides", |v| {
        v.page = Page::History;
        let mut older = tornante_domain::ride::log::Summary::started(2);
        older.first_utc_ms = Some(20_778 * 86_400_000);
        older.distance_mm = Some(18_200_000);
        older.active_ms = 2_700_000;
        let mut newer = tornante_domain::ride::log::Summary::started(3);
        newer.first_utc_ms = Some(20_781 * 86_400_000);
        newer.distance_mm = Some(42_100_000);
        newer.active_ms = 3_720_000;
        let mut history = super::history::History::default();
        history.update(
            &[Some(older), Some(newer), None, None],
            crate::clock::Zone::utc(0),
        );
        v.show_history(leak(history));
    }),
    ("bikes", "profiles", |v| {
        v.page = Page::Bikes;
        let mut bikes = super::bikes::Bikes::default();
        bikes.clear(1);
        bikes.push(1, 2100, 2);
        bikes.push(2, 2136, 0);
        v.show_bikes(leak(bikes));
    }),
    ("battery", "discharging", |v| {
        v.page = Page::Battery;
        let watch = logged_watch();
        let mut battery = super::battery::Battery::default();
        battery.step(watch.log());
        battery.update(
            watch.log(),
            Some(84),
            Some(605),
            false,
            crate::clock::Zone::utc(0),
        );
        v.show_battery(leak(battery));
    }),
    ("battery", "charging", |v| {
        v.page = Page::Battery;
        let watch = logged_watch();
        let mut battery = super::battery::Battery::default();
        battery.update(
            watch.log(),
            Some(50),
            None,
            true,
            crate::clock::Zone::utc(0),
        );
        v.show_battery(leak(battery));
    }),
    ("battery", "low", |v| {
        v.page = Page::Battery;
        let watch = logged_watch();
        let mut battery = super::battery::Battery::default();
        battery.update(
            watch.log(),
            Some(12),
            None,
            false,
            crate::clock::Zone::utc(0),
        );
        v.show_battery(leak(battery));
    }),
    ("battery", "unknown", |v| {
        v.page = Page::Battery;
        let watch = tornante_domain::kept::battery_log::Watch::new();
        let mut battery = super::battery::Battery::default();
        battery.update(watch.log(), None, None, false, crate::clock::Zone::utc(0));
        v.show_battery(leak(battery));
    }),
    ("setup", "pages", |v| {
        use super::setup::{Note, Row, Setup, Title};
        let row = |name, note, focused| {
            Some(Row {
                name,
                note,
                focused,
            })
        };
        setup(
            v,
            Setup {
                title: Title::Pages,
                place: (0, 0),
                rows: [
                    row("Ride", Note::Fields(5), true),
                    row("Climb", Note::On, false),
                    row("Climb map", Note::On, false),
                    row("Lap", Note::Off, false),
                    row("Map", Note::On, false),
                    row("Workout", Note::Auto, false),
                ],
                ..Setup::EMPTY
            },
        );
    }),
    ("setup", "display", |v| {
        use super::setup::{Note, Row, Setup, Title};
        let row = |name, note, focused| {
            Some(Row {
                name,
                note,
                focused,
            })
        };
        setup(
            v,
            Setup {
                title: Title::Display,
                rows: [
                    row("Theme", Note::Word("Auto red"), true),
                    row("Backlight", Note::Word("Auto"), false),
                    row("High contrast", Note::Off, false),
                    row("Colors", Note::Word("Blue-yellow"), false),
                    row("Glance strip", Note::On, false),
                    None,
                ],
                ..Setup::EMPTY
            },
        );
    }),
    ("setup", "large", |v| {
        use super::setup::{Note, Row, Setup, Title};
        let row = |name, note, focused| {
            Some(Row {
                name,
                note,
                focused,
            })
        };
        setup(
            v,
            Setup {
                title: Title::Controls,
                rows: [
                    row("Large targets", Note::On, false),
                    row("Hold to confirm", Note::On, true),
                    row("Buttons only", Note::Off, false),
                    None,
                    None,
                    None,
                ],
                large: true,
                ..Setup::EMPTY
            },
        );
    }),
    ("routes", "choose", |v| routes(v, false)),
    ("routes", "large", |v| routes(v, true)),
    ("setup", "ride", |v| {
        use super::setup::{Setup, Title};
        v.power_meter = true;
        setup(
            v,
            Setup {
                title: Title::Ride,
                place: (2, 5),
                ..Setup::EMPTY
            },
        );
        v.compose_focus(1);
    }),
    ("setup", "field", |v| {
        use super::setup::{CHOICES, Note, Row, Setup, Title};
        let row = |index: usize| {
            Some(Row {
                name: CHOICES[index].name,
                note: if index == 0 { Note::Chosen } else { Note::None },
                focused: index == 1,
            })
        };
        setup(
            v,
            Setup {
                title: Title::Field(2),
                place: (0, 0),
                rows: core::array::from_fn(row),
                ..Setup::EMPTY
            },
        );
    }),
    ("lose-rides", "unsaved", |v| {
        v.page = Page::LoseRides;
        v.unsaved = 3;
    }),
    ("format", "wait", |v| v.page = Page::Format),
    ("phone", "window", |v| phone(v, Shown::Window)),
    ("phone", "foreign", |v| phone(v, Shown::Foreign)),
    ("phone", "digits", |v| phone(v, Shown::Digits(482_913))),
    ("phone", "paired-tick", |v| phone(v, Shown::Tick)),
    ("phone", "paired", |v| {
        phone(v, Shown::Paired { connected: false });
    }),
    ("phone", "connected", |v| {
        phone(v, Shown::Paired { connected: true });
    }),
    ("phone", "forget", |v| phone(v, Shown::Forget)),
];

const GOES: &[(&str, Goes)] = &[
    ("rides-and-settings", Goes::RidesAndSettings),
    ("whole-card", Goes::WholeCard),
    ("card-rides", Goes::CardRides),
    ("card-files", Goes::CardFiles),
    ("traces", Goes::Traces),
    ("ride-log", Goes::RideLog),
    ("foreign-settings", Goes::Settings),
    ("rides-and-more", Goes::RidesAndMore),
];

const SHEETS: &[(&str, Sheet)] = &[
    ("turn-off", Sheet::Confirm { unsaved: 0 }),
    ("sync-first", Sheet::Confirm { unsaved: 2 }),
    ("auto-off", Sheet::Warning { seconds: 30 }),
    ("turning-off", Sheet::TurningOff { progress: 500 }),
    (
        "charging",
        Sheet::Charging {
            battery: Battery {
                percent: 64,
                charging: true,
                phase: 1,
            },
            known: true,
        },
    ),
];

fn sensor(
    kind: u8,
    number: u16,
    connection: Connection,
    battery: Option<SensorBattery>,
    reading: Option<i32>,
) -> Selected {
    Selected {
        identity: Identity {
            device_type: kind,
            device_number: number,
            transmission_type: 1,
        },
        connection,
        battery,
        product: Product::default(),
        reading,
    }
}

fn menu_of(
    tiles: &[Selected],
    groupset: Option<(Identity, Groupset)>,
    own: Own,
    detail: bool,
    forget: bool,
) -> &'static Menu {
    let mut slots = [None; SAVED_CAPACITY];
    for (slot, &tile) in slots.iter_mut().zip(tiles) {
        *slot = Some(tile);
    }
    let mut menu = Menu::new();
    menu.refresh([None; DISCOVERY_CAPACITY], slots, false);
    menu.open();
    menu.set_groupset(groupset.as_slice());
    menu.set_own(own);
    if detail {
        let press = |role| Input::Press { role, code: 1 };
        let now = 20_000;
        menu.input(press(Role::Act), now);
        if forget {
            menu.input(press(Role::Move), now + SETTLE_MS);
        }
    }
    leak(menu)
}

fn detail(sensor: Selected, groupset: Option<Groupset>, forget: bool) -> &'static Menu {
    menu_of(
        &[sensor],
        groupset.map(|g| (sensor.identity, g)),
        Own::default(),
        true,
        forget,
    )
}

enum Di2Case {
    Healthy,
    Low,
    Learning,
    NotInRange,
}

fn di2_detail(case: Di2Case) -> &'static Menu {
    let connection = match case {
        Di2Case::NotInRange => Connection::NotInRange,
        _ => Connection::Live,
    };
    let di2 = sensor(device_type::SHIFTING_DI2, 1234, connection, None, None);
    let groupset = match case {
        Di2Case::Healthy => Groupset {
            percent: Some(84),
            minutes_left: Some(42 * 60),
            seen: None,
            gears: Some((Some(2), Some(7))),
        },
        Di2Case::Low => Groupset {
            percent: Some(12),
            minutes_left: Some(45),
            seen: None,
            gears: Some((Some(1), Some(3))),
        },
        Di2Case::Learning => Groupset {
            percent: Some(84),
            minutes_left: None,
            seen: None,
            gears: Some((Some(2), Some(7))),
        },
        Di2Case::NotInRange => Groupset {
            percent: Some(84),
            minutes_left: Some(42 * 60),
            seen: Some((3, "Dec")),
            gears: None,
        },
    };
    detail(di2, Some(groupset), false)
}

fn list_many() -> &'static Menu {
    let di2 = sensor(
        device_type::SHIFTING_DI2,
        1234,
        Connection::Live,
        None,
        None,
    );
    let meter = sensor(
        device_type::POWER,
        1234,
        Connection::Live,
        Some(SensorBattery {
            status: BatteryStatus::Good,
            millivolts: None,
            identifier: 0,
        }),
        Some(212),
    );
    let heart = sensor(
        device_type::HEART_RATE,
        1234,
        Connection::Live,
        Some(SensorBattery {
            status: BatteryStatus::Low,
            millivolts: Some(2_450),
            identifier: 0,
        }),
        Some(142),
    );
    let speed = sensor(device_type::SPEED, 1234, Connection::NotInRange, None, None);
    let groupset = Groupset {
        percent: Some(84),
        minutes_left: Some(42 * 60),
        seen: None,
        gears: Some((Some(2), Some(7))),
    };
    let own = Own {
        percent: Some(72),
        charging: false,
        minutes_left: Some(9 * 60 + 10),
    };
    menu_of(
        &[di2, meter, heart, speed],
        Some((di2.identity, groupset)),
        own,
        false,
        false,
    )
}

fn list_di2_low() -> &'static Menu {
    let di2 = sensor(
        device_type::SHIFTING_DI2,
        1234,
        Connection::Live,
        None,
        None,
    );
    let groupset = Groupset {
        percent: Some(12),
        minutes_left: Some(45),
        seen: None,
        gears: Some((Some(1), Some(3))),
    };
    let own = Own {
        percent: Some(72),
        charging: false,
        minutes_left: Some(9 * 60 + 10),
    };
    menu_of(&[di2], Some((di2.identity, groupset)), own, false, false)
}

fn list_di2_not_in_range() -> &'static Menu {
    let di2 = sensor(
        device_type::SHIFTING_DI2,
        1234,
        Connection::NotInRange,
        None,
        None,
    );
    let groupset = Groupset {
        percent: Some(84),
        minutes_left: Some(42 * 60),
        seen: Some((3, "Dec")),
        gears: None,
    };
    menu_of(
        &[di2],
        Some((di2.identity, groupset)),
        Own::default(),
        false,
        false,
    )
}

fn logged_watch() -> tornante_domain::kept::battery_log::Watch {
    let mut watch = tornante_domain::kept::battery_log::Watch::new();
    let mut now = 0;
    for (from, to, minutes) in [(90u8, 50u8, 9u64), (50, 90, 2)].repeat(3) {
        for step in 0..=from.abs_diff(to) {
            let charging = to > from;
            watch.observe(
                tornante_domain::kept::battery_log::Report {
                    percent: if charging { from + step } else { from - step },
                    millivolts: 3_900,
                    charging,
                    utc_s: Some(20_781 * 86_400),
                },
                now,
            );
            now += minutes * 60_000;
        }
    }
    watch
}

fn leak<T>(value: T) -> &'static T {
    std::boxed::Box::leak(std::boxed::Box::new(value))
}

fn totals_with(fill: impl FnOnce(&mut Totals)) -> &'static Totals {
    leak({
        let mut totals = Totals::new();
        fill(&mut totals);
        totals
    })
}

fn home(view: &mut View<'static>) {
    view.page = Page::Home;
    view.set_home(Home {
        local: Some(MORNING),
        clock24: false,
        sensors: heapless::Vec::new(),
        today: None,
        strip: Strip::default(),
        course: None,
        routes: true,
    });
}

fn sensors_and_course(view: &mut View<'static>) {
    let home = view.home_mut();
    for (kind, live) in [
        (device_type::HEART_RATE, true),
        (device_type::POWER, true),
        (device_type::SHIFTING_DI2, false),
    ] {
        let _ = home.sensors.push(Glance::ble(kind, live, None));
    }
    let mut name = tornante_draw::text::Text::new();
    let _ = name.push_str("LAKE LOOP");
    home.course = Some(Course {
        name,
        length_m: 62_300,
    });
    view.gps = Gps::Fixed;
}

fn planned(view: &mut View<'static>) {
    view.home_mut().today = Some(Today {
        name: VO2_MAX.name,
        planned_secs: VO2_MAX.planned_secs(),
    });
    view.compose_main();
    let card = view
        .composed()
        .and_then(|laid| laid.box_of(crate::compose::registry::TODAY))
        .expect("today's card");
    let rect = crate::compose::tiles::home::strip(card, &view.device.scaled);
    view.home_mut().strip = Strip::lay(Shape::of(&VO2_MAX).pieces(), rect);
}

fn ride(view: &mut View<'static>, page: RidePage, state: Status) {
    view.page = Page::Ride;
    view.ride_page = page;
    view.state = state;
    view.active_secs = 47 * 60 + 12;
    view.gps = Gps::Fixed;
    view.power_3s = Some(232);
    view.sample.speed_mm_s = Some(8_333);
    view.sample.power_watts = Some(232);
    view.sample.heart_bpm = Some(142);
    view.sample.cadence_tenths = Some(880);
    view.sample.gradient_tenths = Some(32);
    let average = Sample {
        power_watts: Some(198),
        speed_mm_s: Some(7_800),
        ..view.sample
    };
    view.totals = totals_with(|totals| totals.add(1000, 42_600_000, &average, Some(95_000)));
}

fn turn(metres: u32) -> Sign {
    Sign::Turn {
        glyph: Glyph::Right,
        distance: Distance::from_mm(metres * 1000),
    }
}

/// Four hundred metres before a climb of 3.5 km, then `on` metres further.
fn course_climb(view: &mut View<'static>, page: RidePage, on: u64) {
    ride(view, page, Status::Recording);
    view.sample.gradient_tenths = Some(if on > 0 { 84 } else { 6 });
    let hill = |m: f64| {
        let up = (m - 400.0).clamp(0.0, 3_500.0);
        up * 0.07 + (up - 1_600.0).clamp(0.0, 500.0) * 0.05 - (up - 3_000.0).max(0.0) * 0.03
    };
    let mut forecast = Forecast::NONE;
    forecast.map = true;
    forecast.update(&tornante_domain::testing::ahead(1, 4, hill));
    let mut pinned: Option<Pinned> = None;
    climb_ahead::follow(&mut pinned, Some(&forecast), 20_000_000);
    let sample = view.sample;
    view.totals = totals_with(|totals| {
        totals.add(1000, 20_000_000 + on * 1000, &sample, Some(95_000));
    });
    view.show_climb(ClimbLent {
        pinned: leak(pinned).as_ref(),
        outlook: Outlook {
            next_grade_tenths: Some(96),
            climb_rate_m_h: Some(860),
        },
        ..ClimbLent::NONE
    });
}

/// `metres` along a segment after `time_s`; its best ride took `best_s`
/// to there.
fn on(metres: u32, time_s: u32, best_s: i32) -> Leg {
    let best = best_s > 0;
    Leg::On {
        time_s,
        along_mm: metres * 1000,
        ahead_s: best.then(|| best_s - time_s as i32),
        best_mm: best.then(|| (metres * 1000 / best_s as u32) * time_s),
    }
}

const fn finish(time_ms: u32, before_s: Option<u32>) -> Leg {
    Leg::After(Finish { time_ms, before_s })
}

fn segment(view: &mut View<'static>, terrain: Terrain, best_s: Option<u32>, leg: Leg) {
    ride(view, RidePage::Segment, Status::Recording);
    let segment = super::ride::a_segment_on(terrain, best_s);
    view.show_segment(super::ride::Race { segment, leg });
}

fn workout(v: &mut View<'static>, player: Player) {
    let player = leak(player);
    v.training = Some(leak(super::ride::Training::of(player, &v.profile)));
    v.compose_main();
    let laid = v.composed().expect("the workout page has a tree");
    let rect = crate::compose::kit::chart::plotted(
        laid.box_of(crate::compose::registry::CHART)
            .expect("a chart"),
        &v.device.scaled,
    );
    let theme = crate::compose::data::Data::theme(&*v);
    v.show_workout(super::ride::workout_chart(player, &v.profile, rect, theme));
}

/// Forty seconds into the third of a block's intervals, at `watts`.
fn interval(watts: u16) -> Player {
    let mut player = Player::new(VO2_MAX);
    for _ in 0..5 {
        player.skip();
    }
    let sample = Sample {
        power_watts: Some(watts),
        ..Sample::default()
    };
    for _ in 0..40 {
        player.add(1000, 8000, &sample, &Default::default());
    }
    player
}

fn laps(view: &mut View<'static>) {
    ride(view, RidePage::Lap, Status::Recording);
    let mut laps = Laps::new();
    let rows = [
        (680, 205, 147),
        (631, 222, 154),
        (604, 231, 158),
        (372, 236, 161),
    ];
    for (at, (secs, watts, bpm)) in rows.into_iter().enumerate() {
        if at > 0 {
            laps.lap(10_000 * at as u64);
        }
        let sample = Sample {
            power_watts: Some(watts),
            heart_bpm: Some(bpm),
            ..Sample::default()
        };
        laps.add_every(secs * 1000, secs * 9_140, &sample, 0, None);
    }
    view.show_laps(leak(LapSheet::of(&laps)));
}

fn done(v: &mut View<'static>, time: &tornante_domain::ride::zones::ZoneTime) {
    ride(v, RidePage::Main, Status::Saved);
    v.page = Page::Done;
    v.compose_main();
    let mut done = super::done::Done::new(&[], time);
    done.keep(super::done::Kept::Saved);
    let laid = v.composed().expect("Ride done has a tree");
    let rect = laid
        .box_of(crate::compose::registry::PICTURE)
        .expect("a picture");
    done.place(rect, &[], &v.device.scaled);
    v.show_done(leak(done));
}

/// The routes to choose from, the loaded one focused.
fn routes(view: &mut View<'static>, large: bool) {
    use super::setup::{Note, Route, Row, Setup, Title};
    use tornante_domain::ride::course::outline::Outline;
    let row = |note, focused| {
        Some(Row {
            name: "No route",
            note,
            focused,
        })
    };
    setup(
        view,
        Setup {
            title: Title::Route,
            rows: [
                row(Note::None, false),
                row(Note::Route(0), false),
                row(Note::Route(1), true),
                row(Note::Route(2), false),
                None,
                None,
            ],
            large,
            routes: [
                Some(Route::new(
                    "LAKE LOOP",
                    42_300,
                    310,
                    false,
                    Outline::new(&[
                        (40, 60),
                        (180, 30),
                        (245, 110),
                        (220, 210),
                        (90, 235),
                        (20, 160),
                        (40, 60),
                    ]),
                )),
                Some(Route::new(
                    "GRUNEWALD - HAVELCHAUSSEE",
                    61_800,
                    640,
                    true,
                    Outline::new(&[
                        (20, 220),
                        (70, 120),
                        (120, 160),
                        (160, 40),
                        (210, 90),
                        (245, 30),
                    ]),
                )),
                Some(Route::new(
                    "COFFEE",
                    8_400,
                    0,
                    false,
                    Outline::new(&[(60, 200), (120, 80), (210, 100), (160, 220)]),
                )),
                None,
                None,
            ],
            ..Setup::EMPTY
        },
    );
}

fn setup(view: &mut View<'static>, setup: super::setup::Setup) {
    view.page = Page::Setup;
    view.show_setup(leak(setup));
}

fn phone(view: &mut View<'static>, shown: Shown) {
    view.page = Page::Phone;
    view.show_phone(shown);
}

fn fresh(device: &'static Device, style: Style) -> View<'static> {
    let mut view = View::new(Page::Home, 0, Some(MORNING));
    view.device = device;
    view.style = style;
    view.battery = Some(Battery {
        percent: 64,
        charging: false,
        phase: 0,
    });
    view
}

struct Painted {
    width: usize,
    height: usize,
    below_bar: usize,
    pixels: Vec<u16>,
}

impl Painted {
    fn blank(device: &'static Device) -> Self {
        let panel = device.scaled.panel;
        Self {
            width: panel.width,
            height: panel.height,
            below_bar: tornante_draw::chrome::status_bar(&device.scaled).bottom,
            pixels: std::vec![0; panel.width * panel.height],
        }
    }

    fn rows(&mut self) -> impl Iterator<Item = (usize, &mut [u16])> {
        self.pixels.chunks_mut(self.width).enumerate()
    }
}

struct Cell {
    id: ScreenId,
    screen: &'static str,
    variant: String,
    painted: Painted,
}

fn paint_view(mut view: View<'static>) -> (ScreenId, Painted) {
    if view.composed().is_none() {
        view.compose_main();
    }
    let id = view.screen_id();
    assert!(view.composed().is_some(), "{id:?} has no tree");
    let mut painted = Painted::blank(view.device);
    let scene = view.prepare();
    scene.check_layout();
    for (y, row) in painted.rows() {
        firmware_shell::shell::Picture::paint(&scene, &mut Row::new(y, row));
    }
    (id, painted)
}

fn paint_sheet(device: &'static Device, style: Style, sheet: Sheet) -> (ScreenId, Painted) {
    let built_in = crate::compose::Screens::EMPTY;
    let mut laids = Laids::new(device, Default::default(), &built_in);
    laids.show(sheet.screen(), device, &built_in);
    let laid = laids
        .get(sheet.screen())
        .expect("the sheet's screen has a tree");
    let (canvas, cues) = (sheet.canvas(laid), Sheet::cues(laid));
    Sheet::check_layout(&canvas, device);
    let mut painted = Painted::blank(device);
    for (y, row) in painted.rows() {
        let mut row = Row::new(y, row);
        Sheet::paint(&canvas, &cues, device, &mut row.looked(look::look(style)));
    }
    (sheet.screen(), painted)
}

fn cells() -> Vec<Cell> {
    let mut cells = Vec::new();
    for &device in &ALL {
        // Every panel in day and night, and the C606 in every style.
        let c606 = device.scaled == tornante_draw::C606.scaled;
        let styles = Style::ALL
            .into_iter()
            .filter(|style| c606 || [Style::NIGHT, Style::DAY].contains(style));
        for style in styles {
            let look = &look_name(style);
            let mut push = |screen, variant: &str, (id, painted)| {
                cells.push(Cell {
                    id,
                    screen,
                    variant: std::format!("{variant}{look}"),
                    painted,
                });
            };
            for &(screen, variant, fill) in PAGES {
                let mut view = fresh(device, style);
                fill(&mut view);
                push(screen, variant, paint_view(view));
                if STRIPPED.contains(&screen) {
                    let mut view = fresh(device, style);
                    fill(&mut view);
                    view.compose_glance();
                    push(screen, &std::format!("{variant}-glance"), paint_view(view));
                }
            }
            for &(variant, goes) in GOES {
                let mut view = fresh(device, style);
                view.page = Page::Format;
                view.format = Shows::Question(goes);
                push("format", variant, paint_view(view));
            }
            for &(variant, sheet) in SHEETS {
                push("power", variant, paint_sheet(device, style, sheet));
            }
        }
    }
    cells
}

/// The ride pages a glance strip fits under; the map and the workout chart
/// are filled by the app for the boxes their pages have.
const STRIPPED: [&str; 5] = [
    "ride-main",
    "ride-climb",
    "ride-climb-map",
    "ride-segment",
    "ride-lap",
];

fn look_name(style: Style) -> String {
    let base = match style.base() {
        Base::Night => "",
        Base::Day => "-light",
        Base::Red => "-red",
    };
    let palette = match style.palette() {
        Palette::Standard => "",
        Palette::RedGreen => "-red-green",
        Palette::BlueYellow => "-blue-yellow",
    };
    let contrast = if style.contrast() { "-contrast" } else { "" };
    std::format!("{base}{contrast}{palette}")
}

fn hash(pixels: &[u16]) -> u64 {
    pixels.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &pixel| {
        (hash ^ u64::from(pixel)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[test]
fn every_screen_paints_in_each_variant_on_each_panel_and_look() {
    let started = std::time::Instant::now();
    let cells = cells();
    let elapsed = started.elapsed();
    let drawn = |id: &ScreenId| cells.iter().any(|cell| cell.id == *id);
    let undrawn = |id: &ScreenId| UNDRAWN.iter().any(|(undrawn, _)| undrawn == id);
    let missing: Vec<_> = (ScreenId::ALL.iter())
        .filter(|id| !drawn(id) && !undrawn(id))
        .collect();
    assert!(missing.is_empty(), "no gallery cell draws {missing:?}");
    let drawn_now: Vec<_> = UNDRAWN.iter().filter(|(id, _)| drawn(id)).collect();
    assert!(
        drawn_now.is_empty(),
        "{drawn_now:?} are drawn: strike them from UNDRAWN"
    );
    for cell in &cells {
        let Painted {
            width,
            height,
            below_bar,
            pixels,
        } = &cell.painted;
        let body = &pixels[below_bar * width..];
        assert!(
            body.iter().any(|&pixel| pixel != body[0]),
            "{}/{}@{width}x{height} is one flat colour below the status bar",
            cell.screen,
            cell.variant,
        );
    }
    std::println!("{} cells in {elapsed:?}", cells.len());
    if let Some(dir) = std::env::var_os("SCREENS_OUT") {
        write(std::path::Path::new(&dir), &cells);
    }
}

const UNDRAWN: &[(ScreenId, &str)] = &[
    (
        ScreenId::SensorsNearby,
        "needs sensors the menu found nearby",
    ),
    (ScreenId::ControlSheet, "needs the pulled sheet's facts"),
];

fn write(dir: &std::path::Path, cells: &[Cell]) {
    let mut index = String::new();
    for cell in cells {
        let painted = &cell.painted;
        let name = std::format!("{}@{}x{}", cell.variant, painted.width, painted.height);
        let folder = dir.join(cell.screen);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(std::format!("{name}.png")), png(painted)).unwrap();
        index += &std::format!("{}/{name}\t{:016x}\n", cell.screen, hash(&painted.pixels));
    }
    std::fs::write(dir.join("index.tsv"), index).unwrap();
}

fn png(cell: &Painted) -> Vec<u8> {
    let mut raw = Vec::with_capacity(cell.height * (1 + cell.width * 3));
    for row in cell.pixels.chunks(cell.width) {
        raw.push(0);
        for &pixel in row {
            let (r, g, b) = (pixel >> 11, (pixel >> 5) & 0x3f, pixel & 0x1f);
            raw.extend([
                (r << 3 | r >> 2) as u8,
                (g << 2 | g >> 4) as u8,
                (b << 3 | b >> 2) as u8,
            ]);
        }
    }
    let zlib = stored_zlib(&raw);
    let mut header = Vec::new();
    header.extend((cell.width as u32).to_be_bytes());
    header.extend((cell.height as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut out = std::vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    for (kind, data) in [(b"IHDR", header), (b"IDAT", zlib), (b"IEND", Vec::new())] {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(&data);
        out.extend(crc32(&out[start..]).to_be_bytes());
    }
    out
}

fn stored_zlib(raw: &[u8]) -> Vec<u8> {
    let mut zlib = std::vec![0x78, 0x01];
    let blocks = raw.chunks(0xffff);
    let count = blocks.len();
    for (i, block) in blocks.enumerate() {
        let len = block.len() as u16;
        zlib.push(u8::from(i + 1 == count));
        zlib.extend(len.to_le_bytes());
        zlib.extend((!len).to_le_bytes());
        zlib.extend(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in raw {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend((b << 16 | a).to_be_bytes());
    zlib
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg())
        })
    })
}
