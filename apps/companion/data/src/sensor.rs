//! Sensor management from the C606's `/api/sensors` routes.

use crate::shapes::{ContractValue, Nearby, NearbySensor, Outcome as Done, Sensor, Sensors};
use crate::{device, Tornante};
use exact_data_seam::{Answer, DataError, Outcome, Value};
use serde::Deserialize;

#[derive(Deserialize)]
struct SensorsDoc {
    #[serde(default)]
    searching: bool,
    #[serde(default)]
    calibration: Calibration,
    #[serde(default)]
    sensors: Vec<SensorDoc>,
}

#[derive(Deserialize, Default)]
struct Calibration {
    #[serde(default)]
    state: String,
    #[serde(default)]
    offset: Option<f64>,
    #[serde(default)]
    failure: Option<String>,
}

#[derive(Deserialize)]
struct SensorDoc {
    #[serde(rename = "type")]
    kind: f64,
    number: f64,
    transmission: f64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    active: bool,
    #[serde(default)]
    connection: String,
    #[serde(default)]
    battery: Option<String>,
    #[serde(default)]
    battery_mv: Option<f64>,
    #[serde(default)]
    manufacturer: Option<f64>,
    #[serde(default)]
    model: Option<f64>,
    #[serde(default)]
    reading: Option<f64>,
}

#[derive(Deserialize)]
struct NearbyDoc {
    #[serde(default)]
    searching: bool,
    #[serde(default)]
    sensors: Vec<NearbyDocSensor>,
}

#[derive(Deserialize)]
struct NearbyDocSensor {
    #[serde(rename = "type")]
    kind: f64,
    number: f64,
    transmission: f64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    rssi: f64,
    #[serde(default)]
    saved: bool,
}

pub fn parse_sensors(raw: &str) -> Result<Sensors, String> {
    let doc: SensorsDoc = serde_json::from_str(raw).map_err(|e| format!("sensors did not read: {e}"))?;
    Ok(Sensors {
        searching: doc.searching,
        calibration: doc.calibration.state,
        calibration_offset: doc.calibration.offset.unwrap_or(0.0),
        calibration_failure: doc.calibration.failure.unwrap_or_default(),
        sensors: doc
            .sensors
            .into_iter()
            .map(|s| Sensor {
                kind: s.kind,
                number: s.number,
                transmission: s.transmission,
                name: s.name,
                active: s.active,
                connection: s.connection,
                battery: s.battery.unwrap_or_default(),
                battery_mv: s.battery_mv.unwrap_or(0.0),
                manufacturer: s.manufacturer.unwrap_or(0.0),
                model: s.model.unwrap_or(0.0),
                reading: s.reading.unwrap_or(0.0),
            })
            .collect(),
    })
}

pub fn parse_nearby(raw: &str) -> Result<Nearby, String> {
    let doc: NearbyDoc = serde_json::from_str(raw).map_err(|e| format!("nearby sensors did not read: {e}"))?;
    Ok(Nearby {
        searching: doc.searching,
        sensors: doc
            .sensors
            .into_iter()
            .map(|s| NearbySensor {
                kind: s.kind,
                number: s.number,
                transmission: s.transmission,
                name: s.name,
                rssi: s.rssi,
                saved: s.saved,
            })
            .collect(),
    })
}

fn error(status: u16, body: &str) -> String {
    let code = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_string));
    match code.as_deref() {
        Some("ride") => "The bike computer is recording. Stop the ride first.".into(),
        Some("slots_full") => "The bike computer's sensor list is full.".into(),
        Some("sensor") => "That sensor is not saved on the bike computer.".into(),
        Some("power_meter") => "No active power meter is saved on the bike computer.".into(),
        Some("session") => "The phone session expired. Reconnect and try again.".into(),
        Some(other) => format!("The bike computer refused the sensor request ({other})."),
        None => format!("The bike computer answered {status} for the sensor request."),
    }
}

impl Tornante {
    pub(crate) fn sensors_answer(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.body(outcome).map_err(DataError::Unavailable)?;
        let sensors = parse_sensors(&raw).map_err(DataError::Unavailable)?;
        Ok(Answer::Now(sensors.to_value()))
    }

    pub(crate) fn nearby_answer(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.body(outcome).map_err(DataError::Unavailable)?;
        let nearby = parse_nearby(&raw).map_err(DataError::Unavailable)?;
        Ok(Answer::Now(nearby.to_value()))
    }

    pub(crate) fn sensor_request(&mut self, method: &str, path: &str) -> Result<Answer, DataError> {
        self.exchange(method, path, b"", 0, 15_000)
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn sensor_peer(&mut self, action: &str, args: &[Value]) -> Result<Answer, DataError> {
        let kind = args.first().and_then(Value::as_number).unwrap_or_default() as u64;
        let number = args.get(1).and_then(Value::as_number).unwrap_or_default() as u64;
        let transmission = args.get(2).and_then(Value::as_number).unwrap_or_default() as u64;
        if kind == 0 || number == 0 || transmission == 0 {
            return Err(DataError::Unavailable("That sensor identity is not valid".into()));
        }
        let path = format!(
            "/api/sensors/{action}?type={kind}&number={number}&transmission={transmission}"
        );
        self.exchange("POST", &path, b"", 0, 15_000)
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn sensor_settle(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
        let reply = device::response(&raw).map_err(DataError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            Ok(Answer::Now(Done { ok: true, text: "Sensors updated".into() }.to_value()))
        } else {
            Err(DataError::Unavailable(error(reply.status, reply.body)))
        }
    }
}
