//! What Strava's API says about a segment, as the record the bike computer
//! keeps (`apps/tornante-domain/src/kept/segments.rs` reads it): its line
//! thinned to the points the record holds, and when the rider's best effort
//! passed each.
use serde_json::Value as Json;

/// What the bike computer keeps.
pub const SEGMENTS: usize = 12;
const POINTS: usize = 128;
const NAME: usize = 32;
/// Straight lines between the kept points stay this close to the segment.
const CLOSE_M: f64 = 2.0;
/// A metre of height counts as this many aside, so the profile keeps its shape.
const HEIGHT_WEIGHS: f64 = 3.0;
/// The most between two points: the record writes a step as an i16 of 1e-6
/// degrees, which near the poles is few metres of longitude.
const APART_M: f64 = 1_000.0;

/// A starred segment, before its line is known.
#[derive(Clone, Debug, PartialEq)]
pub struct Starred {
    pub id: u64,
    pub name: String,
    pub best_s: Option<u32>,
}

/// One place along a segment.
#[derive(Clone, Copy, Debug)]
struct Place {
    lat: f64,
    lon: f64,
    along_m: f64,
    altitude_m: f64,
}

/// The rides of `GET /segments/starred`, as many as the bike computer keeps.
pub fn starred(answer: &Json) -> Result<Vec<Starred>, String> {
    let list = answer.as_array().ok_or("Strava's starred segments did not read")?;
    let ride = |s: &&Json| s["activity_type"].as_str().is_none_or(|kind| kind.ends_with("Ride"));
    let read = |s: &Json| {
        let effort = &s["athlete_pr_effort"];
        let best = [&effort["pr_elapsed_time"], &effort["elapsed_time"], &s["pr_time"]].into_iter().find_map(seconds);
        Some(Starred { id: s["id"].as_u64()?, name: s["name"].as_str()?.trim().to_string(), best_s: best })
    };
    Ok(list.iter().filter(ride).filter_map(read).take(SEGMENTS).collect())
}

fn seconds(value: &Json) -> Option<u32> {
    value.as_f64().filter(|&s| s >= 1.0 && s < 1e6).map(|s| s.round() as u32)
}

/// The rider's fastest of `GET /segment_efforts`: its id and seconds.
pub fn fastest(answer: &Json) -> Option<(u64, u32)> {
    let efforts = answer.as_array()?.iter();
    efforts.filter_map(|e| Some((e["id"].as_u64()?, seconds(&e["elapsed_time"])?))).min_by_key(|e| e.1)
}

/// The numbers of the stream `key`, from an answer keyed by type.
fn stream(answer: &Json, key: &str) -> Vec<f64> {
    answer[key]["data"].as_array().map_or_else(Vec::new, |data| data.iter().filter_map(Json::as_f64).collect())
}

fn line(answer: &Json) -> Result<Vec<Place>, String> {
    let latlng = answer["latlng"]["data"].as_array().ok_or("has no line")?;
    let (distance, altitude) = (stream(answer, "distance"), stream(answer, "altitude"));
    let first = distance.first().copied().unwrap_or(0.0);
    let mut places: Vec<Place> = Vec::with_capacity(latlng.len());
    for (i, at) in latlng.iter().enumerate() {
        let (Some(lat), Some(lon), Some(along)) = (at[0].as_f64(), at[1].as_f64(), distance.get(i)) else {
            return Err("has a line that did not read".into());
        };
        let place = Place { lat, lon, along_m: along - first, altitude_m: altitude.get(i).copied().unwrap_or(0.0) };
        if places.last().is_none_or(|last| place.along_m > last.along_m) {
            places.push(place);
        }
    }
    if places.len() < 2 { Err("has no line".into()) } else { Ok(places) }
}

/// How far `at` is from the straight between `a` and `b`, height included.
fn off(at: &Place, a: &Place, b: &Place) -> f64 {
    const DEGREE_M: f64 = 111_195.0;
    let east = DEGREE_M * at.lat.to_radians().cos();
    let place = |p: &Place| ((p.lon - at.lon) * east, (p.lat - at.lat) * DEGREE_M);
    let (a_m, b_m) = (place(a), place(b));
    let (dx, dy) = (b_m.0 - a_m.0, b_m.1 - a_m.1);
    let square = dx * dx + dy * dy;
    let share = if square > 0.0 { (-(a_m.0 * dx + a_m.1 * dy) / square).clamp(0.0, 1.0) } else { 0.0 };
    let aside = (a_m.0 + dx * share).hypot(a_m.1 + dy * share);
    let run = (at.along_m - a.along_m) / (b.along_m - a.along_m);
    let height = a.altitude_m + (b.altitude_m - a.altitude_m) * run - at.altitude_m;
    aside.max(height.abs() * HEIGHT_WEIGHS)
}

