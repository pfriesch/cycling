//! The ride helpers: the altimeter setting, the weather and daylight alerts,
//! the pacer and the wind (`super::wind`). The domain decides (`ride::altimeter`, `ride::weather`,
//! `ride::sun`, `ride::pacer`); this feeds it once a pass, says its news on
//! the ride pages and keeps the rider's choices in `trip.dat`.
//!
//! `TRIP` reports the choices and the readings behind them as `key=value`;
//! `TRIP NAME VALUE` sets one. The phone does the same at `/api/trip`.
use super::Runtime;
use super::wind::Winds;
use crate::screens::trip::Trip as Shown;
use core::fmt::Write;
use device_api::bulk::ReadWrite;
use device_api::gps::{FixState, Snapshot as Gps};
use device_api::sensors::Pressure;
use firmware_services::why;
use tornante_domain::kept::trip::{self as kept, Choices};
use tornante_domain::kept::{RETRY_MS, StoreError};
use tornante_domain::ride::alerts::Alert;
use tornante_domain::ride::altimeter::{Altimeter, ELEVATION_M, Receiver};
use tornante_domain::ride::current::Outing;
use tornante_domain::ride::log::Status;
use tornante_domain::ride::pacer::{Pacer, Partner};
use tornante_domain::ride::sun::{self, Sun};
use tornante_domain::ride::weather::{Reading, Weather};

/// Sunset and last light are told this many minutes ahead.
const SUNSET_MIN: u16 = 60;
const LAST_LIGHT_MIN: u16 = 30;
/// The finish is foretold from the ride's average speed, once it has one.
const PACE_AFTER_MM: u64 = 5_000_000;
/// News waits this long for the ride pages.
const NEWS_MS: u64 = 60_000;
/// A fix good enough for its altitude: height suffers first from few
/// satellites or a poor spread.
const MAX_HDOP_TENTHS: u16 = 20;
const MIN_SATELLITES: u8 = 6;

/// Which daylight news this ride has had.
#[derive(Clone, Copy, Debug, Default)]
struct Told {
    sunset: bool,
    last_light: bool,
    dark_finish: bool,
}

/// How far the file has been read or written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum File {
    /// Not read yet; what was set before it is wins over what it holds.
    Unread {
        edited: bool,
    },
    Kept,
    Changed,
    /// Of another version, so never written over, or no card to keep it on.
    Left,
}

pub(super) struct Trip {
    altimeter: Altimeter,
    pub(super) pacer: Pacer,
    weather: Weather,
    weather_on: bool,
    sunset_on: bool,
    pub(super) winds: Winds,
    receiver: Receiver,
    pressure_centi_pa: Option<u32>,
    sun: Sun,
    /// The minute and zone offset `sun` was worked out for.
    sun_at: Option<(u64, i64)>,
    outing: Option<Outing>,
    told: Told,
    news: heapless::Deque<(Alert, u64), 4>,
    file: File,
    retry_at: u64,
}

state!(Trip {
    altimeter,
    pacer,
    weather,
    weather_on,
    sunset_on,
    winds,
    receiver,
    pressure_centi_pa,
    sun,
    sun_at,
    outing,
    told,
    news,
    file,
    retry_at,
});

/// Why a helper was not set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refused {
    Invalid,
    /// It needs a barometer reading, or a steady fix, that is not there.
    NoReading,
}

impl Trip {
    pub(super) const fn new() -> Self {
        Self {
            altimeter: Altimeter::STANDARD,
            pacer: Pacer::new(),
            weather: Weather::new(),
            weather_on: true,
            sunset_on: true,
            winds: Winds::new(),
            receiver: Receiver::new(),
            pressure_centi_pa: None,
            sun: Sun::NONE,
            sun_at: None,
            outing: None,
            told: Told {
                sunset: false,
                last_light: false,
                dark_finish: false,
            },
            news: heapless::Deque::new(),
            file: File::Unread { edited: false },
            retry_at: 0,
        }
    }

    pub(super) fn weather_on(&self) -> bool {
        self.weather_on
    }

    pub(super) fn sunset_on(&self) -> bool {
        self.sunset_on
    }

    /// The altitude now, ride or no ride.
    pub(super) fn altitude_m(&self) -> Option<i32> {
        let dm = self.altimeter.altitude_dm(self.pressure_centi_pa?);
        Some((dm + 5).div_euclid(10))
    }

