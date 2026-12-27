//! Route-wide climb planning files from the bike computer's `/api/climbs`.
use crate::arg;
use crate::Tornante;
use exact_data_seam::{Answer, DataError, Outcome, Value};
use serde_json::Value as Json;

impl Tornante {
    pub(crate) fn climbs_answer(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.body(outcome).map_err(DataError::Unavailable)?;
        let doc: Json = serde_json::from_str(&raw)
            .map_err(|e| DataError::Unavailable(format!("climb plans did not read: {e}")))?;
        let mut climbs = Vec::new();
        for climb in doc["climbs"].as_array().into_iter().flatten() {
            climbs.push(Value::record(vec![
                Value::Number(climb["index"].as_u64().unwrap_or(0) as f64),
                Value::str(climb["name"].as_str().unwrap_or("")),
                Value::Number(climb["lat_e7"].as_i64().unwrap_or(0) as f64),
                Value::Number(climb["lon_e7"].as_i64().unwrap_or(0) as f64),
                Value::Number(climb["length_m"].as_u64().unwrap_or(0) as f64),
                Value::Number(climb["gain_m"].as_u64().unwrap_or(0) as f64),
                Value::Number(climb["category"].as_u64().unwrap_or(0) as f64),
            ]));
        }
        Ok(Answer::Now(Value::record(vec![Value::list(climbs)])))
    }

    pub(crate) fn save_climb(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let name = arg(args, 0);
        let lat = arg(args, 1);
        let lon = arg(args, 2);
        let length = arg(args, 3);
        let gain = arg(args, 4);
        let category = arg(args, 5);
        if name.is_empty()
            || name.len() > 24
            || lat.parse::<i32>().is_err()
            || lon.parse::<i32>().is_err()
            || length.parse::<u16>().is_err()
            || gain.parse::<u16>().is_err()
            || category.parse::<u8>().map_or(true, |value| value > 5)
        {
            return Err(DataError::Unavailable("That climb plan is not valid".into()));
        }
        let path = format!(
            "/api/climbs?name={}&lat_e7={lat}&lon_e7={lon}&length_m={length}&gain_m={gain}&category={category}",
            percent_encode(&name)
        );
        self.exchange("PUT", &path, b"", 0, 15_000)
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn delete_climb(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let index = value_index(args);
        if index.parse::<usize>().is_err() {
            return Err(DataError::Unavailable("That climb plan is not valid".into()));
        }
        let path = format!("/api/climbs?index={index}");
        self.exchange("DELETE", &path, b"", 0, 15_000)
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn use_climb(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let index = value_index(args);
        if index.parse::<usize>().is_err() {
            return Err(DataError::Unavailable("That climb plan is not valid".into()));
        }
        let path = format!("/api/climbs/route?index={index}");
        self.exchange("POST", &path, b"", 0, 15_000)
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn climb_settle(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
        let reply = crate::device::response(&raw).map_err(DataError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            Ok(Answer::Now(Value::record(vec![
                Value::Bool(true),
                Value::str("Climb plan updated"),
            ])))
        } else {
            let why = serde_json::from_str::<Json>(reply.body)
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_string))
                .unwrap_or_else(|| format!("{}", reply.status));
            Err(DataError::Unavailable(format!(
                "The bike computer refused that climb plan ({why})."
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

pub(crate) fn percent_encode(input: &str) -> String {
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
