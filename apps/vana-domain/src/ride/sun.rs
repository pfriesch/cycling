//! Sunrise and sunset for a day at the last known position.
//!
//! The NOAA solar calculator's low-accuracy equations (Meeus), as the
//! c606-oss firmware uses for its Sunrise, Sunset and Sunset in fields. Good
//! to about a minute; polar days and nights have no rise or set time. Last
//! light is the end of civil twilight, with the sun 6 degrees down: past it a
//! road without lamps is dark.

use libm::{acos, asin, cos, fmod, round, sin, tan};

const DEG: f64 = core::f64::consts::PI / 180.0;
const RAD: f64 = 180.0 / core::f64::consts::PI;
const DAY: i64 = 86_400;
const HOUR: i64 = 3_600;

/// No local minute: polar day or night, or no position yet.
pub const NO_TIME: u16 = u16::MAX;

/// Today's sunrise and sunset as local minutes after midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sun {
    pub rise: u16,
    pub set: u16,
    /// Last light; before `set` where it falls after midnight.
    pub dusk: u16,
}

impl Default for Sun {
    fn default() -> Self {
        Self::NONE
    }
}

impl Sun {
    pub const NONE: Self = Self {
        rise: NO_TIME,
        set: NO_TIME,
        dusk: NO_TIME,
    };

    pub const fn sunrise(self) -> Option<u16> {
        if self.rise != NO_TIME {
            Some(self.rise)
        } else {
            None
        }
    }

    pub const fn sunset(self) -> Option<u16> {
        if self.set != NO_TIME {
            Some(self.set)
        } else {
            None
        }
    }
}

impl Sun {
    /// None where it never gets dark.
    pub const fn last_light(self) -> Option<u16> {
        if self.dusk != NO_TIME {
            Some(self.dusk)
        } else {
            None
        }
    }
}

/// Floor division for negative offsets near the epoch.
fn floor_div(a: i64, b: i64) -> i64 {
    if a >= 0 { a / b } else { (a - b + 1) / b }
}

/// Sunrise and sunset for the local calendar day holding `now_utc_s`, at
/// `lat_e7`/`lon_e7` (degrees times 10^7) and the zone's `offset_s` east of
/// UTC.
pub fn today(now_utc_s: u64, offset_s: i64, lat_e7: i32, lon_e7: i32) -> Sun {
    if !(-900_000_000..=900_000_000).contains(&lat_e7)
        || !(-1_800_000_000..=1_800_000_000).contains(&lon_e7)
    {
        return Sun::NONE;
    }
    let lat = f64::from(lat_e7) / 1e7;
    let lon = f64::from(lon_e7) / 1e7;
    let local_day = floor_div(now_utc_s as i64 + offset_s, DAY);
    // The UTC day holding local noon is the one the solar equations use.
    let local_noon_utc = local_day * DAY + 12 * HOUR - offset_s;
    let Some(Times { rise, set, dusk }) = times(local_noon_utc, lat, lon) else {
        return Sun::NONE;
    };
    Sun {
        rise: local_minute(rise, offset_s),
        set: local_minute(set, offset_s),
        dusk: dusk.map_or(NO_TIME, |dusk| local_minute(dusk, offset_s)),
    }
}

fn local_minute(unix_s: i64, offset_s: i64) -> u16 {
    ((unix_s + offset_s).rem_euclid(DAY) / 60) as u16
}

/// UTC seconds.
struct Times {
    rise: i64,
    set: i64,
    dusk: Option<i64>,
}

