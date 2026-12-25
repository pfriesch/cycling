//! Tornante application lifecycle and owned runtime state.
//! Recording advances independently of presentation and terminal requests.
use crate::screens::sensors::Menu;
use device_api::{
    ant::Ant, ble_transport::Ble, input::InputObservation, positioning::Positioning,
    sensors::Snapshot,
};
use tornante_domain::sensors::{ble::Client, ble_profile::Profile};

mod battery_log;
mod bell;
mod bikes;
mod calibration;
mod climb_page;
mod shift_battery;
pub use course::{Crumb, MapFrame, MapWork, RideTrack, TRACK_CRUMBS, Timed};
pub use tornante_domain::ride::course::heights::Heights as CourseHeights;
pub use tornante_domain::ride::course::stored::Finder as CourseFinder;
pub use tornante_domain::ride::course::turns::{TURNS as COURSE_TURNS, Turn};
pub use tornante_domain::ride::course::{Course, POINTS as COURSE_POINTS};
mod coach;
mod commands;
mod course;
mod cues;
mod done;
mod format;
mod hood;
mod input;
pub(crate) mod intent;
#[cfg(any(test, feature = "invariants"))]
mod invariants;
mod lookahead;
mod looks;
mod mark;
mod mode;
mod motion;
mod navigation;
pub use bell::Bell;
mod find;
mod guide;
mod option;
mod overrides;
pub use overrides::Overrides;
mod pace;
mod pass;
pub use lookahead::{MAP_ARENA_BYTES, TERRAIN_ARENA_BYTES, Terrain};
pub use pace::{STANDBY_DARK_PASS_MS, WAKING_ANT_TYPE};
pub use pass::{Handles, Point, pass};
pub use terrain::MapCache;
pub use terrain::route::Work as PlanWork;
mod power;
mod preferences;
pub use preferences::{
    Record as PreferencesRecord, Stored as StoredPreferences, Temperature, Units,
    decode as decode_preferences, encode as encode_preferences,
};
mod presentation;
mod readings;
mod recording;
mod ride_control;
mod routes;
mod seen;
mod segments;
pub use tornante_domain::ride::segment::Segments;
mod sensing;
mod setup;
mod sheet;
mod storage;
mod sync;
pub use input::HOLD_GAP_MS;
pub use seen::Seen;
pub use storage::{Health, StorageHealth, Store};
pub use tornante_domain::ride::current::Journals;
mod composition;
mod phone;
mod sensor_links;
mod shake;
mod shift_counts;
#[cfg(test)]
mod tests;
mod timing;
mod training;
mod trip;
mod view;
mod wind;
pub use phone::{
    Closed as PhoneClosed, Mode as PhoneMode, Status as PhoneStatus, Work as PhoneWork,
};

#[cfg(any(test, feature = "invariants"))]
pub use intent::IDLE_RECORD as INTENT_IDLE_RECORD;
#[cfg(any(test, feature = "invariants"))]
pub use invariants::Broken;

pub use power::{
    AUTO_OFF_MS, AUTO_OFF_WARNING_MS, AutoOff, FAREWELL_MS, Idle, STANDBY_LIT_MS, auto_off,
};

/// Observations recorded with each ride sample, beyond the radios Tornante drives.
pub struct Observations<'a, P, I> {
    pub position: &'a P,
    pub network_time: firmware_services::network_time::Snapshot,
    /// Battery level source.
    pub input: &'a I,
    /// Companion sensors, including barometric pressure.
    pub physical: Snapshot,
    /// How bright it is around the device.
    pub light: device_api::observation::Observation<device_api::sensors::Light>,
    /// The onboard sensors the device has fitted. Without a barometer,
    /// pressure is never read, so there is no grade.
    pub fitted: device_api::sensors::SensorSet,
}