    /// The altitude the receiver's fixes would set.
    pub(super) fn receiver_m(&self) -> Option<i32> {
        let dm = self
            .receiver
            .setting()?
            .altitude_dm(self.pressure_centi_pa?);
        Some((dm + 5).div_euclid(10))
    }

    pub(super) fn choices(&self) -> Choices {
        Choices {
            altimeter: self.altimeter,
            partner: self.pacer.partner,
            weather: self.weather_on,
            sunset: self.sunset_on,
            wind: self.winds.on(),
        }
    }

    /// Put back choices that a refused request changed some of.
    pub(super) fn restore(&mut self, choices: Choices) {
        if self.choices() != choices {
            self.take(choices);
        }
    }

    fn take(&mut self, choices: Choices) {
        self.altimeter = choices.altimeter;
        if self.pacer.partner != choices.partner {
            self.pacer.set_partner(choices.partner);
        }
        self.weather_on = choices.weather;
        self.sunset_on = choices.sunset;
        self.winds.set(choices.wind);
    }

    fn changed(&mut self) {
        self.file = match self.file {
            File::Unread { .. } => File::Unread { edited: true },
            File::Left => File::Left,
            File::Kept | File::Changed => File::Changed,
        };
    }

    pub(super) fn set_partner(&mut self, partner: Partner) -> Result<(), Refused> {
        if !partner.valid() {
            return Err(Refused::Invalid);
        }
        self.pacer.set_partner(partner);
        self.changed();
        Ok(())
    }

    pub(super) fn set_weather(&mut self, on: bool) {
        self.weather_on = on;
        self.changed();
    }

    pub(super) fn set_sunset(&mut self, on: bool) {
        self.sunset_on = on;
        self.changed();
    }

    pub(super) fn set_wind(&mut self, on: bool) {
        self.winds.set(on);
        self.changed();
    }

    fn set_altimeter(&mut self, altimeter: Option<Altimeter>) -> Result<(), Refused> {
        self.altimeter = altimeter.ok_or(Refused::Invalid)?;
        why!("trip.altimeter", altimeter = self.altimeter);
        self.changed();
        Ok(())
    }

    pub(super) fn set_altitude_m(&mut self, metres: i32) -> Result<(), Refused> {
        if !ELEVATION_M.contains(&metres) {
            return Err(Refused::Invalid);
        }
        let pressure = self.pressure_centi_pa.ok_or(Refused::NoReading)?;
        self.set_altimeter(Altimeter::at_elevation(pressure, metres * 10))
    }

    pub(super) fn set_from_receiver(&mut self) -> Result<(), Refused> {
        self.pressure_centi_pa.ok_or(Refused::NoReading)?;
        let setting = self.receiver.setting().ok_or(Refused::NoReading)?;
        self.set_altimeter(Some(setting))
    }

    pub(super) fn reset_altimeter(&mut self) {
        self.altimeter = Altimeter::STANDARD;
        self.changed();
    }

    /// Set the helper `name`, as `TRIP NAME VALUE` and the phone write it,
    /// in capitals.
    pub(super) fn set(&mut self, name: &str, value: &str) -> Result<(), Refused> {
        let on = || match value {
            "ON" => Ok(true),
            "OFF" => Ok(false),
            _ => Err(Refused::Invalid),
        };
        match name {
            "PACER" => self.set_partner(match value {
                "OFF" => Partner::Off,
                "LAST" => Partner::LastRide,
                kmh => Partner::Speed(
                    decimal::<1>(kmh)
                        .and_then(|tenths| u16::try_from(tenths).ok())
                        .ok_or(Refused::Invalid)?,
                ),
            }),
            "ALTITUDE" if value == "GPS" => self.set_from_receiver(),
            "ALTITUDE" => self.set_altitude_m(value.parse().map_err(|_| Refused::Invalid)?),
            "SEA_LEVEL" if value == "STANDARD" => {
                self.reset_altimeter();
                Ok(())
            }
            // A hectopascal is 10,000 hundredths of a pascal.
            "SEA_LEVEL" => self.set_altimeter(
                decimal::<2>(value)
                    .and_then(|hundredths| hundredths.checked_mul(100))
                    .and_then(Altimeter::at_sea_level),
            ),
            "WEATHER" => on().map(|on| self.set_weather(on)),
            "SUNSET" => on().map(|on| self.set_sunset(on)),
            "WIND" => on().map(|on| self.set_wind(on)),
            _ => Err(Refused::Invalid),
        }
    }

