//! The ride story: the moments of one ride worth remembering, found in its
//! FIT file, so rides recorded before this existed have a story too. What a
//! ride has no sensor for is left out, never guessed.

use crate::fit::Rider;
use crate::shapes::{Highlight, Story};
use crate::sun;
use crate::surroundings::ride_light;
use crate::track::{camera, thinned, Track};

/// A climb gains at least this much, at this grade or more.
const CLIMB_M: f64 = 50.0;
const CLIMB_GRADE: f64 = 0.03;
/// A climb is over once the road has dropped this far from its top.
const CLIMB_DROP_M: f64 = 15.0;
const CLIMBS: usize = 5;

/// A sprint holds this multiple of FTP, or these watts without one, over 5 s.
const SPRINT_FTP: f64 = 2.5;
const SPRINT_W: f64 = 500.0;
const SPRINT_S: usize = 5;
/// Two efforts closer than this are one sprint.
const SPRINT_GAP_S: f64 = 20.0;
const SPRINTS: usize = 3;

const STOP_S: f64 = 180.0;
const LONG_STOP_S: f64 = 900.0;
/// Slower than this is standing, in km/h.
const STANDING: f64 = 2.0;

/// A rough stretch lasts this long, and survives this much smooth road.
const ROUGH_S: usize = 20;
const ROUGH_GAP: usize = 10;
const ROUGHS: usize = 4;

/// The busiest minutes are told once this many vehicles passed in them.
const TRAFFIC_S: f64 = 300.0;
const TRAFFIC: u32 = 5;

/// The sun is seen to cross the horizon between samples this close.
const HORIZON_GAP_S: f64 = 60.0;

struct Moment {
    at: usize,
    kind: &'static str,
    title: String,
    detail: String,
}

pub fn story(track: &Track, rider: Rider, tz_min: i64) -> Story {
    let mut moments = climbs(track);
    moments.extend(sprints(track, rider));
    moments.extend(stops(track));
    moments.extend(rough(track));
    moments.extend(potholes(track));
    moments.extend(traffic(track));
    moments.extend(horizon(track));
    moments.sort_by_key(|moment| moment.at);
    let places: Vec<(f64, f64)> = (0..track.len()).filter_map(|i| track.place(i)).collect();
    let (map_latitude, map_longitude, map_zoom) = camera(&places);
    Story {
        summary: summary(&moments),
        highlights: moments
            .into_iter()
            .enumerate()
            .map(|(n, moment)| {
                let place = track.near(moment.at);
                let (symbol, ink) = look(moment.kind);
                Highlight {
                    id: format!("{}-{n}", moment.kind),
                    kind: moment.kind.into(),
                    title: moment.title,
                    detail: moment.detail,
                    when: track.when(moment.at, tz_min),
                    symbol: symbol.into(),
                    ink: ink.into(),
                    placed: place.is_some(),
                    latitude: place.map_or(0.0, |p| p.0),
                    longitude: place.map_or(0.0, |p| p.1),
                }
            })
            .collect(),
        light: ride_light(track),
        route: if places.len() > 1 { thinned(&places, 300) } else { Vec::new() },
        map_latitude,
        map_longitude,
        map_zoom,
    }
}

fn look(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "climb" => ("symbol:sf/mountain.2.fill", "tornante.amber"),
        "sprint" => ("symbol:sf/bolt.fill", "tornante.power"),
        "stop" => ("symbol:sf/pause.circle.fill", "tornante.secondary"),
        "rough" => ("symbol:sf/road.lanes", "tornante.z7"),
        "pothole" => ("symbol:sf/exclamationmark.triangle.fill", "tornante.red"),
        "traffic" => ("symbol:sf/car.fill", "tornante.red"),
        "sunrise" => ("symbol:sf/sunrise.fill", "tornante.amber"),
        _ => ("symbol:sf/sunset.fill", "tornante.amber"),
    }
}

