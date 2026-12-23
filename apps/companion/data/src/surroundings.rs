//! One ride's light and temperature along its road.
//!
//! Neither reading is calibrated. The light sensor reports a unit of its own,
//! and the temperature is the bike computer's case, which the sun warms. So
//! daylight is judged against the ride itself: a sample is in the shade when
//! it saw well under what the open sky gave elsewhere on the ride, with the
//! sun as high as it stood then. Temperature is shown against the ride's
//! average. Only darkness has a fixed level, the one at which the bike
//! computer's automatic brightness is at its lowest.

use crate::shapes::{LightLine, RideLight};
use crate::track::{Frame, Track, JOIN_M};

/// `auto_brightness` in the firmware holds its minimum up to this reading.
const DARK: f64 = 20.0;
/// Under this share of the open sky's light is shade.
const SHADE: f64 = 0.4;
/// The sun is too low to throw a useful shadow below this, in degrees.
const DAY_DEG: f64 = 10.0;
/// End of civil twilight: past it only lamps light a road.
const NIGHT_DEG: f64 = -6.0;
/// Fewer daylight samples than this say nothing of the open sky.
const FEWEST: usize = 60;
/// Each reading is the median of this many seconds: a single leaf is no shade.
const SMOOTH: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Seen {
    Sun,
    Shade,
    Lit,
    Dark,
}

/// What each sample saw, or `None` in twilight, without a light reading or
/// without a place and a time.
pub fn seen(track: &Track) -> Vec<Option<Seen>> {
    judged(track).0
}

/// [`seen`], with what the open sky gave on this ride if it rode by day.
pub fn judged(track: &Track) -> (Vec<Option<Seen>>, Option<f64>) {
    let light = smooth(&track.fit.light);
    let sun: Vec<Option<f64>> = (0..track.len()).map(|i| track.sun(i).filter(|_| light[i].is_finite())).collect();
    // What the sensor would read with the sun overhead.
    let overhead = |i: usize| sun[i].filter(|&deg| deg >= DAY_DEG).map(|deg| light[i] / deg.to_radians().sin());
    let mut day: Vec<f64> = (0..track.len()).filter_map(overhead).collect();
    day.sort_by(f64::total_cmp);
    let open = (day.len() >= FEWEST).then(|| day[day.len() * 9 / 10]).filter(|&open| open > DARK);
    let seen = (0..track.len())
        .map(|i| match sun[i]? {
            deg if deg >= DAY_DEG => Some(if overhead(i)? < SHADE * open? { Seen::Shade } else { Seen::Sun }),
            deg if deg <= NIGHT_DEG => Some(if light[i] <= DARK { Seen::Dark } else { Seen::Lit }),
            _ => None,
        })
        .collect();
    (seen, open)
}

/// Whether a ride whose open sky gave `open` can tell shade from sun, when the
/// brightest ride gave `best`. One under thick cloud, or in a wood all the
/// way, saw no sun to judge by.
pub fn sunny(open: f64, best: f64) -> bool {
    open >= SHADE * best
}

fn smooth(values: &[f64]) -> Vec<f64> {
    (0..values.len())
        .map(|i| {
            let from = i.saturating_sub(SMOOTH / 2);
            let mut near: Vec<f64> = values[from..(i + SMOOTH / 2 + 1).min(values.len())].iter().copied().filter(|v| v.is_finite()).collect();
            near.sort_by(f64::total_cmp);
            near.get(near.len() / 2).copied().filter(|_| values[i].is_finite()).unwrap_or(f64::NAN)
        })
        .collect()
}

/// A line of the light map: its key, name, ink and whether it is dashed.
/// Night is dashed, so that a ride through dusk needs no third and fourth hue.
fn light_line(seen: Seen) -> (&'static str, &'static str, &'static str, bool) {
    match seen {
        Seen::Sun => ("sun", "In the sun", "tornante.amber", false),
        Seen::Shade => ("shade", "In the shade", "tornante.accent", false),
        Seen::Lit => ("lit", "Lit at night", "tornante.amber", true),
        Seen::Dark => ("dark", "Dark at night", "tornante.accent", true),
    }
}

/// Degrees from the ride's average where each temperature line begins.
const BANDS: [(&str, &str, &str, f64); 5] = [
    ("coldest", "3° or more cooler", "tornante.coldest", f64::NEG_INFINITY),
    ("cooler", "1–3° cooler", "tornante.cooler", -3.0),
    ("average", "Within 1°", "tornante.even", -1.0),
    ("warmer", "1–3° warmer", "tornante.warmer", 1.0),
    ("hottest", "3° or more warmer", "tornante.hottest", 3.0),
];

