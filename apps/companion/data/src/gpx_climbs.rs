//! Route-wide climbs from a GPX course's elevation samples.
//!
//! This is the companion's bounded ClimbPro extractor: it reads track/route
//! points, follows elevation gain and emits up to eight climbs with a
//! category. It is deliberately approximate and never replaces the ride's
//! own barometric climb detector.

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlannedClimb {
    pub(crate) name: String,
    pub(crate) lat_e7: i32,
    pub(crate) lon_e7: i32,
    pub(crate) length_m: u16,
    pub(crate) gain_m: u16,
    pub(crate) category: u8,
}

const LIMIT: usize = 8;
const MIN_GAIN: f64 = 80.0;
const END_DROP: f64 = 20.0;

pub(crate) fn climbs(gpx: &[u8]) -> Vec<PlannedClimb> {
    let text = String::from_utf8_lossy(gpx);
    let mut points: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut at = 0;
    while let Some(open) = find_point(&text, at) {
        let tag_end = text[open..].find('>').map(|n| open + n + 1).unwrap_or(text.len());
        let tag = &text[open..tag_end];
        let Some(lat) = attr(tag, "lat") else {
            at = tag_end;
            continue;
        };
        let Some(lon) = attr(tag, "lon") else {
            at = tag_end;
            continue;
        };
        let close = if text[open..].starts_with("<trkpt") {
            "</trkpt>"
        } else {
            "</rtept>"
        };
        let end = text[tag_end..]
            .find(close)
            .map(|n| tag_end + n)
            .unwrap_or(text.len());
        let ele = text[tag_end..end]
            .find("<ele>")
            .and_then(|start| {
                let start = tag_end + start + 5;
                text[start..end]
                    .find("</ele>")
                    .map(|n| &text[start..start + n])
            })
            .and_then(|value| value.trim().parse::<f64>().ok());
        if let Some(ele) = ele {
            let along = points
                .last()
                .map_or(0.0, |last| last.3 + metres(last.0, last.1, lat, lon));
            points.push((lat, lon, ele, along));
        }
        at = (end + close.len()).min(text.len());
    }
    if points.len() < 2 {
        return Vec::new();
    }
    // A simple climb detector: start at a local low, close after a 20 m drop
    // from the highest point. Every closed span is scored once, then the
    // biggest climbs are kept in route order.
    let mut found: Vec<(usize, PlannedClimb)> = Vec::new();
    let mut start = 0usize;
    let mut high = 0usize;
    for index in 1..points.len() {
        let low = points[start].2;
        let highest = points[high].2;
        if points[index].2 <= low {
            start = index;
            high = index;
        } else if points[index].2 > highest {
            high = index;
        }
        let gain = points[high].2 - points[start].2;
        let drop = points[high].2 - points[index].2;
        if gain >= MIN_GAIN && drop >= END_DROP {
            if let Some(climb) = close(&points, start, high) {
                found.push((found.len(), climb));
            }
            start = index;
            high = index;
        }
    }
    if let Some(climb) = close(&points, start, high) {
        found.push((found.len(), climb));
    }
    found.sort_by(|a, b| b.1.gain_m.cmp(&a.1.gain_m));
    found.truncate(LIMIT);
    found.sort_by_key(|entry| entry.0);
    found
        .into_iter()
        .enumerate()
        .map(|(index, (_, mut climb))| {
            climb.name = format!("CLIMB {}", index + 1);
            climb
        })
        .collect()
}