/// "2 climbs, 1 sprint and a sunset", in the order of [`SPOKEN`].
fn summary(moments: &[Moment]) -> String {
    const SPOKEN: [(&str, &str, &str); 8] = [
        ("climb", "1 climb", "climbs"),
        ("sprint", "1 sprint", "sprints"),
        ("stop", "1 stop", "stops"),
        ("rough", "1 rough road", "rough roads"),
        ("pothole", "potholes", ""),
        ("traffic", "a busy road", ""),
        ("sunrise", "a sunrise", "sunrises"),
        ("sunset", "a sunset", "sunsets"),
    ];
    let mut parts: Vec<String> = SPOKEN
        .iter()
        .filter_map(|&(kind, one, many)| match moments.iter().filter(|m| m.kind == kind).count() {
            0 => None,
            1 => Some(one.into()),
            n => Some(format!("{n} {many}")),
        })
        .collect();
    let Some(last) = parts.pop() else { return "A quiet ride: nothing stood out.".into() };
    let mut text = if parts.is_empty() { last } else { format!("{} and {last}", parts.join(", ")) };
    text[..1].make_ascii_uppercase();
    text
}

fn minutes(seconds: f64) -> String {
    let total = seconds.round() as u64;
    match (total / 3600, total / 60 % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) => format!("{hours} h {minutes:02}"),
    }
}

/// Seconds the rider rode between two samples, pauses left out.
fn ridden(track: &Track, from: usize, to: usize) -> f64 {
    track.fit.t[from..=to].windows(2).map(|t| t[1] - t[0]).filter(|step| *step <= 10.0).sum()
}

/// The part of `low..=high` that rises most above [`CLIMB_GRADE`].
fn steepest(track: &Track, known: &[(usize, f64)], low: usize, high: usize) -> Option<(usize, usize)> {
    let above = |k: usize| known[k].1 - CLIMB_GRADE * track.km[known[k].0] * 1000.0;
    let (mut foot, mut best) = (low, None);
    let mut most = 0.0;
    for k in low..=high {
        if above(k) < above(foot) {
            foot = k;
        }
        if above(k) - above(foot) > most {
            most = above(k) - above(foot);
            best = Some((foot, k));
        }
    }
    best
}

fn climbs(track: &Track) -> Vec<Moment> {
    let known: Vec<(usize, f64)> = (0..track.len()).map(|i| (i, track.fit.altitude[i])).filter(|(_, a)| a.is_finite()).collect();
    let Some(&first) = known.first() else { return Vec::new() };
    let mut found: Vec<(f64, Moment)> = Vec::new();
    let mut close = |low: usize, high: usize| {
        // A plateau between two climbs, or the flat before one, is neither.
        let mut spans = vec![(low, high)];
        while let Some((low, high)) = spans.pop() {
            let Some((foot, top)) = steepest(track, &known, low, high) else { continue };
            let gain = known[top].1 - known[foot].1;
            if gain < CLIMB_M {
                continue;
            }
            spans.extend([(low, foot), (top, high)]);
            let (from, to) = (known[foot].0, known[top].0);
            let length = (track.km[to] - track.km[from]) * 1000.0;
            let hours = ridden(track, from, to) / 3600.0;
            let mut detail = format!("{:.1} km at {:.1}%", length / 1000.0, gain / length * 100.0);
            if hours > 0.0 {
                detail.push_str(&format!(", {:.0} m/h", gain / hours));
            }
            found.push((gain, Moment { at: from, kind: "climb", title: format!("Climbed {gain:.0} m"), detail }));
        }
    };
    let (mut low, mut high) = (0, 0);
    let mut least = first.1;
    for k in 1..known.len() {
        let altitude = known[k].1;
        if altitude > known[high].1 {
            high = k;
        } else if known[high].1 - altitude >= CLIMB_DROP_M {
            close(low, high);
            (low, high, least) = (k, k, altitude);
        }
        if altitude < least {
            (low, high, least) = (k, k, altitude);
        }
    }
    close(low, high);
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().take(CLIMBS).map(|(_, moment)| moment).collect()
}