/// One stretch this long is compared for the coolest and warmest of a ride.
const STRETCH_KM: f64 = 1.0;

pub fn ride_light(track: &Track) -> RideLight {
    let seen = seen(track);
    let temperature = &track.fit.temperature;
    let frame = Frame::around((0..track.len()).filter_map(|i| track.place(i)));
    let order = [Seen::Sun, Seen::Shade, Seen::Lit, Seen::Dark];
    // Without a contrast, a ride in the sun and one under cloud look alike.
    let even = !seen.contains(&Some(Seen::Shade));
    let name = |seen| match light_line(seen) {
        (key, _, ink, dashed) if even && seen == Seen::Sun => (key, "Even daylight", ink, dashed),
        line => line,
    };
    let light = lines(track, frame.as_ref(), order.map(name), |i| {
        seen[i].and_then(|seen| order.iter().position(|&o| o == seen))
    });
    let mean = crate::fit::mean(temperature);
    let bands = lines(track, frame.as_ref(), BANDS.map(|(key, label, ink, _)| (key, label, ink, false)), |i| {
        let off = temperature[i] - mean;
        off.is_finite().then(|| BANDS.iter().rposition(|band| off >= band.3).unwrap_or(0))
    });
    let (coolest, warmest) = extremes(track);
    let stretch = |found: Option<(f64, usize)>| {
        found.map_or(String::new(), |(degrees, i)| format!("{degrees:.1} °C from km {:.1}", track.km[i]))
    };
    let read = track.fit.light.iter().chain(temperature).any(|v| v.is_finite());
    let note = match (light.is_empty() && bands.is_empty(), read, frame.is_some()) {
        (false, ..) => "",
        (_, false, _) => "This ride has no light or temperature readings. The bike computer records them from this version on.",
        (_, true, false) => "This ride has no position, so its light and temperature cannot be drawn.",
        (_, true, true) => "The sun was too low on this ride to tell shade from sun.",
    };
    RideLight {
        note: note.into(),
        has_light: !light.is_empty(),
        has_temperature: !bands.is_empty(),
        light,
        temperature: bands,
        average: if mean.is_finite() { format!("{mean:.1} °C") } else { "–".into() },
        coolest: stretch(coolest),
        warmest: stretch(warmest),
    }
}

/// The mean temperature of the coolest and the warmest kilometre, each with
/// the sample it begins at. A ride needs three to compare.
fn extremes(track: &Track) -> (Option<(f64, usize)>, Option<(f64, usize)>) {
    let temperature = &track.fit.temperature;
    let mut found: (Option<(f64, usize)>, Option<(f64, usize)>) = (None, None);
    if track.km.last().is_none_or(|&km| km < 3.0 * STRETCH_KM) {
        return found;
    }
    let (mut end, mut sum, mut count) = (0, 0.0, 0.0);
    for i in 0..track.len() {
        while end < track.len() && track.km[end] - track.km[i] < STRETCH_KM {
            if temperature[end].is_finite() {
                sum += temperature[end];
                count += 1.0;
            }
            end += 1;
        }
        if end == track.len() {
            break;
        }
        if count > 0.0 {
            let mean = sum / count;
            if found.0.is_none_or(|(least, _)| mean < least) {
                found.0 = Some((mean, i));
            }
            if found.1.is_none_or(|(most, _)| mean > most) {
                found.1 = Some((mean, i));
            }
        }
        if temperature[i].is_finite() {
            sum -= temperature[i];
            count -= 1.0;
        }
    }
    found
}

