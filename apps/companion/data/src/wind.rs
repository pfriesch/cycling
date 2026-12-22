//! The wind forecast the bike computer asks for: which places it named,
//! Open-Meteo's answer for them, and the bytes `PUT /api/wind` takes
//! (`apps/vana-domain/src/ride/wind.rs` reads them). The bike computer names
//! places to a tenth of a degree, so the forecast's server never hears where
//! the rider is closer than that.
//!
//! Weather data by Open-Meteo.com, CC BY 4.0.

use crate::device;
use serde::Deserialize;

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

pub fn url(places: &[Place]) -> String {
    let list = |of: fn(&Place) -> f64| places.iter().map(|p| format!("{:.1}", of(p))).collect::<Vec<_>>().join(",");
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}\
         &hourly=wind_speed_10m,wind_gusts_10m,wind_direction_10m&wind_speed_unit=kmh&timeformat=unixtime&forecast_hours={HOURS}",
        list(|p| p.0),
        list(|p| p.1),
    )
}

/// Open-Meteo answers one place with an object and several with a list.
#[derive(Deserialize)]
#[serde(untagged)]
enum Answer {
    Several(Vec<Forecast>),
    One(Forecast),
}

#[derive(Deserialize)]
struct Forecast {
    hourly: Hourly,
}

#[derive(Deserialize)]
struct Hourly {
    time: Vec<i64>,
    wind_speed_10m: Vec<Option<f64>>,
    wind_gusts_10m: Vec<Option<f64>>,
    wind_direction_10m: Vec<Option<f64>>,
}

impl Hourly {
    /// Speed, gust and where the wind comes from, up to the first hour that lacks one.
    fn hours(&self) -> Vec<[u8; 3]> {
        let speeds = self.wind_speed_10m.iter().zip(&self.wind_gusts_10m).zip(&self.wind_direction_10m);
        speeds
            .take(self.time.len().min(HOURS))
            .map_while(|((speed, gust), from)| {
                // `as u8` holds a storm at 255 km/h.
                Some([speed.as_ref()?.round() as u8, gust.as_ref()?.round() as u8, (from.as_ref()? * 256.0 / 360.0).round() as i64 as u8])
            })
            .collect()
    }
}

/// The body of `PUT /api/wind`: Open-Meteo's `answer` for `places`.
pub fn encode(places: &[Place], answer: &[u8]) -> Result<Vec<u8>, String> {
    let forecasts = match serde_json::from_slice(answer).map_err(|e| format!("the forecast did not read: {e}"))? {
        Answer::Several(list) => list,
        Answer::One(one) => vec![one],
    };
    if forecasts.len() != places.len() || places.is_empty() {
        return Err(format!("the forecast has {} places, not {}", forecasts.len(), places.len()));
    }
    let time = &forecasts[0].hourly.time;
    let first = *time.first().ok_or("the forecast has no hours")?;
    let hourly = first % HOUR_S == 0 && time.windows(2).all(|t| t[1] - t[0] == HOUR_S);
    if !hourly || forecasts.iter().any(|f| f.hourly.time != *time) {
        return Err("the forecast's hours are not whole hours in a row".into());
    }
    let from_h = u32::try_from(first / HOUR_S).map_err(|_| "the forecast starts before 1970")?;
    let winds: Vec<_> = forecasts.iter().map(|f| f.hourly.hours()).collect();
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
    use serde_json::{json, Value as Json};

    const FROM_S: i64 = 1_795_500_000;

    fn place(speeds: Json) -> Json {
        let n = speeds.as_array().unwrap().len() as i64;
        let time: Vec<i64> = (0..n).map(|h| FROM_S + h * HOUR_S).collect();
        json!({ "latitude": 48.12, "longitude": 11.58, "hourly_units": { "time": "unixtime" }, "hourly": {
            "time": time, "wind_speed_10m": speeds, "wind_gusts_10m": vec![31.4; n as usize], "wind_direction_10m": vec![270; n as usize],
        } })
    }

    fn bytes(places: &[Place], answer: Json) -> Result<Vec<u8>, String> {
        encode(places, answer.to_string().as_bytes())
    }

    #[test]
    fn the_places_named_are_asked_for_and_nothing_else() {
        let want = wanted(r#"{"want":[[48.1,11.6],[-0.3,-179.9],[91.0,0.0]]}"#).unwrap();
        assert_eq!(want, [(48.1, 11.6), (-0.3, -179.9)], "a place off the globe is dropped");
        assert_eq!(
            url(&want),
            "https://api.open-meteo.com/v1/forecast?latitude=48.1,-0.3&longitude=11.6,-179.9&hourly=wind_speed_10m,wind_gusts_10m,wind_direction_10m&wind_speed_unit=kmh&timeformat=unixtime&forecast_hours=24"
        );
        assert!(wanted(r#"{"want":[]}"#).unwrap().is_empty());
        assert!(wanted("{").is_err());
    }

    #[test]
    fn one_place_and_several_encode_as_the_device_reads_them() {
        let one = bytes(&[(48.1, 11.6)], place(json!([12.5, 300.0]))).unwrap();
        let mut expected = b"WIND\x01".to_vec();
        expected.extend(((FROM_S / HOUR_S) as u32).to_le_bytes());
        expected.extend([2, 1]);
        expected.extend(481_000_000i32.to_le_bytes());
        expected.extend(116_000_000i32.to_le_bytes());
        expected.extend([13, 31, 192, 255, 31, 192]);
        assert_eq!(one, expected);
        let two = bytes(&[(48.1, 11.6), (48.4, 11.6)], json!([place(json!([1, 2, 3])), place(json!([4, 5, 6]))])).unwrap();
        assert_eq!(two.len(), 11 + 2 * (8 + 3 * 3));
    }

    #[test]
    fn north_is_nought_from_either_side() {
        let mut answer = place(json!([1, 1]));
        answer["hourly"]["wind_direction_10m"] = json!([360, 359.9]);
        let out = bytes(&[(48.1, 11.6)], answer).unwrap();
        assert_eq!((out[21], out[24]), (0, 0));
    }

    #[test]
    fn hours_without_a_value_end_the_forecast() {
        assert_eq!(bytes(&[(48.1, 11.6)], place(json!([1, 2, null, 4]))).unwrap()[9], 2);
        assert!(bytes(&[(48.1, 11.6)], place(json!([1, null, 3]))).is_err());
    }

    #[test]
    fn an_answer_that_does_not_fit_the_question_is_refused() {
        let places = [(48.1, 11.6), (48.4, 11.6)];
        assert!(bytes(&places, place(json!([1, 2]))).is_err(), "one place for two");
        assert!(bytes(&places[..1], json!({ "error": true, "reason": "no" })).is_err());
        let mut gap = place(json!([1, 2]));
        gap["hourly"]["time"] = json!([FROM_S, FROM_S + 2 * HOUR_S]);
        assert!(bytes(&places[..1], gap).is_err());
        assert!(encode(&places, b"<html>").is_err());
    }
}