pub struct Runtime {
    product: tornante_domain::Product,
    navigation: navigation::Navigation,
    climb_pages: climb_page::ClimbPages,
    phone: phone::Phone,
    display: presentation::Display,
    startup: Option<device_api::sensors::Startup>,
    menu: Menu,
    discovery: sensor_links::Discovery,
    links: sensor_links::Links,
    /// The power meter zeroing in progress; live state, never stored.
    calibration: calibration::Phase,
    /// When a Di2 was last asked for its gear counts.
    di2_asked_ms: Option<u64>,
    /// The power meter `calibration` answers for.
    calibrated: Option<device_api::ant::Identity>,
    readings: readings::Readings,
    sensing: sensing::Sensing,
    sensors: Client,
    ride: tornante_domain::ride::current::Ride,
    sync: sync::Sync,
    notices: ride_control::Notices,
    preferences: preferences::Preferences,
    format: format::Format,
    card_probe: Option<storage::StorageHealth>,
    power: power::Power,
    timing: timing::Timing,
    training: training::Training,
    cues: cues::Cues,
    marks: mark::Marks,
    find: find::Find,
    guide: guide::Guide,
    /// The look-ahead's state lives in the block composition gives it.
    lookahead: Option<&'static mut lookahead::Terrain>,
    /// Where the current ride started, for offline back-to-start.
    ride_start_e7: Option<(i32, i32)>,
    /// The rider asked to route back to the start.
    back_to_start: bool,
    /// Touch and buttons are ignored until BACK is held.
    screen_locked: bool,
    /// Saved places and POIs loaded from FILES.
    places: tornante_domain::kept::places::Places,
    places_loaded: bool,
    /// A PLACE press is waiting for the saved-place file to load.
    place_load_requested: bool,
    place_cursor: usize,
    /// A saved-place destination waiting for the next course pass.
    place_target: Option<(i32, i32)>,
    /// Climb planning files loaded from FILES.
    climbs: tornante_domain::kept::climbs::Climbs,
    climbs_loaded: bool,
    climbs_load_requested: bool,
    climb_cursor: usize,
    motion: motion::Motion,
    shown: presentation::Shown,
    /// What Ride done shows, from the finish until the next one.
    done: crate::screens::done::Done,
    /// The last rides the journal keeps, for the history page.
    history: crate::screens::history::History,
    /// The bike profiles and whether the file in FILES was read yet.
    bikes: bikes::Bikes,
    bikes_read: bool,
    bikes_retry_at: u64,
    bikes_dirty: bool,
    bike_view: crate::screens::bikes::Bikes,
    battery_log: battery_log::BatteryLog,
    shift_battery: shift_battery::ShiftBattery,
    battery_view: crate::screens::battery::Battery,
    shift_coach: tornante_domain::ride::shift_coach::Coach,
    setup: setup::Setup,
    /// The route chosen (`Some(None)` for no route), until the next service
    /// step loads it.
    route_choice: Option<Option<u32>>,
    /// The light around the device, for the backlight and the theme.
    surroundings: firmware_shell::backlight::Backlight,
    alerts: tornante_domain::ride::alerts::Alerts,
    trip: trip::Trip,
    track: Option<&'static mut course::RideTrack>,
    race: segments::Race,
    /// The screens the rider changed. Until the device attaches their memory
    /// there are none, and every screen shows its built-in.
    overrides: Option<&'static mut overrides::Overrides>,
    reported: seen::Reported,
    /// This pass's `tick` or `look_ahead` read or wrote storage.
    storage_worked: bool,
    micros_clock: Option<fn() -> u64>,
    latency_clock: Option<fn() -> u64>,
    composition: composition::Composition,
    device: &'static tornante_draw::Device,
    clock_set: Option<firmware_services::network_time::Anchor>,
}

#[cfg(not(target_os = "none"))]
impl Runtime {
    pub fn state(&self, out: &mut firmware_services::why::Fields<'_>) {
        out.owner("runtime", self);
    }
}

