//! A weather change from the barometer: pressure that falls faster than the
//! road explains, and air that cools with it.
//!
//! Riding uphill lowers the pressure far more than weather does, so each
//! reading is reduced to sea level with the receiver's altitude. That
//! altitude wanders by metres, so readings are averaged over `BIN_MS`, and a
//! trend compares the latest two bins with bins at least `SPAN_MIN` older.
//! Temperature is corrected for height, and only ever supports a fall: sun
//! and shade move it too.
//!
//! Pressure falling by `STORM_PA` within the hour is a storm risk. Falling by
//! `CHANGE_PA`, or by `COOLING_PA` while the air cools by `COOLING_CENTI_C`,
//! is changing weather. Each is told once, and again only after the fall has
//! been under `CALM_PA`. The thresholds are above what a ten-metre altitude
//! error can fake, and are not tuned on rides yet.
use crate::ride::totals::{altitude_dm, pressure_centi_pa};

pub const BIN_MS: u64 = 5 * 60_000;
/// Fewer readings than this do not make a bin.
const BIN_READINGS: u32 = 60;
/// Bins kept: an hour, and the one before it.
const BINS: usize = 13;
/// Bins between the averages a trend compares, at least.
const SPAN_MIN: usize = 5;
pub const CHANGE_PA: i32 = 250;
pub const COOLING_PA: i32 = 150;
pub const COOLING_CENTI_C: i32 = 300;
pub const STORM_PA: i32 = 400;
pub const CALM_PA: i32 = 100;
/// Readings come as fast as the main loop; one a second is enough.
const EVERY_MS: u64 = 1_000;
/// Air cools by 6.5 degrees over a kilometre of height.
const LAPSE_CENTI_C_PER_KM: i32 = 650;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum News {
    /// Rain or wind is likely.
    Changing,
    Storm,
}

/// Averages over a bin, both reduced to sea level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bin {
    pascal: i32,
    centi_c: i32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Filling {
    since_ms: u64,
    readings: u32,
    centi_pa: u64,
    altitude_dm: i64,
    centi_c: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub pressure_centi_pa: u32,
    pub temperature_centi_c: i16,
    /// The receiver's altitude above the sea.
    pub altitude_dm: i32,
}

/// How the last hour went: positive falls and cools.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trend {
    pub fall_pa: i32,
    pub cooling_centi_c: i32,
}

#[derive(Clone, Debug, Default)]
pub struct Weather {
    filling: Option<Filling>,
    /// The newest last; a bin without readings is a gap.
    bins: heapless::Deque<Option<Bin>, BINS>,
    last_ms: Option<u64>,
    told: Option<News>,
}

/// The pressure at sea level that puts `altitude_dm` where the pressure is
/// `centi_pa`: the altimeter setting, in hundredths of a pascal.
pub fn sea_level_centi_pa(centi_pa: u32, at_dm: i32) -> u32 {
    pressure_centi_pa(altitude_dm(centi_pa) - at_dm)
}

impl Weather {
    pub const fn new() -> Self {
        Self {
            filling: None,
            bins: heapless::Deque::new(),
            last_ms: None,
            told: None,
        }
    }

    /// Take the readings of `now`, none while either sensor has no good one.
    pub fn observe(&mut self, now: u64, reading: Option<Reading>) -> Option<News> {
        if self.last_ms.is_some_and(|last| now < last + EVERY_MS) {
            return None;
        }
        self.last_ms = Some(now);
        let mut closed = false;
        let filling = self.filling.get_or_insert(Filling {
            since_ms: now,
            ..Filling::default()
        });
        let done = *filling;
        let passed = now.saturating_sub(done.since_ms) / BIN_MS;
        if passed > 0 {
            *filling = Filling {
                since_ms: done.since_ms + passed * BIN_MS,
                ..Filling::default()
            };
            closed = true;
        }
        if let Some(reading) = reading {
            filling.readings += 1;
            filling.centi_pa += u64::from(reading.pressure_centi_pa);
            filling.altitude_dm += i64::from(reading.altitude_dm);
            filling.centi_c += i64::from(reading.temperature_centi_c);
        }
        if !closed {
            return None;
        }
        self.push(done.average());
        for _ in 1..passed.min(BINS as u64) {
            self.push(None);
        }
        let trend = self.trend()?;
        if trend.fall_pa < CALM_PA {
            self.told = None;
        }
        let news = news(trend).filter(|&news| self.told < Some(news))?;
        self.told = Some(news);
        Some(news)
    }

    fn push(&mut self, bin: Option<Bin>) {
        if self.bins.is_full() {
            self.bins.pop_front();
        }
        let _ = self.bins.push_back(bin);
    }

    /// The change over the last hour, or as much of it as was measured;
    /// none before half an hour of readings.
    pub fn trend(&self) -> Option<Trend> {
        let count = self.bins.len();
        let pair = |at: usize| {
            let mut bins = self.bins.iter().skip(at);
            let (a, b) = ((*bins.next()?)?, (*bins.next()?)?);
            Some(Bin {
                pascal: (a.pascal + b.pascal) / 2,
                centi_c: (a.centi_c + b.centi_c) / 2,
            })
        };
        let latest = count.checked_sub(2)?;
        let now = pair(latest)?;
        let then = (0..=latest.checked_sub(SPAN_MIN)?).find_map(pair)?;
        Some(Trend {
            fall_pa: then.pascal - now.pascal,
            cooling_centi_c: then.centi_c - now.centi_c,
        })
    }
}