    fn tell(&mut self, alert: Alert, now: u64) {
        why!("trip.news", alert);
        if self.news.is_full() {
            self.news.pop_front();
        }
        let _ = self.news.push_back((alert, now));
    }

    /// The oldest news still worth saying.
    pub(super) fn waiting(&mut self, now: u64) -> Option<Alert> {
        while let Some(&(alert, at)) = self.news.front() {
            if now.saturating_sub(at) < NEWS_MS {
                return Some(alert);
            }
            self.news.pop_front();
        }
        None
    }

    pub(super) fn said(&mut self) {
        self.news.pop_front();
    }

    fn feel(&mut self, now: u64, pressure: Option<Pressure>, gps: Option<&Gps>) {
        self.pressure_centi_pa = pressure.map(|pressure| pressure.pressure_centi_pa);
        let good = gps.filter(|gps| {
            gps.state == FixState::Fresh
                && gps.hdop_tenths.is_some_and(|hdop| hdop <= MAX_HDOP_TENTHS)
                && gps.satellites.is_some_and(|count| count >= MIN_SATELLITES)
        });
        let fix = good.and_then(|gps| gps.altitude_dm.zip(gps.epoch_ms));
        let reading = pressure
            .zip(fix)
            .map(|(pressure, (altitude_dm, epoch_ms))| {
                let centi_pa = pressure.pressure_centi_pa;
                self.receiver.observe(epoch_ms, centi_pa, altitude_dm);
                Reading {
                    pressure_centi_pa: centi_pa,
                    temperature_centi_c: pressure.temperature_centi_c,
                    altitude_dm,
                }
            });
        if let Some(news) = self.weather.observe(now, reading)
            && self.weather_on
        {
            self.tell(Alert::Weather(news), now);
        }
    }
}

/// A number with up to `PLACES` decimals, in units of the last of them.
fn decimal<const PLACES: usize>(text: &str) -> Option<u32> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty() || fraction.len() > PLACES || !digits(whole) || !digits(fraction) {
        return None;
    }
    let mut value: u32 = whole.parse().ok()?;
    let mut fraction = fraction.bytes();
    for _ in 0..PLACES {
        let digit = fraction.next().map_or(0, |byte| u32::from(byte - b'0'));
        value = value.checked_mul(10)?.checked_add(digit)?;
    }
    Some(value)
}

impl Runtime {
    /// Feed the helpers this pass's readings; after `sample`, which counts
    /// them into the ride.
    #[inline(never)]
    pub(super) fn service_trip(&mut self, now: u64, pressure: Option<Pressure>, gps: Option<&Gps>) {
        self.trip.feel(now, pressure, gps);
        self.follow_sun(gps);
        self.follow_wind(now, gps);
        let outing = self.ride.outing();
        if outing != self.trip.outing {
            if self.trip.outing.is_some() && self.trip.pacer.finish() {
                self.trip.changed();
            }
            if outing.is_some() {
                self.trip.pacer.start();
                self.trip.told = Told::default();
            }
            self.trip.outing = outing;
        }
        self.ride
            .set_altitude_correction(self.trip.altimeter.correction_dm());
        if let Some(hill) = self.ride.take_hill() {
            self.trip.tell(Alert::Hill(hill), now);
        }
        if self.ride.active().status() != Status::Recording {
            return;
        }
        let (distance_mm, active_ms) = (self.ride.totals().distance_mm(), self.ride.active_ms(now));
        if let Some(lead) = self.trip.pacer.ride(distance_mm, active_ms) {
            self.trip.tell(Alert::Pacer(lead), now);
        }
        self.watch_daylight(now);
    }

    /// The sun's times once a minute: they take a dozen soft-float sines. A
    /// lost fix keeps the last ones.
    fn follow_sun(&mut self, gps: Option<&Gps>) {
        let utc_ms = gps.and_then(|gps| gps.utc_ms);
        let place = gps.and_then(|gps| gps.latitude_e7.zip(gps.longitude_e7));
        let (Some(utc_ms), Some((lat, lon))) = (utc_ms.or(self.readings.live.utc_ms), place) else {
            return;
        };
        let utc_s = utc_ms / 1000;
        let offset_s = self.preferences.options.zone.offset_s(utc_s as i64);
        let at = Some((utc_s / 60, offset_s));
        if self.trip.sun_at != at {
            self.trip.sun_at = at;
            self.trip.sun = sun::today(utc_s, offset_s, lat, lon);
        }
    }