/// The road drawn as one path for each class `class` gives its samples, with
/// the share of the classed distance. A class the ride never had has no line.
fn lines<const N: usize>(
    track: &Track,
    frame: Option<&Frame>,
    names: [(&str, &str, &str, bool); N],
    class: impl Fn(usize) -> Option<usize>,
) -> Vec<LightLine> {
    let Some(frame) = frame else { return Vec::new() };
    let mut paths = vec![(String::new(), 0.0); N];
    let mut from: Option<(f64, f64)> = None;
    for i in 0..track.len() {
        let Some(here) = track.place(i) else { continue };
        let Some(last) = from else {
            from = Some(here);
            continue;
        };
        let step = crate::track::metres(last, here);
        // A picture this small shows nothing under ten metres.
        if step < 10.0 {
            continue;
        }
        from = Some(here);
        if let Some(class) = class(i).filter(|_| step <= JOIN_M) {
            frame.stroke(&mut paths[class].0, last, here);
            paths[class].1 += step;
        }
    }
    let total: f64 = paths.iter().map(|(_, metres)| metres).sum();
    names
        .iter()
        .zip(paths)
        .filter(|(_, (path, _))| !path.is_empty())
        .map(|(&(key, label, ink, dashed), (path, metres))| LightLine {
            key: key.into(),
            label: label.into(),
            ink: ink.into(),
            dashed,
            path,
            distance: format!("{:.1} km", metres / 1000.0),
            share: format!("{:.0}%", metres / total * 100.0),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::tests::northward;

    /// 21 June 2026, 11:00 UTC: the sun stands about 65° over 48° N 11° E.
    const NOON: i64 = 1_782_039_600;
    /// The same day at 22:00 UTC, well after dusk.
    const NIGHT: i64 = NOON + 11 * 3600;

    #[test]
    fn a_wood_on_a_sunny_ride_is_shade_and_the_sensor_scale_does_not_matter() {
        for scale in [1.0, 10.0] {
            let mut fit = northward(1200);
            fit.light = (0..1200).map(|i| scale * if (400..700).contains(&i) { 500.0 } else { 3_000.0 }).collect();
            let track = Track::new(&fit, Some(NOON));
            let seen = seen(&track);
            assert_eq!(seen[100], Some(Seen::Sun));
            assert_eq!(seen[550], Some(Seen::Shade));
            let light = ride_light(&track).light;
            let shares: Vec<_> = light.iter().map(|l| (l.key.as_str(), l.share.as_str(), l.dashed)).collect();
            assert_eq!(shares, [("sun", "75%", false), ("shade", "25%", false)]);
        }
    }

    #[test]
    fn a_leaf_over_the_sensor_is_no_shade() {
        let mut fit = northward(600);
        fit.light = vec![3_000.0; 600];
        fit.light[300] = 10.0;
        assert_eq!(seen(&Track::new(&fit, Some(NOON)))[300], Some(Seen::Sun));
    }

    #[test]
    fn night_is_lit_or_dark_and_twilight_is_neither() {
        let mut fit = northward(600);
        fit.light = (0..600).map(|i| if i < 300 { 60.0 } else { 3.0 }).collect();
        let night = seen(&Track::new(&fit, Some(NIGHT)));
        assert_eq!((night[100], night[500]), (Some(Seen::Lit), Some(Seen::Dark)));
        // Sunset is near 19:17 UTC.
        let dusk = seen(&Track::new(&fit, Some(NOON + 8 * 3600 + 1200)));
        assert!(dusk.iter().all(Option::is_none));
    }

    #[test]
    fn a_ride_without_a_clock_or_a_light_sensor_has_no_light() {
        let mut fit = northward(600);
        assert!(!ride_light(&Track::new(&fit, Some(NOON))).has_light);
        fit.light = vec![3_000.0; 600];
        let undated = ride_light(&Track::new(&fit, None));
        assert!(!undated.has_light && !undated.has_temperature);
    }

    #[test]
    fn a_cold_valley_shows_against_the_rides_average() {
        let mut fit = northward(1200);
        fit.temperature = (0..1200).map(|i| if (600..900).contains(&i) { 14.0 } else { 20.0 }).collect();
        let light = ride_light(&Track::new(&fit, None));
        assert_eq!(light.average, "18.5 °C");
        let bands: Vec<_> = light.temperature.iter().map(|l| (l.key.as_str(), l.share.as_str())).collect();
        assert_eq!(bands, [("coldest", "25%"), ("warmer", "75%")]);
        assert_eq!(light.coolest, "14.0 °C from km 3.0");
        assert!(light.warmest.starts_with("20.0 °C from km 0.0"));
    }
    #[test]
    fn a_ride_without_contrast_claims_no_sun() {
        let mut fit = northward(600);
        fit.light = vec![50.0; 600];
        let light = ride_light(&Track::new(&fit, Some(NOON)));
        assert_eq!(light.light[0].label, "Even daylight");
        assert_eq!(light.note, "");
    }

    #[test]
    fn the_note_tells_missing_readings_from_ones_that_cannot_be_drawn() {
        let note = |fit: &crate::fit::Fit, start| ride_light(&Track::new(fit, Some(start))).note;
        let mut fit = northward(600);
        assert!(note(&fit, NOON).contains("no light or temperature"));
        fit.light = vec![60.0; 600];
        assert!(note(&fit, NOON + 8 * 3600 + 1200).contains("too low"));
        fit.temperature = vec![15.0; 600];
        fit.lat = vec![f64::NAN; 600];
        assert!(note(&fit, NOON).contains("no position"));
    }
}