#[cfg(not(target_os = "none"))]
impl firmware_services::why::State for Runtime {
    fn fields(&self, out: &mut firmware_services::why::Fields<'_>) {
        out.field("startup", &self.startup);
        out.field("card_probe", &self.card_probe);
        out.field("storage_worked", &self.storage_worked);
        out.owner("navigation", &self.navigation);
        out.owner("phone", &self.phone);
        out.owner("display", &self.display);
        out.owner("sensor_menu", &self.menu);
        out.owner("sensor_discovery", &self.discovery);
        out.owner("sensor_links", &self.links);
        out.owner("calibration", &self.calibration);
        out.field("calibrated", &self.calibrated);
        out.field("route_choice", &self.route_choice);
        out.owner("readings", &self.readings);
        out.owner("cornering", &self.sensing.cornering);
        out.owner("road", &self.sensing.road);
        out.owner("sensing", &self.sensing);
        out.owner("ble", &self.sensors);
        out.owner("ride", &self.ride);
        out.owner("sync", &self.sync);
        out.owner("notices", &self.notices);
        out.owner("preferences", &self.preferences);
        out.owner("format", &self.format);
        out.owner("power", &self.power);
        out.owner("timing", &self.timing);
        out.owner("training", &self.training);
        out.owner("cues", &self.cues);
        out.owner("marks", &self.marks);
        out.owner("find", &self.find);
        out.owner("guide", &self.guide);
        if let Some(lookahead) = &self.lookahead {
            out.owner("lookahead", &**lookahead);
        }
        out.owner("motion", &self.motion);
        out.owner("shown", &self.shown);
        out.owner("alerts", &self.alerts);
        out.owner("trip", &self.trip);
        if let Some(track) = &self.track {
            out.owner("track", &**track);
        }
        out.field("segment", &self.race.stage());
        out.owner("reported", &self.reported);
        out.owner("composition", &self.composition);
    }
}

impl Runtime {
    /// A runtime for `device`, ready for its first pass.
    pub fn new(
        profile: Profile,
        product: tornante_domain::Product,
        device: &'static tornante_draw::Device,
    ) -> Self {
        let mut runtime = Self::unsolved(product, device);
        runtime.start(profile);
        runtime
    }

    /// The runtime before [`Runtime::start`].
    pub const fn unsolved(
        product: tornante_domain::Product,
        device: &'static tornante_draw::Device,
    ) -> Self {
        Self {
            product,
            navigation: navigation::Navigation::new(),
            climb_pages: climb_page::ClimbPages::new(),
            phone: phone::Phone::new(),
            display: presentation::Display::Active { next_frame_ms: 0 },
            startup: None,
            menu: Menu::new(),
            discovery: sensor_links::Discovery::new(),
            links: sensor_links::Links::new(),
            calibration: calibration::Phase::Idle,
            di2_asked_ms: None,
            calibrated: None,
            readings: readings::Readings::new(),
            sensing: sensing::Sensing::new(),
            sensors: Client::new(Profile::Unset),
            ride: tornante_domain::ride::current::Ride::new(),
            sync: sync::Sync::new(),
            notices: ride_control::Notices::new(),
            preferences: preferences::Preferences::new(),
            format: format::Format::Unread,
            card_probe: None,
            power: power::Power::new(),
            timing: timing::Timing::new(),
            training: training::Training::new(),
            cues: cues::Cues::new(),
            marks: mark::Marks::new(),
            find: find::Find::Off,
            guide: guide::Guide::new(),
            lookahead: None,
            ride_start_e7: None,
            back_to_start: false,
            screen_locked: false,
            places: tornante_domain::kept::places::Places::new(),
            places_loaded: false,
            place_load_requested: false,
            place_cursor: 0,
            place_target: None,
            climbs: tornante_domain::kept::climbs::Climbs::new(),
            climbs_loaded: false,
            climbs_load_requested: false,
            climb_cursor: 0,
            motion: motion::Motion::new(true),
            shown: presentation::Shown::new(),
            done: crate::screens::done::Done::DEFAULT,
            history: crate::screens::history::History::EMPTY,
            bikes: bikes::Bikes::EMPTY,
            bikes_read: false,
            bikes_retry_at: 0,
            bikes_dirty: false,
            bike_view: crate::screens::bikes::Bikes::EMPTY,
            battery_log: battery_log::BatteryLog::new(),
            shift_battery: shift_battery::ShiftBattery::new(),
            battery_view: crate::screens::battery::Battery::EMPTY,
            shift_coach: tornante_domain::ride::shift_coach::Coach::new(),
            setup: setup::Setup::EMPTY,
            route_choice: None,
            surroundings: firmware_shell::backlight::Backlight::new(),
            alerts: tornante_domain::ride::alerts::Alerts::new(),
            trip: trip::Trip::new(),
            track: None,
            race: segments::Race::new(),
            overrides: None,
            reported: seen::Reported::new(),
            storage_worked: false,
            micros_clock: None,
            latency_clock: None,
            composition: composition::Composition::UNSOLVED,
            device,
            clock_set: None,
        }
    }