fn sprints(track: &Track, rider: Rider) -> Vec<Moment> {
    let power = &track.fit.power;
    let floor = if rider.ftp > 0.0 { rider.ftp * SPRINT_FTP } else { SPRINT_W };
    // Best 5 s, first and last sample of each effort.
    let mut efforts: Vec<(f64, usize, usize)> = Vec::new();
    for end in SPRINT_S..=power.len() {
        let from = end - SPRINT_S;
        if track.fit.t[end - 1] - track.fit.t[from] > 2.0 * SPRINT_S as f64 {
            continue;
        }
        let mean = power[from..end].iter().sum::<f64>() / SPRINT_S as f64;
        if mean.is_nan() || mean < floor {
            continue;
        }
        let t = &track.fit.t;
        match efforts.last_mut().filter(|(_, _, last)| from <= *last || t[from] - t[*last] <= SPRINT_GAP_S) {
            Some(effort) => *effort = (effort.0.max(mean), effort.1, end - 1),
            None => efforts.push((mean, from, end - 1)),
        }
    }
    efforts.sort_by(|a, b| b.0.total_cmp(&a.0));
    efforts
        .into_iter()
        .take(SPRINTS)
        .map(|(best, from, to)| {
            let top = track.fit.speed[from..=to].iter().copied().fold(f64::NAN, f64::max);
            let mut detail = format!("Best 5 s of a {:.0} s effort", track.fit.t[to] - track.fit.t[from] + 1.0);
            if top.is_finite() {
                detail.push_str(&format!(", up to {top:.0} km/h"));
            }
            Moment { at: from, kind: "sprint", title: format!("Sprint at {best:.0} W"), detail }
        })
        .collect()
}

fn stops(track: &Track) -> Vec<Moment> {
    let t = &track.fit.t;
    let mut found = Vec::new();
    let mut from: Option<usize> = None;
    for i in 1..track.len() {
        // A pause leaves no samples; without auto-pause the speed is zero.
        let standing = t[i] - t[i - 1] >= 30.0 || track.fit.speed[i] < STANDING;
        match (standing, from) {
            (true, None) => from = Some(i - 1),
            (false, Some(start)) => {
                found.push((start, t[i - 1] - t[start]));
                from = None;
            }
            _ => {}
        }
    }
    found
        .into_iter()
        .filter(|&(_, seconds)| seconds >= STOP_S)
        .map(|(at, seconds)| Moment {
            at,
            kind: "stop",
            title: format!("Stopped for {}", minutes(seconds)),
            detail: if seconds >= LONG_STOP_S { "Long enough for a coffee".into() } else { "A short break".into() },
        })
        .collect()
}

