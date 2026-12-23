//! The wind from a forecast: asks the paired phone for one while no ride is
//! recorded, and reads it (`ride::wind`) where and when the rider is. A
//! forecast lives until power-off; the phone brings another on the next link.
use super::Runtime;
use core::fmt::Write;
use device_api::gps::Snapshot as Gps;
use firmware_services::why;
use tornante_domain::ride::wind::{Forecast, Malformed, Met, Wanted, Wind, wanted};

/// The phone is asked again this long after an ask it did not answer, and
/// after a forecast that came but will not do, as once a course is loaded.
const UNANSWERED_MS: u64 = 30 * 60_000;
const ANSWERED_MS: u64 = 5 * 60_000;

#[derive(Clone, Debug)]
pub(super) struct Winds {
    on: bool,
    forecast: Forecast,
    /// The last position, which a lost fix keeps.
    here: Option<(i32, i32)>,
    now: Option<Wind>,
    /// The minute `now` was worked out for.
    at_min: Option<u64>,
    ask_from_ms: u64,
}

impl Winds {
    pub(super) const fn new() -> Self {
        Self {
            on: true,
            forecast: Forecast::new(),
            here: None,
            now: None,
            at_min: None,
            ask_from_ms: 0,
        }
    }

    pub(super) fn on(&self) -> bool {
        self.on
    }

    /// Off forgets the forecast, and the phone is asked for no more.
    pub(super) fn set(&mut self, on: bool) {
        self.on = on;
        self.at_min = None;
        self.ask_from_ms = 0;
        if !on {
            self.forecast.clear();
            self.now = None;
        }
    }

    pub(super) fn receive(&mut self, bytes: &[u8], now: u64) -> Result<(), Malformed> {
        self.forecast.receive(bytes)?;
        self.at_min = None;
        self.ask_from_ms = now.saturating_add(ANSWERED_MS);
        Ok(())
    }

    pub(super) fn status(&self, output: &mut impl Write) -> core::fmt::Result {
        write!(output, " wind={}", if self.on { "on" } else { "off" })?;
        match self.now {
            Some(now) => {
                let met = now.met(None);
                let from = now.from_degrees();
                write!(
                    output,
                    " wind_kmh={} gust_kmh={} wind_from={from}",
                    met.speed, met.gust
                )
            }
            None => write!(output, " wind_kmh=- gust_kmh=- wind_from=-"),
        }
    }
}

impl Runtime {
    /// Read the wind once a minute, and ask for a forecast the next ride
    /// would lack.
    pub(super) fn follow_wind(&mut self, now: u64, gps: Option<&Gps>) {
        let here = gps.and_then(|gps| gps.latitude_e7.zip(gps.longitude_e7));
        if here.is_some() && self.trip.winds.here.is_none() {
            self.trip.winds.at_min = None;
            self.trip.winds.ask_from_ms = 0;
        }
        self.trip.winds.here = here.or(self.trip.winds.here);
        let Some(utc_s) = self.readings.live.utc_ms.map(|utc_ms| utc_ms / 1000) else {
            return;
        };
        let minute = Some(utc_s / 60);
        if !self.trip.winds.on || self.trip.winds.at_min == minute {
            return;
        }
        let winds = &mut self.trip.winds;
        winds.at_min = minute;
        winds.now = winds.here.and_then(|here| winds.forecast.at(here, utc_s));
        // A ride holds off what the phone would bring.
        if now < winds.ask_from_ms
            || self.recorder_busy()
            || self.phone.bonding.standing().is_none()
        {
            return;
        }
        if !self.wind_wanted(utc_s).is_empty() {
            why!("wind.asked");
            self.trip.winds.ask_from_ms = now.saturating_add(UNANSWERED_MS);
            self.revise_for_phone();
        }
    }

    /// The places the phone should bring a forecast for; none while the one
    /// here will do, or the rider wants none.
    pub(super) fn wind_wanted(&self, utc_s: u64) -> Wanted {
        let winds = &self.trip.winds;
        if !winds.on {
            return Wanted::new();
        }
        let course = self.course();
        let points = course.map_or(&[][..], |course| course.points());
        let places = wanted(
            winds.here,
            points.iter().map(|&point| point.into()),
            course.map_or(0, |course| course.length_m()),
        );
        if winds.forecast.lacks(&places, utc_s) {
            places
        } else {
            Wanted::new()
        }
    }

    pub(super) fn wind_met(&self) -> Option<Met> {
        let heading = (self.track.as_deref()).and_then(|track| track.heading());
        Some(self.trip.winds.now?.met(heading))
    }
}