    /// What [`Runtime::unsolved`] leaves to run time: the saved sensor's
    /// BLE profile, and the main page laid out for the device. A board that
    /// copies `unsolved` calls it once, before the first pass.
    pub fn start(&mut self, profile: Profile) {
        self.sensors = Client::new(profile);
        self.composition.solve(self.device);
    }

    /// UTC in ms is `unix_ms` at `now`, as a host or the phone says;
    /// composition offers it to the device clock before the next pass.
    /// False, and nothing set, outside `network_time::PLAUSIBLE_MS`.
    pub fn set_clock(&mut self, unix_ms: u64, now: u64) -> bool {
        use firmware_services::network_time::{Anchor, PLAUSIBLE_MS, Source};
        let settable = PLAUSIBLE_MS.contains(&unix_ms);
        if settable {
            self.clock_set = Some(Anchor::new(Source::Set, unix_ms, now));
        }
        settable
    }

    pub fn take_clock_set(&mut self) -> Option<firmware_services::network_time::Anchor> {
        self.clock_set.take()
    }

    /// The rider's alert choices, from the preferences record; the defaults
    /// if the stored bytes do not decode.
    pub fn alert_settings(&self) -> tornante_domain::ride::alerts::Settings {
        tornante_domain::ride::alerts::Settings::decode(&self.preferences.options.alerts)
            .unwrap_or_default()
    }

    /// Use these alert choices and save them once edits settle. Invalid
    /// settings are refused and the current ones kept.
    pub fn set_alert_settings(
        &mut self,
        settings: tornante_domain::ride::alerts::Settings,
        now: u64,
    ) -> bool {
        let valid = settings.valid();
        if valid {
            let mut options = self.preferences.options;
            options.alerts = settings.encode();
            self.set_options(options, now);
        }
        valid
    }

    /// Take the light look or the dark one from the next pass, as the THEME
    /// option does, and save it once edits settle.
    #[cfg(any(test, feature = "testing"))]
    pub fn set_light(&mut self, light: bool, now: u64) {
        let mut options = self.preferences.options;
        options.looks.theme = if light {
            looks::Theme::Day
        } else {
            looks::Theme::Night
        };
        self.set_options(options, now);
        self.display.redraw();
    }

    /// Route to the next saved place, cycling through the list.
    pub(super) fn select_next_place(&mut self, now: u64) {
        if !self.places_loaded {
            self.place_load_requested = true;
            self.display.redraw();
            return;
        }
        let len = self.places.len();
        if len == 0 {
            self.navigation
                .toast("NO SAVED PLACES", tornante_draw::chrome::Tone::Info, now);
            self.display.redraw();
            return;
        }
        let index = self.place_cursor % len;
        self.place_cursor = (index + 1) % len;
        if let Some(place) = self.places.get(index) {
            self.place_target = Some((place.lat_e7, place.lon_e7));
            self.navigation
                .toast(place.name(), tornante_draw::chrome::Tone::Info, now);
        }
        self.display.redraw();
    }

    /// The climbs the rider can plan to: the loaded route's own when it has
    /// heights, else the uploaded climb plan.
    pub fn climb_plan(&self) -> &tornante_domain::kept::climbs::Climbs {
        match self.track.as_deref() {
            Some(track) if track.route_climbs_on => &track.route_climbs,
            _ => &self.climbs,
        }
    }

    /// Route to the next planned climb, cycling through the plan shown.
    pub(super) fn select_next_climb(&mut self, now: u64) {
        let route = self
            .track
            .as_deref()
            .is_some_and(|track| track.route_climbs_on);
        if !route && !self.climbs_loaded {
            self.climbs_load_requested = true;
            self.display.redraw();
            return;
        }
        let len = self.climb_plan().len();
        if len == 0 {
            self.navigation
                .toast("NO CLIMB PLANS", tornante_draw::chrome::Tone::Info, now);
            self.display.redraw();
            return;
        }
        let index = self.climb_cursor % len;
        self.climb_cursor = (index + 1) % len;
        if let Some(climb) = self.climb_plan().get(index) {
            self.place_target = Some((climb.lat_e7, climb.lon_e7));
            self.navigation
                .toast(climb.name(), tornante_draw::chrome::Tone::Info, now);
        }
        self.display.redraw();
    }

