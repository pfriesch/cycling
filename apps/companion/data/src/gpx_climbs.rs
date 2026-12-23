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
            points.push((lat, lon, ele, 0.0));
        }
        at = (end + close.len()).min(text.len());
        if points.len() > 20_000 {
            break;
        }
    }
    if points.len() < 2 {
        return Vec::new();
    }
    let mut distance = 0.0;
    for pair in points.windows(2) {
        let (lat1, lon1, _, _) = pair[0];
        let (lat2, lon2, _, _) = pair[1];
        distance += metres(lat1, lon1, lat2, lon2);
    }
    let mut climbs = Vec::new();
    let mut gain_distance = 0.0;
    let mut total = 0.0;
    for index in 1..points.len() {
        total += metres(points[index - 1].0, points[index - 1].1, points[index].0, points[index].1);
        if points[index].2 - points[index - 1].2 >= MIN_GAIN - 1.0 {
            gain_distance += metres(points[index - 1].0, points[index - 1].1, points[index].0, points[index].1);
        }
        let _ = (distance, gain_distance);
    }
    // A simple bounded climb detector: start at a local low, close after a
    // 20 m drop from the highest point.
    let mut start = 0usize;
    let mut high = 0usize;
    let mut index = 1usize;
    while index < points.len() && climbs.len() < LIMIT {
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
            let lat = (points[start].0 * 10_000_000.0).round() as i32;
            let lon = (points[start].1 * 10_000_000.0).round() as i32;
            let length = metres(points[start].0, points[start].1, points[high].0, points[high].1)
                .round()
                .clamp(0.0, f64::from(u16::MAX)) as u16;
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
            climbs.push(PlannedClimb {
                name: format!("CLIMB {}", climbs.len() + 1),
                lat_e7: lat,
                lon_e7: lon,
                length_m: length,
                gain_m,
                category,
            });
            start = index;
            high = index;
        }
        let _ = total;
        index += 1;
    }
    if climbs.len() < LIMIT {
        let gain = points[high].2 - points[start].2;
        if gain >= MIN_GAIN && high > start {
            climbs.push(plan(&points, start, high, gain, climbs.len()));
        }
    }
    climbs
}

fn plan(points: &[(f64, f64, f64, f64)], start: usize, high: usize, gain: f64, index: usize) -> PlannedClimb {
    let lat = (points[start].0 * 10_000_000.0).round() as i32;
    let lon = (points[start].1 * 10_000_000.0).round() as i32;
    let length = metres(points[start].0, points[start].1, points[high].0, points[high].1)
        .round()
        .clamp(0.0, f64::from(u16::MAX)) as u16;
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
    PlannedClimb {
        name: format!("CLIMB {}", index + 1),
        lat_e7: lat,
        lon_e7: lon,
        length_m: length,
        gain_m,
        category,
    }
}

fn find_point(text: &str, at: usize) -> Option<usize> {
    let at = at.min(text.len());
    let a = text[at..].find("<trkpt");
    let b = text[at..].find("<rtept");
    match (a, b) {
        (Some(a), Some(b)) => Some(at + a.min(b)),
        (Some(a), None) => Some(at + a),
        (None, Some(b)) => Some(at + b),
        (None, None) => None,
    }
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
}