/// The sun's times for the UTC day holding `day_unix`, or none for a polar
/// day or night.
fn times(day_unix: i64, lat: f64, lon: f64) -> Option<Times> {
    let utc_midnight = floor_div(day_unix, DAY) * DAY;
    // Julian centuries since J2000 at 12:00 UTC of that day.
    let jd = (utc_midnight as f64 + 43_200.0) / 86_400.0 + 2_440_587.5;
    let t = (jd - 2_451_545.0) / 36_525.0;

    let l0 = fmod(280.46646 + t * (36_000.769_83 + t * 0.0003032), 360.0);
    let m = 357.52911 + t * (35_999.050_29 - 0.0001537 * t);
    let e = 0.016708634 - t * (0.000042037 + 0.0000001267 * t);
    let mr = m * DEG;
    let c = sin(mr) * (1.914602 - t * (0.004817 + 0.000014 * t))
        + sin(2.0 * mr) * (0.019993 - 0.000101 * t)
        + sin(3.0 * mr) * 0.000289;
    let omega = (125.04 - 1934.136 * t) * DEG;
    let lambda = (l0 + c - 0.00569 - 0.00478 * sin(omega)) * DEG;
    let eps0 = 23.0 + (26.0 + (21.448 - t * (46.815 + t * (0.00059 - t * 0.001813))) / 60.0) / 60.0;
    let eps = (eps0 + 0.00256 * cos(omega)) * DEG;
    let decl = asin(sin(eps) * sin(lambda));

    let y = tan(eps / 2.0) * tan(eps / 2.0);
    let l0r = l0 * DEG;
    let eot = 4.0
        * RAD
        * (y * sin(2.0 * l0r) - 2.0 * e * sin(mr) + 4.0 * e * y * sin(mr) * cos(2.0 * l0r)
            - 0.5 * y * y * sin(4.0 * l0r)
            - 1.25 * e * e * sin(2.0 * mr));

    let phi = lat * DEG;
    let denominator = cos(phi) * cos(decl);
    if denominator == 0.0 {
        return None;
    }
    let above = sin(phi) * sin(decl);
    let hour_angle = |zenith: f64| {
        let cos_ha = (cos(zenith * DEG) - above) / denominator;
        (cos_ha > -1.0 && cos_ha < 1.0).then(|| acos(cos_ha) * RAD)
    };
    // 90.833 degrees: refraction and the solar radius.
    let ha = hour_angle(90.833)?;
    let noon_min = 720.0 - 4.0 * lon - eot;
    let at = |ha: f64| utc_midnight + round((noon_min + ha * 4.0) * 60.0) as i64;
    Some(Times {
        rise: at(-ha),
        set: at(ha),
        dusk: hour_angle(96.0).map(at),
    })
}

/// Minutes left until `set` (local minutes after midnight) from `now_minute`,
/// rounded up; none once the sun is down or there is no sunset today.
pub fn sunset_in(now_minute: u16, sun: Sun) -> Option<u16> {
    let set = sun.sunset()?;
    if now_minute < set {
        Some(set - now_minute)
    } else {
        None
    }
}