    /// Toggle the screen lock and tell the rider how to unlock it.
    pub(super) fn toggle_screen_lock(&mut self, now: u64) {
        self.screen_locked = !self.screen_locked;
        self.navigation.toast(
            if self.screen_locked {
                "SCREEN LOCKED"
            } else {
                "SCREEN UNLOCKED"
            },
            tornante_draw::chrome::Tone::Info,
            now,
        );
        self.display.redraw();
    }

    /// Toggle automatic backlight and persist the choice.
    pub(super) fn toggle_auto_brightness(&mut self, now: u64) {
        let mut options = self.preferences.options;
        options.looks.auto_brightness = !options.looks.auto_brightness;
        self.set_options(options, now);
        self.display.redraw();
    }

    /// Supply the monotonic clock that times synchronous work within a pass:
    /// journal writes and erases (`RIDE STATUS write_ms`), and frames, storage
    /// and recording milestones (`RIDE TIMING`, `sdk.timing` logs). Nothing a
    /// rider sees or the journal holds reads it, so a replay need not.
    pub fn set_latency_clock(&mut self, clock: fn() -> u64) {
        self.latency_clock = Some(clock);
    }

    /// Supply a monotonic microsecond clock that times the map's fills and
    /// road extractions (`take_map_work`).
    pub fn set_micros_clock(&mut self, clock: fn() -> u64) {
        self.micros_clock = Some(clock);
    }

    /// The map's work since the last take; none without a track.
    pub fn take_map_work(&mut self) -> Option<MapWork> {
        Some(core::mem::take(&mut self.track.as_deref_mut()?.work))
    }

    /// The map's work since the track was attached.
    pub fn map_work_since_attached(&self) -> Option<MapWork> {
        Some(self.track.as_deref()?.since_attached)
    }

    /// Scan both ride journals ahead of the first `tick`, while the device
    /// is still starting, so Home opens with storage ready. Does nothing once
    /// the scans are done or while FORMAT owns storage; formatting, recovery
    /// and recording wait for `tick`.
    pub fn prepare(
        &mut self,
        store: &mut impl tornante_domain::ride::storage::RideStorage,
        bulk: &mut impl device_api::bulk::ReadWrite,
        now: u64,
    ) {
        use tornante_domain::ride::log::Status;
        if self.format.stops_own_storage() {
            return;
        }
        if self.ride.internal().status() == Status::Scanning
            || self.ride.bulk().status() == Status::Scanning
        {
            // Wrapped as `tick` wraps them, so `record` is built once.
            self.record(
                &mut pace::Touched::new(store),
                &mut pace::Touched::new(bulk),
                now,
                tornante_domain::ride::log::Sample::default(),
            );
        }
    }

    fn note_milestones(
        &mut self,
        now: u64,
        ant: &impl Ant,
        sample: &tornante_domain::ride::log::Sample,
    ) {
        use device_api::sensors::Startup;
        if matches!(
            self.startup,
            Some(Startup::Ready | Startup::AlreadyRunning | Startup::RunningDegraded)
        ) {
            self.timing.companion(now);
        }
        if sample.location_e7.is_some() {
            self.timing.gnss_fix(now);
        }
        for channel in ant.channels(now).into_iter().flatten() {
            if channel.link == device_api::ant::LinkState::Connected
                && !channel.stale
                && let Some(peer) = channel.selected
            {
                self.timing.sensor(peer.device_type, now);
            }
        }
        let ble = self.sensors.snapshot(now);
        if ble.heart_bpm.is_some() {
            self.timing.sensor(timing::BLE_HEART, now);
        }
        if ble.cadence_tenths.is_some() {
            self.timing.sensor(timing::BLE_CADENCE, now);
        }
    }

    /// The page Tornante shows, for composition and scenario checks.
    pub fn page(&self) -> crate::screens::workout::Page {
        self.navigation.page()
    }