/// The places to keep: the ends, then always the one farthest from the line
/// kept so far, until the line is close or full.
fn thinned(places: &[Place]) -> Result<Vec<Place>, String> {
    let farthest = |from: usize, to: usize| {
        let found = (from + 1..to).map(|i| (off(&places[i], &places[from], &places[to]), i));
        let long = places[to].along_m - places[from].along_m > APART_M;
        let (far, at) = found.max_by(|a, b| a.0.total_cmp(&b.0))?;
        // Halve what is too long for one step first, bends and straights alike.
        Some(if long { (f64::MAX, (from + to) / 2) } else { (far, at) })
    };
    let last = places.len() - 1;
    let mut legs = vec![(0, last, farthest(0, last))];
    while legs.len() + 1 < POINTS {
        let score = |leg: &(usize, usize, Option<(f64, usize)>)| leg.2.map_or(0.0, |f| f.0);
        let Some(worst) = (0..legs.len()).max_by(|&a, &b| score(&legs[a]).total_cmp(&score(&legs[b]))) else { break };
        let (from, to, Some((far, at))) = legs[worst] else { break };
        if far <= CLOSE_M {
            break;
        }
        legs[worst] = (from, at, farthest(from, at));
        legs.push((at, to, farthest(at, to)));
    }
    let mut kept: Vec<usize> = legs.iter().map(|leg| leg.0).chain([last]).collect();
    kept.sort_unstable();
    let kept: Vec<Place> = kept.into_iter().map(|i| places[i]).collect();
    if kept.windows(2).any(|p| p[1].along_m - p[0].along_m > 2.0 * APART_M) {
        return Err("is too long for the bike computer".into());
    }
    Ok(kept)
}

/// The seconds into an effort at each share of its way, from its streams;
/// none when they do not tell.
fn splits(effort: &Json, best_s: u32, shares: &[f64]) -> Option<Vec<u16>> {
    let (time, distance) = (stream(effort, "time"), stream(effort, "distance"));
    if time.len() != distance.len() || time.len() < 2 || best_s > u32::from(u16::MAX) {
        return None;
    }
    let (t0, d0) = (time[0], distance[0]);
    let (took, way) = (time[time.len() - 1] - t0, distance[distance.len() - 1] - d0);
    if took <= 0.0 || way <= 0.0 {
        return None;
    }
    let mut before = 0u16;
    let passed = shares.iter().map(|share| {
        // Standing at the start line is no split; the device wants a zero.
        if *share <= 0.0 {
            return 0;
        }
        let at = d0 + share * way;
        let after = distance.partition_point(|&d| d < at).clamp(1, distance.len() - 1);
        let (a, b) = (after - 1, after);
        let run = distance[b] - distance[a];
        let into = if run > 0.0 { ((at - distance[a]) / run).clamp(0.0, 1.0) } else { 1.0 };
        let s = (time[a] + (time[b] - time[a]) * into - t0) / took * f64::from(best_s);
        before = before.max(s.round() as u16).min(best_s as u16);
        before
    });
    Some(passed.collect())
}

/// The record of `segment`: `streams` is its line, `effort` the streams of
/// the effort that took `best_s`, where they are known.
pub fn record(segment: &Starred, streams: &Json, effort: Option<&Json>) -> Result<Vec<u8>, String> {
    let places = line(streams).and_then(|line| thinned(&line)).map_err(|why| format!("{} {why}", segment.name))?;
    let length = places[places.len() - 1].along_m;
    let shares: Vec<f64> = places.iter().map(|p| p.along_m / length).collect();
    let best_s = segment.best_s.unwrap_or(0);
    let passed = effort.filter(|_| best_s > 0).and_then(|effort| splits(effort, best_s, &shares));

    let name = named(&segment.name);
    let micro = |degrees: f64| (degrees * 1e6).round() as i32;
    let mut out = b"VSEG\x01".to_vec();
    out.extend([u8::from(passed.is_some()), places.len() as u8, name.len() as u8]);
    out.extend(name.as_bytes());
    out.resize(40, 0);
    out.extend(segment.id.to_le_bytes());
    let mut before = (micro(places[0].lat), micro(places[0].lon));
    out.extend(before.0.to_le_bytes());
    out.extend(before.1.to_le_bytes());
    out.extend(best_s.to_le_bytes());
    out.extend([0; 4]);
    for (i, place) in places.iter().enumerate() {
        let here = (micro(place.lat), micro(place.lon));
        for step in [here.0 - before.0, here.1 - before.1] {
            let step = i16::try_from(step).map_err(|_| format!("{} has a gap in its line", segment.name))?;
            out.extend(step.to_le_bytes());
        }
        out.extend(((place.altitude_m * 10.0).round() as i16).to_le_bytes());
        out.extend(passed.as_ref().map_or(0, |passed| passed[i]).to_le_bytes());
        before = here;
    }
    out.extend(crc32(&out).to_le_bytes());
    Ok(out)
}