/// Minutes left until last light, past midnight too; none once it is dark
/// or where it never gets so.
pub fn last_light_in(now_minute: u16, sun: Sun) -> Option<u16> {
    let (rise, set, dusk) = (sun.sunrise()?, sun.sunset()?, sun.last_light()?);
    const DAY_MIN: u16 = 24 * 60;
    if now_minute == NO_TIME {
        return None;
    }
    let after_midnight = dusk < set;
    if now_minute < dusk && (after_midnight || now_minute >= rise) {
        Some(dusk - now_minute)
    } else if after_midnight && now_minute >= rise {
        Some(dusk + DAY_MIN - now_minute)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(year: i64, month: u8, day: u8) -> u64 {
        days_from_civil(year, month, day) as u64 * 86_400
    }

    fn days_from_civil(year: i64, month: u8, day: u8) -> i64 {
        let year = if month <= 2 { year - 1 } else { year };
        let era = year.div_euclid(400);
        let yoe = year.rem_euclid(400);
        let month = i64::from(month);
        let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    #[test]
    fn berlin_midsummer_matches_published_times() {
        // 2024-06-21: sunrise 02:43 UTC, sunset 19:33 UTC (CEST UTC+2).
        let sun = today(
            utc(2024, 6, 21) + 12 * 3_600,
            2 * 3_600,
            525_200_000,
            134_050_000,
        );
        assert!(
            (sun.sunrise().unwrap() as i32 - (4 * 60 + 43)).abs() <= 3,
            "{sun:?}"
        );
        assert!(
            (sun.sunset().unwrap() as i32 - (21 * 60 + 33)).abs() <= 3,
            "{sun:?}"
        );
    }

    #[test]
    fn berlin_midwinter_matches_published_times() {
        // 2024-12-21: sunrise 07:15 UTC, sunset 14:55 UTC (CET UTC+1).
        let sun = today(
            utc(2024, 12, 21) + 12 * 3_600,
            3_600,
            525_200_000,
            134_050_000,
        );
        assert!(
            (sun.sunrise().unwrap() as i32 - (8 * 60 + 15)).abs() <= 3,
            "{sun:?}"
        );
        assert!(
            (sun.sunset().unwrap() as i32 - (15 * 60 + 55)).abs() <= 3,
            "{sun:?}"
        );
    }

    #[test]
    fn the_equator_has_twelve_hour_days() {
        let sun = today(utc(2024, 3, 20) + 12 * 3_600, 0, 0, 0);
        let rise = sun.sunrise().unwrap();
        let set = sun.sunset().unwrap();
        // Refraction and the solar radius make an equinox day a few minutes
        // longer than twelve hours.
        assert!((set as i32 - rise as i32 - 12 * 60).abs() <= 10, "{sun:?}");
    }

    #[test]
    fn polar_day_and_night_have_no_times() {
        let day = today(utc(2024, 6, 21) + 12 * 3_600, 0, 780_000_000, 150_000_000);
        assert_eq!(day, Sun::NONE);
        let night = today(utc(2024, 12, 21) + 12 * 3_600, 0, 780_000_000, 150_000_000);
        assert_eq!(night, Sun::NONE);
    }

    #[test]
    fn damaged_positions_have_no_times() {
        assert_eq!(today(0, 0, 900_000_001, 0), Sun::NONE);
        assert_eq!(today(0, 0, 0, 1_800_000_001), Sun::NONE);
    }

    #[test]
    fn sunset_in_counts_down_to_the_set_time() {
        let sun = Sun {
            rise: 7 * 60,
            set: 18 * 60,
            dusk: 18 * 60 + 30,
        };
        assert_eq!(sunset_in(17 * 60, sun), Some(60));
        assert_eq!(sunset_in(18 * 60, sun), None);
        assert_eq!(sunset_in(19 * 60, sun), None);
        assert_eq!(sunset_in(12 * 60, Sun::NONE), None);
    }

    #[test]
    fn last_light_follows_sunset_by_the_twilight() {
        // Berlin on 2024-12-21: civil twilight ends 40 minutes after sunset.
        let day = utc(2024, 12, 21) + 12 * 3_600;
        let sun = today(day, 3_600, 525_200_000, 134_050_000);
        let twilight = sun.last_light().unwrap() - sun.sunset().unwrap();
        assert!((38..=43).contains(&twilight), "{sun:?}");
        // The equator's twilight is short.
        let sun = today(utc(2024, 3, 20) + 12 * 3_600, 0, 0, 0);
        let twilight = sun.last_light().unwrap() - sun.sunset().unwrap();
        assert!((20..=23).contains(&twilight), "{sun:?}");
    }

    #[test]
    fn a_northern_midsummer_sets_but_never_darkens() {
        let sun = today(
            utc(2024, 6, 21) + 12 * 3_600,
            2 * 3_600,
            635_000_000,
            100_000_000,
        );
        assert!(sun.sunset().is_some());
        assert_eq!(sun.last_light(), None);
    }

    #[test]
    fn last_light_counts_down_past_midnight_and_ends() {
        let sun = Sun {
            rise: 7 * 60,
            set: 18 * 60,
            dusk: 18 * 60 + 30,
        };
        assert_eq!(last_light_in(18 * 60, sun), Some(30));
        assert_eq!(last_light_in(18 * 60 + 30, sun), None);
        assert_eq!(last_light_in(3 * 60, sun), None, "before dawn");
        assert_eq!(last_light_in(NO_TIME, sun), None);
        let late = Sun {
            rise: 4 * 60,
            set: 23 * 60 + 10,
            dusk: 20,
        };
        assert_eq!(last_light_in(23 * 60 + 50, late), Some(30));
        assert_eq!(last_light_in(5, late), Some(15));
        assert_eq!(last_light_in(30, late), None);
    }
}