    /// Advance sensor links, take new sensor data and service both ride
    /// recorders: the internal journal in `store` and the log on `bulk`.
    pub fn tick(
        &mut self,
        store: &mut impl tornante_domain::ride::storage::RideStorage,
        bulk: &mut impl device_api::bulk::ReadWrite,
        now: u64,
        ant: &mut impl Ant,
        ble: &mut impl Ble,
        observations: Observations<'_, impl Positioning, impl InputObservation>,
    ) {
        let (store, bulk) = (
            &mut pace::Touched::new(store),
            &mut pace::Touched::new(bulk),
        );
        self.service_sensor_links(ant, now);
        self.tick_phone_page();
        self.receive_ant(ant, now);
        self.service_calibration(ant, now);
        self.service_wheel_check(now);
        self.ask_di2_for_counts(ant, now);
        self.receive_ble(ble);
        self.service_hood(now);
        while let Some(notification) = ble.take_notification() {
            self.navigation
                .toast(notification.text(), tornante_draw::chrome::Tone::Info, now);
        }
        let sample = self.sample(now, ant, &observations);
        self.coach_shifting(&sample, now);
        self.auto_control(now);
        let pressure = match observations.physical.pressure {
            device_api::observation::Observation::Fresh { value, .. }
                if observations.fitted.barometer =>
            {
                Some(value)
            }
            _ => None,
        };
        let position = observations.position.snapshot(now);
        self.service_trip(
            now,
            pressure,
            position.as_ref().map(|position| &position.gps),
        );
        let power_status = observations
            .input
            .snapshot(now)
            .map_or(device_api::observation::Observation::Unavailable, |s| {
                s.power
            });
        let ble = self.sensors.snapshot(now);
        let live_sensors = ble.heart_bpm.is_some()
            || ble.cadence_tenths.is_some()
            || matches!(
                self.readings.radar.snapshot(now).status,
                tornante_domain::sensors::radar::Status::Ready
                    | tornante_domain::sensors::radar::Status::ReservedThreat
            )
            || ant.channels(now).into_iter().flatten().any(|channel| {
                channel.link == device_api::ant::LinkState::Connected && !channel.stale
            });
        let context = power::Context {
            live_sensors,
            searching: self.discovery.searching(),
            acceleration: observations.physical.motion[0],
        };
        self.power.observe(now, &sample, context, power_status);
        let charging = match power_status {
            device_api::observation::Observation::Fresh { value, .. }
            | device_api::observation::Observation::Stale { value, .. } => Some(value == 0),
            device_api::observation::Observation::Unavailable => None,
        };
        // A stale report is no news about the discharge: skipping it lets the
        // estimate lapse after `STALE_MS` without forgetting what it learned.
        let battery = observations
            .input
            .snapshot(now)
            .map_or(device_api::observation::Observation::Unavailable, |s| {
                s.battery
            });
        let battery_fresh = matches!(battery, device_api::observation::Observation::Fresh { .. });
        self.log_battery(battery, charging, sample.utc_ms, now);
        self.log_shift_battery(sample.utc_ms, now);
        if battery_fresh || charging == Some(true) {
            self.readings
                .battery_life
                .observe(now, sample.battery_percent, charging);
        }
        if let Some(news) = self
            .readings
            .battery
            .observe(sample.battery_percent, charging)
        {
            self.readings.battery_news_ms = Some(now);
            self.navigation
                .show(news.toast(), presentation::BATTERY_TOAST_MS, now);
            if news.warning() {
                self.cue(cues::Cue::LowBattery, now);
            }
            self.display.redraw();
        }
        self.note_milestones(now, ant, &sample);
        if self.format.stops_own_storage() {
            return;
        }
        self.record(store, bulk, now, sample);
        self.service_bikes(bulk, now);
        self.service_battery_log(bulk, now);
        self.service_shift_battery(bulk, now);
        self.service_trip_file(bulk, now);
        self.service_workouts(bulk, now);
        self.service_course(bulk, now);
        self.service_segments(bulk, now);
        self.service_routes(bulk, now);
        self.observe_track(store, bulk, now);
        self.race_segments(now);
        self.storage_worked = store.touched || bulk.touched;
    }
}