/// Turn a low-to-top span into a climb, choosing the foot that scores
/// the most gain squared per metre of road, which leaves out a flat approach,
/// and rejecting gentle slopes.
fn close(points: &[(f64, f64, f64, f64)], start: usize, high: usize) -> Option<PlannedClimb> {
    let top = points[high].2;
    let mut foot = None;
    let mut best = 0.0;
    for index in start..=high {
        let length = points[high].3 - points[index].3;
        if length <= 0.0 {
            continue;
        }
        let gain = top - points[index].2;
        let score = gain * gain / length;
        if foot.is_none() || score > best {
            best = score;
            foot = Some(index);
        }
    }
    let foot = foot?;
    let gain = top - points[foot].2;
    let length = points[high].3 - points[foot].3;
    if gain < MIN_GAIN || gain / length < 0.03 {
        return None;
    }
    let lat = (points[foot].0 * 10_000_000.0).round() as i32;
    let lon = (points[foot].1 * 10_000_000.0).round() as i32;
    let length_m = length.round().clamp(0.0, f64::from(u16::MAX)) as u16;
    let gain_m = gain.round().clamp(0.0, f64::from(u16::MAX)) as u16;
    let category = if gain >= 640.0 {
        5
    } else if gain >= 480.0 {
        4
    } else if gain >= 320.0 {
        3
    } else if gain >= 160.0 {
        2
    } else {
        1
    };
    Some(PlannedClimb {
        name: String::new(),
        lat_e7: lat,
        lon_e7: lon,
        length_m,
        gain_m,
        category,
    })
}

/// The next point's tag from `at` on. One pass over the tags: looking for
/// each kind on its own would read to the end of the file for every point.
fn find_point(text: &str, at: usize) -> Option<usize> {
    let mut from = at.min(text.len());
    while let Some(open) = text[from..].find('<').map(|n| from + n) {
        let tag = &text[open..];
        if tag.starts_with("<trkpt") || tag.starts_with("<rtept") {
            return Some(open);
        }
        from = open + 1;
    }
    None
}

fn attr(tag: &str, name: &str) -> Option<f64> {
    let start = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let end = tag[start..].find('"')?;
    tag[start..start + end].parse::<f64>().ok()
}