fn news(trend: Trend) -> Option<News> {
    let Trend {
        fall_pa,
        cooling_centi_c,
    } = trend;
    if fall_pa >= STORM_PA {
        Some(News::Storm)
    } else if fall_pa >= CHANGE_PA || fall_pa >= COOLING_PA && cooling_centi_c >= COOLING_CENTI_C {
        Some(News::Changing)
    } else {
        None
    }
}

impl Filling {
    fn average(&self) -> Option<Bin> {
        if self.readings < BIN_READINGS {
            return None;
        }
        let count = i64::from(self.readings);
        let pressure = (self.centi_pa / u64::from(self.readings)) as u32;
        let altitude = (self.altitude_dm / count) as i32;
        Some(Bin {
            pascal: (sea_level_centi_pa(pressure, altitude) / 100) as i32,
            centi_c: (self.centi_c / count) as i32 + altitude * LAPSE_CENTI_C_PER_KM / 10_000,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ride `minutes` from `from` with the sea-level pressure, temperature
    /// and altitude each minute gives; the news, with its minute.
    fn ride(
        weather: &mut Weather,
        minutes: core::ops::Range<u64>,
        sky: impl Fn(f64) -> (f64, f64, f64),
    ) -> std::vec::Vec<(u64, News)> {
        let mut told = std::vec::Vec::new();
        for second in minutes.start * 60..minutes.end * 60 {
            let (sea_pa, celsius, metres) = sky(second as f64 / 60.0);
            let pascal = sea_pa * (1.0 - 2.255_77e-5 * metres).powf(5.255_88);
            // The receiver wanders by six metres over some minutes.
            let error = 6.0 * (second as f64 / 170.0).sin();
            let reading = Reading {
                pressure_centi_pa: (pascal * 100.0) as u32,
                temperature_centi_c: (celsius * 100.0) as i16,
                altitude_dm: ((metres + error) * 10.0) as i32,
            };
            if let Some(news) = weather.observe(second * 1_000, Some(reading)) {
                told.push((second / 60, news));
            }
        }
        told
    }

    #[test]
    fn a_mountain_ride_in_steady_weather_says_nothing() {
        let mut weather = Weather::new();
        // Up 900 m in an hour, cooling as air does, and down again.
        let told = ride(&mut weather, 0..150, |minute| {
            let up = 900.0 * (1.0 - (minute / 60.0 - 1.0).abs()).max(0.0);
            (101_300.0, 22.0 - up * 0.006_5, 500.0 + up)
        });
        assert_eq!(told, []);
        let trend = weather.trend().unwrap();
        assert!(trend.fall_pa.abs() < 100, "{trend:?}");
    }

    #[test]
    fn a_front_is_told_once_and_a_storm_again() {
        let mut weather = Weather::new();
        let told = ride(&mut weather, 0..240, |minute| {
            let fall = match minute {
                m if m < 60.0 => 0.0,
                m if m < 120.0 => (m - 60.0) * 5.0,
                m => 300.0 + (m - 120.0).min(60.0) * 10.0,
            };
            (101_300.0 - fall, 20.0, 300.0)
        });
        let kinds: std::vec::Vec<News> = told.iter().map(|(_, news)| *news).collect();
        assert_eq!(kinds, [News::Changing, News::Storm], "{told:?}");
        assert!((100..=130).contains(&told[0].0), "{told:?}");
    }

    #[test]
    fn a_smaller_fall_counts_when_the_air_cools() {
        let falling = |cooling: f64| {
            let mut weather = Weather::new();
            ride(&mut weather, 0..100, |minute| {
                let into = ((minute - 30.0) / 60.0).clamp(0.0, 1.0);
                (101_300.0 - 220.0 * into, 24.0 - cooling * into, 100.0)
            })
        };
        assert_eq!(falling(0.0), []);
        assert_eq!(falling(5.0).len(), 1);
    }

    #[test]
    fn half_an_hour_without_a_fix_starts_the_trend_over() {
        let mut weather = Weather::new();
        ride(&mut weather, 0..20, |_| (101_300.0, 20.0, 100.0));
        for second in 20 * 60..95 * 60 {
            assert_eq!(weather.observe(second * 1_000, None), None);
        }
        assert_eq!(weather.trend(), None);
        let told = ride(&mut weather, 95..120, |_| (100_300.0, 20.0, 100.0));
        assert_eq!(told, []);
    }

    #[test]
    fn a_clock_that_jumps_leaves_a_gap() {
        let mut weather = Weather::new();
        ride(&mut weather, 0..40, |_| (101_300.0, 20.0, 100.0));
        assert!(weather.trend().is_some());
        let told = ride(&mut weather, 5_000..5_006, |_| (99_000.0, 20.0, 100.0));
        assert_eq!(told, []);
        assert_eq!(weather.trend(), None);
    }

    #[test]
    fn sea_level_pressure_undoes_the_altitude() {
        let sea = sea_level_centi_pa(pressure_centi_pa(5_450), 5_450);
        assert!(sea.abs_diff(10_132_500) < 2_000, "{sea}");
    }
}