    /// Say when the light goes, and when the course would end in the dark.
    fn watch_daylight(&mut self, now: u64) {
        let Some(utc_ms) = self.readings.live.utc_ms.filter(|_| self.trip.sunset_on) else {
            return;
        };
        let minute = (self.preferences.options.zone.local(utc_ms / 1000).of_day() / 60) as u16;
        let sun = self.trip.sun;
        let sunset = sun::sunset_in(minute, sun).filter(|&left| left <= SUNSET_MIN);
        if let Some(left) = sunset
            && !self.trip.told.sunset
        {
            self.trip.told.sunset = true;
            self.trip.tell(Alert::Sunset(left), now);
        }
        let Some(light) = sun::last_light_in(minute, sun) else {
            return;
        };
        if light <= LAST_LIGHT_MIN && !self.trip.told.last_light {
            self.trip.told.last_light = true;
            self.trip.tell(Alert::LastLight(light), now);
        }
        if !self.trip.told.dark_finish
            && self
                .finish_in_min()
                .is_some_and(|finish| finish > u32::from(light))
        {
            self.trip.told.dark_finish = true;
            self.trip.tell(Alert::DarkFinish, now);
        }
    }

    /// Minutes to the end of the course followed, at the ride's average.
    fn finish_in_min(&self) -> Option<u32> {
        let totals = self.ride.totals();
        if totals.distance_mm() < PACE_AFTER_MM {
            return None;
        }
        let left_m = self.track.as_deref()?.left_m()?;
        let speed = totals.avg_speed_mm_s().filter(|&speed| speed != 0)?;
        u32::try_from(u64::from(left_m) * 1_000 / u64::from(speed) / 60).ok()
    }

    pub(super) fn trip_shown(&self, now: u64) -> Shown {
        let ride = &self.ride;
        let technique = self.readings.technique(now);
        Shown {
            vertical_m_h: ride.vertical().speed_m_h(),
            climb_rate_m_h: (ride.climbs().vam_m_h())
                .map(|rate| u16::try_from(rate).unwrap_or(u16::MAX)),
            gap: self.trip.pacer.gap(),
            altitude_shift_dm: self.trip.altimeter.correction_dm() - ride.totals().correction_dm(),
            sun: self.trip.sun,
            right_percent: (self.readings.live.pedals.balance)
                .and_then(|balance| balance.right_percent()),
            effectiveness_percent: technique.effectiveness_percent(),
            smoothness_percent: technique.smoothness_percent(),
            wind: self.wind_met(),
        }
    }

    /// Read `trip.dat` once the card is ready, and write it after a change,
    /// never while a ride is recorded.
    pub(super) fn service_trip_file(&mut self, media: &mut impl ReadWrite, now: u64) {
        if self.trip.file == File::Kept
            || self.trip.file == File::Left
            || now < self.trip.retry_at
            || self.recorder_busy()
        {
            return;
        }
        let result = match self.trip.file {
            File::Unread { edited } => kept::load(media).map(|found| {
                let Some((choices, ghost)) = found else {
                    return if edited { File::Changed } else { File::Kept };
                };
                self.trip.pacer.set_ghost(ghost);
                if edited {
                    return File::Changed;
                }
                self.trip.take(choices);
                File::Kept
            }),
            _ => kept::save(media, &self.trip.choices(), self.trip.pacer.ghost())
                .map(|()| File::Kept),
        };
        self.trip.file = match result {
            Ok(file) => file,
            // The next change writes a good file over a damaged one.
            Err(StoreError::Damaged) => File::Kept,
            Err(StoreError::Foreign) => File::Left,
            Err(StoreError::Media | StoreError::Unavailable | StoreError::Full) => {
                self.trip.retry_at = now.saturating_add(RETRY_MS);
                self.trip.file
            }
        };
        self.display.redraw();
    }

