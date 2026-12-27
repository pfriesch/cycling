//! Saved locations and POIs from the bike computer's `/api/places`.
use crate::{arg, Tornante};
use exact_data_seam::{Answer, DataError, Outcome, Value};
use serde_json::Value as Json;

impl Tornante {
    pub(crate) fn places_answer(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.body(outcome).map_err(DataError::Unavailable)?;
        let doc: Json = serde_json::from_str(&raw)
            .map_err(|e| DataError::Unavailable(format!("saved places did not read: {e}")))?;
        let mut places = Vec::new();
        for place in doc["places"].as_array().into_iter().flatten() {
            places.push(Value::record(vec![
                Value::Number(place["index"].as_u64().unwrap_or(0) as f64),
                Value::str(place["name"].as_str().unwrap_or("")),
                Value::Number(place["lat_e7"].as_i64().unwrap_or(0) as f64),
                Value::Number(place["lon_e7"].as_i64().unwrap_or(0) as f64),
                Value::Number(place["kind"].as_u64().unwrap_or(0) as f64),
            ]));
        }
        Ok(Answer::Now(Value::record(vec![Value::list(places)])))
    }

    pub(crate) fn save_place(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let name = arg(args, 0);
        let lat = arg(args, 1);
        let lon = arg(args, 2);
        let kind = arg(args, 3);
        if name.is_empty() || name.len() > 24 || lat.parse::<i32>().is_err() || lon.parse::<i32>().is_err() {
            return Err(DataError::Unavailable("That saved place is not valid".into()));
        }
        let kind = match kind.as_str() {
            "water" => "water",
            "food" => "food",
            "repair" => "repair",
            "other" => "other",
            _ => "saved",
        };
        let path = format!(
            "/api/places?name={}&lat_e7={lat}&lon_e7={lon}&kind={kind}",
            percent_encode(&name)
        );
        self.exchange("PUT", &path, b"", 0, 15_000)
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn use_place(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let index = value_index(args);
        if index.parse::<usize>().is_err() {
            return Err(DataError::Unavailable("That saved place is not valid".into()));
        }
        let path = format!("/api/places/route?index={index}");
        self.exchange("POST", &path, b"", 0, 15_000)
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn delete_place(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let index = value_index(args);
        if index.parse::<usize>().is_err() {
            return Err(DataError::Unavailable("That saved place is not valid".into()));
        }
        let path = format!("/api/places?index={index}");
        self.exchange("DELETE", &path, b"", 0, 15_000)
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn place_settle(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
        let reply = crate::device::response(&raw).map_err(DataError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            Ok(Answer::Now(Value::record(vec![
                Value::Bool(true),
                Value::str("Saved place updated"),
            ])))
        } else {
            let why = serde_json::from_str::<Json>(reply.body)
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_string))
                .unwrap_or_else(|| format!("{}", reply.status));
            Err(DataError::Unavailable(format!(
                "The bike computer refused that saved place ({why})."
            )))
        }
    }
}

fn value_index(args: &[Value]) -> String {
    args.get(0).map_or_else(String::new, |value| {
        value
            .as_str()
            .map(str::to_string)
            .or_else(|| value.as_number().map(|number| format!("{number:.0}")))
            .unwrap_or_default()
    })
}

fn percent_encode(input: &str) -> String {
    let mut out = String::new();
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}