/// The name cut between characters to what the record holds.
fn named(name: &str) -> &str {
    let end = (0..=NAME.min(name.len())).rev().find(|&end| name.is_char_boundary(end)).unwrap_or(0);
    if end == 0 { "Segment" } else { &name[..end] }
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| if crc & 1 == 1 { crc >> 1 ^ 0xEDB8_8320 } else { crc >> 1 })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A kilometre north with a bend east halfway, a place every 10 m.
    fn streams() -> Json {
        let at = |i: i32| {
            let (north, east) = (i.min(50), (i - 50).max(0));
            json!([48.0 + f64::from(north) * 1e-4 * 0.9, 11.0 + f64::from(east) * 1.34e-4])
        };
        json!({
            "latlng": { "data": (0..=100).map(at).collect::<Vec<_>>() },
            "distance": { "data": (0..=100).map(|i| f64::from(i) * 10.0).collect::<Vec<_>>() },
            "altitude": { "data": (0..=100).map(|i| 500.0 + f64::from(i) * 0.5).collect::<Vec<_>>() },
        })
    }

    fn hill(best_s: Option<u32>) -> Starred {
        Starred { id: 5_000_000_123, name: "Côte du Vieux Moulin".into(), best_s }
    }

    #[test]
    fn rides_among_the_starred_segments_are_read() {
        let answer = json!([
            { "id": 1, "name": " Hill ", "activity_type": "Ride", "athlete_pr_effort": { "pr_elapsed_time": 151 } },
            { "id": 2, "name": "Track", "activity_type": "Run" },
            { "id": 3, "name": "New", "activity_type": "Ride", "athlete_pr_effort": null },
        ]);
        let one = Starred { id: 1, name: "Hill".into(), best_s: Some(151) };
        assert_eq!(starred(&answer).unwrap(), [one, Starred { id: 3, name: "New".into(), best_s: None }]);
        assert!(starred(&json!({ "message": "no" })).is_err());
        assert_eq!(fastest(&json!([{ "id": 8, "elapsed_time": 160 }, { "id": 9, "elapsed_time": 151 }])), Some((9, 151)));
        assert_eq!(fastest(&Json::Null), None);
    }

    /// The device's own test reads these bytes back (`kept/segments/tests.rs`).
    #[test]
    fn a_segment_is_written_as_the_device_reads_it() {
        let effort = json!({ "time": { "data": [1000, 1100, 1150] }, "distance": { "data": [70.0, 570.0, 1070.0] } });
        let bytes = record(&hill(Some(150)), &streams(), Some(&effort)).unwrap();
        let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, include_str!("../../../tornante-domain/src/kept/segments/from_phone.hex").trim());
    }

    #[test]
    fn an_effort_that_stands_at_the_start_begins_at_zero() {
        let effort = json!({ "time": { "data": [0, 3, 60, 150] }, "distance": { "data": [0.0, 0.0, 200.0, 445.0] } });
        let passed = splits(&effort, 150, &[0.0, 0.5, 1.0]).unwrap();
        assert_eq!((passed[0], passed[2]), (0, 150));
    }

    #[test]
    fn a_line_of_many_bends_keeps_as_many_points_as_fit() {
        let bend = |i: i32| json!([48.0 + f64::from(i) * 1e-5, 11.0 + f64::from(i % 7) * 1e-4]);
        let line = json!({
            "latlng": { "data": (0..2000).map(bend).collect::<Vec<_>>() },
            "distance": { "data": (0..2000).map(|i| f64::from(i) * 9.0).collect::<Vec<_>>() },
        });
        let bytes = record(&hill(None), &line, None).unwrap();
        assert_eq!((bytes[5], usize::from(bytes[6])), (0, POINTS));
        assert_eq!(bytes.len(), 64 + 8 * POINTS + 4);
    }

    #[test]
    fn a_long_straight_keeps_points_a_step_can_reach() {
        let line = json!({
            "latlng": { "data": (0..=800).map(|i| json!([60.0, 11.0 + f64::from(i) * 1.8e-4])).collect::<Vec<_>>() },
            "distance": { "data": (0..=800).map(|i| f64::from(i) * 10.0).collect::<Vec<_>>() },
        });
        let bytes = record(&hill(None), &line, None).unwrap();
        assert!((9..=20).contains(&bytes[6]), "{}", bytes[6]);
    }

    #[test]
    fn a_segment_without_a_line_is_refused() {
        assert!(record(&hill(None), &Json::Null, None).unwrap_err().contains("no line"));
    }
}