    pub(super) fn trip_command(
        &mut self,
        name: Option<&str>,
        value: Option<&str>,
        output: &mut impl Write,
    ) -> &'static str {
        match (name, value) {
            (None | Some("STATUS"), None) => {}
            (Some(name), Some(value)) => match self.trip.set(name, value) {
                Ok(()) => self.display.redraw(),
                Err(Refused::Invalid) => return "INVALID",
                Err(Refused::NoReading) => return "STATE",
            },
            _ => return "INVALID",
        }
        match self.trip_status(output) {
            Ok(()) => "OK",
            Err(_) => "OUTPUT",
        }
    }

    pub(super) fn trip_status(&self, output: &mut impl Write) -> core::fmt::Result {
        let trip = &self.trip;
        let on = |on: bool| if on { "on" } else { "off" };
        write!(output, "pacer=")?;
        match trip.pacer.partner {
            Partner::Off => write!(output, "off")?,
            Partner::LastRide => write!(output, "last")?,
            Partner::Speed(tenths) => write!(output, "{}.{}", tenths / 10, tenths % 10)?,
        }
        write!(
            output,
            " ghost_m={} sea_level=",
            trip.pacer.ghost().reach_m()
        )?;
        match trip.altimeter.sea_level_centi_pa() {
            Some(centi_pa) => {
                let hundredths = centi_pa / 100;
                write!(output, "{}.{:02}", hundredths / 100, hundredths % 100)?;
            }
            None => write!(output, "standard")?,
        }
        optional(output, "altitude_m", trip.altitude_m())?;
        optional(output, "gps_altitude_m", trip.receiver_m())?;
        write!(
            output,
            " weather={} sunset={}",
            on(trip.weather_on),
            on(trip.sunset_on)
        )?;
        let trend = trip.weather.trend();
        optional(output, "pressure_fall_pa", trend.map(|t| t.fall_pa))?;
        optional(output, "cooling_centi_c", trend.map(|t| t.cooling_centi_c))?;
        let light = [trip.sun.sunset(), trip.sun.last_light()];
        for (name, minute) in ["sunset_at", "last_light_at"].into_iter().zip(light) {
            match minute {
                Some(minute) => write!(output, " {name}={:02}:{:02}", minute / 60, minute % 60)?,
                None => write!(output, " {name}=-")?,
            }
        }
        trip.winds.status(output)
    }
}

fn optional(output: &mut impl Write, name: &str, value: Option<i32>) -> core::fmt::Result {
    match value {
        Some(value) => write!(output, " {name}={value}"),
        None => write!(output, " {name}=-"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_read_in_units_of_their_last_place() {
        assert_eq!(decimal::<1>("28"), Some(280));
        assert_eq!(decimal::<1>("28.5"), Some(285));
        assert_eq!(decimal::<2>("1018.2"), Some(101_820));
        for bad in ["", ".5", "28.55", "-3", "2a", "+3", "99999999999"] {
            assert_eq!(decimal::<1>(bad), None, "{bad}");
        }
    }

    #[test]
    fn news_waits_a_minute_for_the_ride_pages_in_order() {
        let mut trip = Trip::new();
        trip.tell(Alert::Sunset(60), 0);
        trip.tell(Alert::DarkFinish, 30_000);
        assert_eq!(trip.waiting(1_000), Some(Alert::Sunset(60)));
        assert_eq!(trip.waiting(NEWS_MS), Some(Alert::DarkFinish));
        trip.said();
        assert_eq!(trip.waiting(NEWS_MS), None);
    }

    #[test]
    fn helpers_are_set_by_name() {
        let mut trip = Trip::new();
        assert_eq!(trip.set("PACER", "27.5"), Ok(()));
        assert_eq!(trip.pacer.partner, Partner::Speed(275));
        assert_eq!(trip.set("PACER", "3"), Err(Refused::Invalid));
        assert_eq!(trip.set("ALTITUDE", "545"), Err(Refused::NoReading));
        assert_eq!(trip.set("ALTITUDE", "GPS"), Err(Refused::NoReading));
        assert_eq!(trip.set("SEA_LEVEL", "1018.2"), Ok(()));
        assert_eq!(trip.altimeter.sea_level_centi_pa(), Some(10_182_000));
        assert_eq!(trip.set("SEA_LEVEL", "500"), Err(Refused::Invalid));
        assert_eq!(trip.set("SUNSET", "OFF"), Ok(()));
        assert!(!trip.sunset_on && trip.weather_on);
        trip.pressure_centi_pa = Some(9_500_000);
        assert_eq!(trip.set("ALTITUDE", "545"), Ok(()));
        assert_eq!(trip.altitude_m(), Some(545));
        assert_eq!(trip.file, File::Unread { edited: true });
    }
}