fn rough(track: &Track) -> Vec<Moment> {
    let road = &track.fit.road;
    // Kind, first and last sample.
    let mut runs: Vec<(u8, usize, usize)> = Vec::new();
    for (i, surface) in road.iter().enumerate().filter(|(_, s)| (1.0..=3.0).contains(*s)) {
        let surface = *surface as u8;
        match runs.last_mut().filter(|(kind, _, last)| *kind == surface && i - *last <= ROUGH_GAP) {
            Some(run) => run.2 = i,
            None => runs.push((surface, i, i)),
        }
    }
    let mut found: Vec<(f64, Moment)> = runs
        .into_iter()
        .filter(|(_, from, to)| to - from >= ROUGH_S)
        .map(|(surface, at, to)| {
            let km = track.km[to] - track.km[at];
            let title = match surface {
                2 => "Cobbles",
                3 => "Gravel",
                _ => "Rough road",
            };
            (km, Moment { at, kind: "rough", title: title.into(), detail: format!("{km:.1} km in {:.0} s", ridden(track, at, to)) })
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().take(ROUGHS).map(|(_, moment)| moment).collect()
}

/// The hardest pothole, with how many the ride hit.
fn potholes(track: &Track) -> Option<Moment> {
    let hits = || track.fit.pothole.iter().enumerate().filter(|(_, jolt)| **jolt > 0.0);
    let (at, jolt) = hits().max_by(|a, b| a.1.total_cmp(b.1))?;
    let detail = match hits().count() {
        1 => "The only one on this ride".into(),
        n => format!("The hardest of {n} on this ride"),
    };
    Some(Moment { at, kind: "pothole", title: format!("Pothole, {:.1} g", jolt / 4.0), detail })
}

/// The five minutes most vehicles passed in. The radar gives no vehicle an
/// identity, so one that turns off behind the rider counts as passing.
fn traffic(track: &Track) -> Option<Moment> {
    let t = &track.fit.t;
    let mut passes: Vec<(usize, u32)> = Vec::new();
    let mut before = f64::NAN;
    for (i, &now) in track.fit.vehicles.iter().enumerate() {
        if now < before {
            passes.push((i, (before - now) as u32));
        }
        before = now;
    }
    let total: u32 = passes.iter().map(|(_, n)| n).sum();
    let (mut first, mut inside) = (0, 0);
    let mut busiest: Option<(u32, usize)> = None;
    for &(i, n) in &passes {
        inside += n;
        while t[i] - t[passes[first].0] > TRAFFIC_S {
            inside -= passes[first].1;
            first += 1;
        }
        if busiest.is_none_or(|(most, _)| inside > most) {
            busiest = Some((inside, passes[first].0));
        }
    }
    let (most, at) = busiest.filter(|(most, _)| *most >= TRAFFIC)?;
    Some(Moment {
        at,
        kind: "traffic",
        title: format!("{most} vehicles in 5 minutes"),
        detail: match total {
            all if all == most => "All that passed on this ride".into(),
            all => format!("Of {all} on this ride"),
        },
    })
}

/// The sun coming up or going down during the ride.
fn horizon(track: &Track) -> Vec<Moment> {
    let mut found = Vec::new();
    let mut before: Option<(bool, f64)> = None;
    for i in 0..track.len() {
        let Some(up) = track.sun(i).map(|deg| deg > sun::HORIZON_DEG) else { continue };
        // Over a pause the rider may have seen it anywhere, or not at all.
        if before.is_some_and(|(before, t)| before != up && track.fit.t[i] - t <= HORIZON_GAP_S) {
            let (kind, title) = if up { ("sunrise", "Sunrise") } else { ("sunset", "Sunset") };
            found.push(Moment { at: i, kind, title: title.into(), detail: "On the road for it".into() });
        }
        before = Some((up, track.fit.t[i]));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::Fit;
    use crate::track::tests::northward;

    fn told(fit: &Fit, start: Option<i64>, ftp: f64) -> Story {
        story(&Track::new(fit, start), Rider { ftp, ..Rider::default() }, 120)
    }

    fn titles(story: &Story) -> Vec<&str> {
        story.highlights.iter().map(|h| h.title.as_str()).collect()
    }

    #[test]
    fn a_flat_ride_without_sensors_is_quiet() {
        let story = told(&northward(600), None, 0.0);
        assert!(story.highlights.is_empty());
        assert_eq!(story.summary, "A quiet ride: nothing stood out.");
        assert!(!story.light.has_light && story.route.len() > 1);
    }

    #[test]
    fn a_climb_starts_at_its_foot_and_a_long_false_flat_is_none() {
        let mut fit = northward(2400);
        // 2.5 km flat, 2.5 km at 6 %, then down again and 4 km at 1 %.
        fit.altitude = (0..2400)
            .map(|i| match i as f64 * 5.0 {
                m if m < 2_500.0 => 400.0,
                m if m < 5_000.0 => 400.0 + (m - 2_500.0) * 0.06,
                m if m < 7_500.0 => 550.0 - (m - 5_000.0) * 0.06,
                m => 400.0 + (m - 7_500.0) * 0.015,
            })
            .collect();
        let story = told(&fit, None, 0.0);
        assert_eq!(titles(&story), ["Climbed 150 m"]);
        assert_eq!(story.highlights[0].when, "2.5 km");
        assert!(story.highlights[0].detail.starts_with("2.5 km at 6"), "{}", story.highlights[0].detail);
        assert_eq!(story.summary, "1 climb");
    }

    #[test]
    fn a_sprint_is_measured_against_the_riders_ftp() {
        let mut fit = northward(600);
        fit.power = (0..600).map(|i| if (300..310).contains(&i) { 600.0 } else { 150.0 }).collect();
        let story = told(&fit, None, 200.0);
        assert_eq!(titles(&story), ["Sprint at 600 W"]);
        assert!(told(&fit, None, 300.0).highlights.is_empty());
    }

    #[test]
    fn a_pause_and_a_wait_are_stops_and_a_red_light_is_not() {
        let mut fit = northward(900);
        for t in &mut fit.t[300..] {
            *t += 1_500.0;
        }
        fit.speed[500..700].fill(0.0);
        fit.speed[800..860].fill(0.0);
        let story = told(&fit, None, 0.0);
        assert_eq!(titles(&story), ["Stopped for 25 min", "Stopped for 3 min"]);
        assert_eq!(story.highlights[0].detail, "Long enough for a coffee");
        assert_eq!(story.summary, "2 stops");
    }

    #[test]
    fn rough_roads_and_potholes_come_from_the_road_sensor() {
        let mut fit = northward(900);
        fit.road = (0..900).map(|i| if (100..300).contains(&i) && i % 7 != 0 { 2.0 } else { 0.0 }).collect();
        fit.pothole[400] = 8.0;
        fit.pothole[500] = 5.0;
        let story = told(&fit, None, 0.0);
        assert_eq!(titles(&story), ["Cobbles", "Pothole, 2.0 g"]);
        assert_eq!(story.highlights[1].detail, "The hardest of 2 on this ride");
        assert_eq!(story.summary, "1 rough road and potholes");
    }

    #[test]
    fn the_busiest_minutes_are_told_and_a_lost_radar_is_no_pass() {
        let mut fit = northward(1800);
        // A vehicle every 30 s from 600 s to 900 s, seen for 10 s each.
        fit.vehicles = (0..1800).map(|i| if (600..900).contains(&i) && i % 30 < 10 { 1.0 } else { 0.0 }).collect();
        let story = told(&fit, None, 0.0);
        assert_eq!(titles(&story), ["10 vehicles in 5 minutes"]);
        fit.vehicles = (0..1800).map(|i| if i % 30 < 10 { 1.0 } else { f64::NAN }).collect();
        assert!(told(&fit, None, 0.0).highlights.is_empty());
    }

    #[test]
    fn a_ride_through_sunset_has_its_moment_on_the_riders_clock() {
        // 21 June 2026 at 48° N 11° E: the sun sets near 21:17 in Munich.
        let story = told(&northward(3600), Some(1_782_039_600 + 8 * 3600 - 1200), 0.0);
        assert_eq!(titles(&story), ["Sunset"]);
        let when = &story.highlights[0].when;
        assert!(when.starts_with("21:1"), "{when}");
        assert!(story.highlights[0].placed);
        assert_eq!(story.summary, "A sunset");
    }
    #[test]
    fn flat_road_around_a_climb_does_not_hide_it() {
        let profile = |rise: std::ops::Range<f64>, grade: f64, drift: f64| {
            let mut fit = northward(4000);
            fit.altitude = (0..4000)
                .map(|i| {
                    let m = i as f64 * 5.0;
                    400.0 + (m.clamp(rise.start, rise.end) - rise.start) * grade + m * drift
                })
                .collect();
            told(&fit, None, 0.0)
        };
        let plateau = profile(0.0..5_000.0, 0.06, 0.001);
        assert_eq!(titles(&plateau), ["Climbed 305 m"]);
        let approach = profile(10_000.0..12_000.0, 0.08, 0.005);
        assert_eq!(titles(&approach), ["Climbed 170 m"]);
        assert_eq!(approach.highlights[0].when, "10.0 km");
    }

    #[test]
    fn two_climbs_with_a_plateau_between_are_two() {
        let mut fit = northward(2000);
        fit.altitude = (0..2000).map(|i| i as f64 * 5.0).map(|m| 400.0 + (m.min(2_000.0) + (m - 7_000.0).max(0.0)) * 0.06).collect();
        assert_eq!(titles(&told(&fit, None, 0.0)), ["Climbed 120 m", "Climbed 180 m"]);
    }

    #[test]
    fn a_pause_parts_two_sprints_and_hides_the_sunset_in_it() {
        let mut fit = northward(1200);
        fit.power = (0..1200).map(|i| if (590..610).contains(&i) { 700.0 } else { 150.0 }).collect();
        for t in &mut fit.t[600..] {
            *t += 7_200.0;
        }
        // The pause runs from about 20:27 to 22:27, over the sunset.
        let story = told(&fit, Some(1_782_039_600 + 7 * 3600 + 1020), 0.0);
        let mut seen = titles(&story);
        seen.sort();
        assert_eq!(seen, ["Sprint at 700 W", "Sprint at 700 W", "Stopped for 2 h 00"]);
    }
}
