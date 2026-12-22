//! Where the sun stands over a place at a time: good to about a hundredth of
//! a degree, from the low-precision formulas of the Astronomical Almanac.

/// The sun's centre at sunrise and sunset, in degrees: refraction and the
/// disc's radius put its upper edge on the horizon.
pub const HORIZON_DEG: f64 = -0.833;

/// Seconds from the Unix epoch to J2000, 2000-01-01T12:00:00Z.
const J2000_UNIX_S: f64 = 946_728_000.0;

struct Position {
    declination: f64,
    right_ascension: f64,
    days: f64,
}

fn position(unix_s: f64) -> Position {
    let days = (unix_s - J2000_UNIX_S) / 86_400.0;
    let mean_longitude = 280.460 + 0.985_647_4 * days;
    let anomaly = (357.528 + 0.985_600_3 * days).to_radians();
    let longitude = (mean_longitude + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin()).to_radians();
    let obliquity = (23.439 - 0.000_000_4 * days).to_radians();
    Position {
        declination: (obliquity.sin() * longitude.sin()).asin(),
        right_ascension: (obliquity.cos() * longitude.sin()).atan2(longitude.cos()),
        days,
    }
}

/// Degrees between the equator and the sun, north positive.
pub fn declination(unix_s: f64) -> f64 {
    position(unix_s).declination.to_degrees()
}

/// Degrees above the horizon, without refraction.
pub fn elevation(latitude: f64, longitude: f64, unix_s: f64) -> f64 {
    let sun = position(unix_s);
    let sidereal = (280.460_618 + 360.985_647_366 * sun.days + longitude).to_radians();
    let hour_angle = sidereal - sun.right_ascension;
    let latitude = latitude.to_radians();
    (latitude.sin() * sun.declination.sin() + latitude.cos() * sun.declination.cos() * hour_angle.cos())
        .asin()
        .to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When the sun next crosses the horizon after `from`, to the minute.
    fn crossing(latitude: f64, longitude: f64, from: i64) -> i64 {
        let up = |minute: i64| elevation(latitude, longitude, (from + minute * 60) as f64) > HORIZON_DEG;
        (1..1440).find(|&minute| up(minute) != up(minute - 1)).unwrap()
    }

    #[test]
    fn the_sun_culminates_at_the_solstices_as_the_tilt_says() {
        // Greenwich, 21 June 2026 12:02 UTC and 21 December 2026 11:58 UTC.
        let (june, december) = (1_782_043_320.0, 1_797_854_280.0);
        assert!((elevation(51.4779, 0.0, june) - (90.0 - 51.4779 + 23.44)).abs() < 0.05);
        assert!((elevation(51.4779, 0.0, december) - (90.0 - 51.4779 - 23.44)).abs() < 0.05);
        assert!((declination(june) - 23.44).abs() < 0.02);
    }

    #[test]
    fn the_equinox_day_lasts_twelve_hours_and_the_refraction() {
        // 20 March 2026 on the equator, from 03:00 UTC: sunrise near 06:04, sunset near 18:11.
        let morning = 1_773_975_600;
        let sunrise = 180 + crossing(0.0, 0.0, morning);
        let sunset = sunrise + 60 + crossing(0.0, 0.0, morning + (sunrise - 180 + 60) * 60);
        assert!((sunrise - 364).abs() <= 2, "{sunrise}");
        assert!((sunset - 1091).abs() <= 2, "{sunset}");
    }
}