fn metres(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const R: f64 = 6_371_000.0;
    let dlat = (lat2 - lat1).to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    2.0 * R * a.sqrt().asin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gpx_climb_becomes_a_categorised_plan() {
        let mut gpx = String::from("<gpx><trk>");
        for index in 0..40 {
            let lat = -33.45 + f64::from(index) * 0.0001;
            let ele = 400.0 + f64::from(index) * 3.0;
            gpx.push_str(&format!("<trkpt lat=\"{lat}\" lon=\"-70.66\"><ele>{ele}</ele></trkpt>\n"));
        }
        gpx.push_str("</trk></gpx>");
        let climbs = climbs(gpx.as_bytes());
        assert!(!climbs.is_empty());
        assert!(climbs[0].gain_m >= 80);
    }

    fn gpx_of(points: &[(f64, f64, f64)]) -> Vec<u8> {
        let mut gpx = String::from("<gpx><trk><trkseg>");
        for &(lat, lon, ele) in points {
            gpx.push_str(&format!(
                "<trkpt lat=\"{lat}\" lon=\"{lon}\"><ele>{ele}</ele></trkpt>\n"
            ));
        }
        gpx.push_str("</trkseg></trk></gpx>");
        gpx.into_bytes()
    }

    #[test]
    fn a_hairpin_climbs_length_runs_along_the_road() {
        let mut points = vec![(-33.45, -70.66, 400.0)];
        let mut lat = -33.45;
        let mut lon = -70.66;
        for step in 1..=20 {
            match step % 4 {
                1 => lat += 0.0005,
                2 => lon += 0.0005,
                3 => lat -= 0.0005,
                _ => lon -= 0.0005,
            }
            points.push((lat, lon, 400.0 + step as f64 * 10.0));
        }
        points.push((lat, lon, 570.0));
        let climbs = climbs(&gpx_of(&points));
        assert_eq!(climbs.len(), 1);
        assert_eq!(climbs[0].gain_m, 200);
        assert!(
            climbs[0].length_m > 800,
            "length along the road, not the straight line: {}",
            climbs[0].length_m
        );
    }

    #[test]
    fn a_flat_approach_is_not_part_of_the_climb() {
        let lat0 = -33.45;
        let lon = -70.66;
        let mut points = Vec::new();
        for index in 0..=135 {
            points.push((lat0 + index as f64 * 0.001, lon, 400.0));
        }
        for index in 1..=45 {
            points.push((
                lat0 + (135 + index) as f64 * 0.001,
                lon,
                400.0 + index as f64 * (300.0 / 45.0),
            ));
        }
        points.push((lat0 + 181.0 * 0.001, lon, 670.0));
        let climbs = climbs(&gpx_of(&points));
        assert_eq!(climbs.len(), 1);
        let climb = &climbs[0];
        assert!((295..=305).contains(&climb.gain_m), "gain {}", climb.gain_m);
        assert!(
            (4900..=5100).contains(&climb.length_m),
            "length {}",
            climb.length_m
        );
        let foot = ((lat0 + 135.0 * 0.001) * 10_000_000.0).round() as i32;
        assert_eq!(climb.lat_e7, foot);
    }

    #[test]
    fn a_long_gentle_drift_is_not_a_climb() {
        let lat0 = -33.45;
        let lon = -70.66;
        let mut points = Vec::new();
        for index in 0..=180 {
            points.push((
                lat0 + index as f64 * 0.001,
                lon,
                400.0 + index as f64 * 1.1,
            ));
        }
        let top = points.last().unwrap().2;
        points.push((lat0 + 181.0 * 0.001, lon, top - 30.0));
        assert!(climbs(&gpx_of(&points)).is_empty());
    }

    #[test]
    fn ten_climbs_keep_the_eight_biggest_in_route_order() {
        let gains = [
            100.0, 110.0, 120.0, 130.0, 140.0, 150.0, 160.0, 170.0, 180.0, 190.0,
        ];
        let mut points = vec![(-33.0, -70.0, 400.0)];
        let mut lat = -33.0;
        let mut ele = 400.0;
        for gain in gains {
            let low = ele;
            for step in 1..=10 {
                lat += 0.001;
                ele = low + gain * step as f64 / 10.0;
                points.push((lat, -70.0, ele));
            }
            lat += 0.001;
            ele = low + gain - 30.0;
            points.push((lat, -70.0, ele));
        }
        let climbs = climbs(&gpx_of(&points));
        assert_eq!(climbs.len(), 8);
        let kept: Vec<u16> = climbs.iter().map(|c| c.gain_m).collect();
        assert_eq!(kept, [120, 130, 140, 150, 160, 170, 180, 190]);
        let names: Vec<&str> = climbs.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "CLIMB 1", "CLIMB 2", "CLIMB 3", "CLIMB 4", "CLIMB 5", "CLIMB 6", "CLIMB 7",
                "CLIMB 8"
            ]
        );
    }

    #[test]
    fn a_thirty_metre_dip_between_two_climbs_makes_two() {
        let mut points = vec![(-33.0, -70.0, 400.0)];
        let mut lat = -33.0;
        let mut ele = 400.0;
        for _ in 0..2 {
            let low = ele;
            for step in 1..=10 {
                lat += 0.001;
                ele = low + step as f64 * 10.0;
                points.push((lat, -70.0, ele));
            }
            lat += 0.001;
            ele = low + 70.0;
            points.push((lat, -70.0, ele));
        }
        let climbs = climbs(&gpx_of(&points));
        assert_eq!(climbs.len(), 2);
        assert_eq!(climbs[0].gain_m, 100);
        assert_eq!(climbs[1].gain_m, 100);
    }

    #[test]
    fn a_gpx_without_elevations_has_no_climbs() {
        let gpx = "<gpx><trk><trkseg><trkpt lat=\"48.1\" lon=\"11.5\"/><trkpt lat=\"48.1001\" lon=\"11.5\"/></trkseg></trk></gpx>";
        assert!(climbs(gpx.as_bytes()).is_empty());
    }
}
