//! The wind forecast the bike computer asks for: which places it named,
//! Apple Weather's answer for them (`modules/apple/WindForecast.swift`), and
//! the bytes `PUT /api/wind` takes (`apps/tornante-domain/src/ride/wind.rs` reads
//! them). The bike computer names places to a tenth of a degree, so Apple
//! never hears where the rider is closer than that.

use crate::device;
use serde::Deserialize;
use serde_json::{json, Value as Json};

/// What the device takes in one forecast.
const PLACES: usize = 8;
const HOURS: usize = 24;
const HOUR_S: i64 = 3600;

/// A latitude and a longitude, in degrees.
pub type Place = (f64, f64);

#[derive(Deserialize)]
struct Wanted {
    want: Vec<Place>,
}

/// The places `GET /api/wind` names; none while the forecast it has will do.
pub fn wanted(body: &str) -> Result<Vec<Place>, String> {
    let mut want = device::json::<Wanted>(body)?.want;
    want.retain(|(lat, lon)| lat.abs() <= 90.0 && lon.abs() <= 180.0);
    want.truncate(PLACES);
    Ok(want)
}

/// The Swift module's request for the wind at `places`.
pub fn ask(places: &[Place]) -> Vec<u8> {
    json!({ "op": "wind", "places": places, "hours": HOURS }).to_string().into_bytes()
}

#[derive(Deserialize)]
struct Answer {
    wind: Vec<Forecast>,
}

/// One place: when each hour begins, and its speed and gust in km/h and the
/// degrees the wind blows from.
#[derive(Deserialize)]
struct Forecast {
    times: Vec<i64>,
    hours: Vec<(f64, Option<f64>, f64)>,
}

impl Forecast {
    fn hours(&self) -> Vec<[u8; 3]> {
        let hours = self.hours.iter().take(self.times.len().min(HOURS));
        // `as u8` holds a storm at 255 km/h. Without a gust the wind is steady.
        hours.map(|&(speed, gust, from)| [speed.round() as u8, gust.unwrap_or(speed).round() as u8, (from * 256.0 / 360.0).round() as i64 as u8]).collect()
    }
}

/// The body of `PUT /api/wind`: the Swift module's `answer` for `places`.
pub fn encode(places: &[Place], answer: Json) -> Result<Vec<u8>, String> {
    let forecasts = serde_json::from_value::<Answer>(answer).map_err(|e| format!("the forecast did not read: {e}"))?.wind;
    if forecasts.len() != places.len() || places.is_empty() {
        return Err(format!("the forecast has {} places, not {}", forecasts.len(), places.len()));
    }
    let time = &forecasts[0].times;
    let first = *time.first().ok_or("the forecast has no hours")?;
    let hourly = first % HOUR_S == 0 && time.windows(2).all(|t| t[1] - t[0] == HOUR_S);
    if !hourly || forecasts.iter().any(|f| f.times != *time) {
        return Err("the forecast's hours are not whole hours in a row".into());
    }
    let from_h = u32::try_from(first / HOUR_S).map_err(|_| "the forecast starts before 1970")?;
    let winds: Vec<_> = forecasts.iter().map(Forecast::hours).collect();
    let hours = winds.iter().map(Vec::len).min().unwrap_or(0);
    if hours < 2 {
        return Err("the forecast is too short".into());
    }
    let mut out = b"WIND\x01".to_vec();
    out.extend(from_h.to_le_bytes());
    out.extend([hours as u8, places.len() as u8]);
    for ((lat, lon), wind) in places.iter().zip(&winds) {
        for degrees in [lat, lon] {
            out.extend(((degrees * 1e7).round() as i32).to_le_bytes());
        }
        out.extend(wind[..hours].iter().flatten());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FROM_S: i64 = 1_795_500_000;

    fn place(hours: Json) -> Json {
        let n = hours.as_array().unwrap().len() as i64;
        json!({ "times": (0..n).map(|h| FROM_S + h * HOUR_S).collect::<Vec<_>>(), "hours": hours })
    }

    fn bytes(places: &[Place], wind: Json) -> Result<Vec<u8>, String> {
        encode(places, json!({ "wind": wind }))
    }

    #[test]
    fn the_places_named_are_asked_for_and_nothing_else() {
        let want = wanted(r#"{"want":[[48.1,11.6],[-0.3,-179.9],[91.0,0.0]]}"#).unwrap();
        assert_eq!(want, [(48.1, 11.6), (-0.3, -179.9)], "a place off the globe is dropped");
        let asked: Json = serde_json::from_slice(&ask(&want)).unwrap();
        assert_eq!(asked, json!({ "op": "wind", "places": [[48.1, 11.6], [-0.3, -179.9]], "hours": 24 }));
        assert!(wanted(r#"{"want":[]}"#).unwrap().is_empty());
        assert!(wanted("{").is_err());
    }

    #[test]
    fn an_answer_encodes_as_the_device_reads_it() {
        let one = bytes(&[(48.1, 11.6)], json!([place(json!([[12.5, 31.4, 270], [300.0, null, 359.9]]))])).unwrap();
        let mut expected = b"WIND\x01".to_vec();
        expected.extend(((FROM_S / HOUR_S) as u32).to_le_bytes());
        expected.extend([2, 1]);
        expected.extend(481_000_000i32.to_le_bytes());
        expected.extend(116_000_000i32.to_le_bytes());
        // North is nought from either side.
        expected.extend([13, 31, 192, 255, 255, 0]);
        assert_eq!(one, expected);
        let day = place(json!(vec![[10, 20, 90]; 30]));
        let two = bytes(&[(48.1, 11.6), (48.4, 11.6)], json!([day, place(json!([[1, 2, 3], [1, 2, 3]]))]));
        assert!(two.is_err(), "the places have different hours");
        let two = bytes(&[(48.1, 11.6), (48.4, 11.6)], json!([day, day])).unwrap();
        assert_eq!(two.len(), 11 + 2 * (8 + 24 * 3), "no more hours than the device takes");
    }

    #[test]
    fn an_answer_that_does_not_fit_the_question_is_refused() {
        let places = [(48.1, 11.6), (48.4, 11.6)];
        let hours = json!([[1, 2, 3], [1, 2, 3]]);
        assert!(bytes(&places, json!([place(hours.clone())])).is_err(), "one place for two");
        assert!(bytes(&places[..1], json!([place(json!([[1, 2, 3]]))])).is_err(), "an hour is no span");
        assert!(bytes(&places[..1], json!([{ "times": [FROM_S, FROM_S + 2 * HOUR_S], "hours": hours }])).is_err(), "a gap");
        assert!(bytes(&places[..1], json!([place(json!([]))])).is_err());
        assert!(encode(&places, json!({})).is_err());
    }
}
