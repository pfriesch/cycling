//! The bike computer's `/api/status` reply, worded for the Device screen.

use crate::analytics::duration;
use crate::shapes::{Disk, Status};
use serde::Deserialize;
use serde_json::Value as Json;

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    device: String,
    #[serde(default)]
    firmware: String,
    #[serde(default)]
    serial: Option<String>,
    #[serde(default)]
    battery: Option<f64>,
    #[serde(default)]
    ftp: f64,
    #[serde(default)]
    lthr: f64,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    volatile: bool,
    #[serde(default)]
    indexing: bool,
    #[serde(default)]
    clear: Option<Json>,
    #[serde(default)]
    media: Vec<RawDisk>,
}

#[derive(Deserialize)]
struct RawDisk {
    #[serde(default)]
    medium: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    used_slots: f64,
    #[serde(default)]
    capacity_slots: f64,
    #[serde(default)]
    free_s: f64,
}

pub fn parse(body: &str) -> Result<Status, String> {
    let raw: Raw = serde_json::from_str(body)
        .map_err(|e| format!("the bike computer's status did not read: {e}"))?;
    let battery = raw.battery.filter(|b| b.is_finite());
    let clear = match raw.clear {
        Some(Json::String(s)) => s,
        _ => String::new(),
    };
    Ok(Status {
        device: if raw.device.is_empty() {
            "Tornante".into()
        } else {
            raw.device
        },
        firmware: raw.firmware,
        serial: raw.serial.unwrap_or_else(|| "Not reported".into()),
        battery: battery.unwrap_or(-1.0),
        battery_text: match battery {
            Some(b) => format!("{}%", b.round() as i64),
            None => "Not reported".into(),
        },
        ftp: raw.ftp,
        lthr: raw.lthr,
        mode: raw.mode,
        volatile: raw.volatile,
        indexing: raw.indexing,
        clear,
        media: raw
            .media
            .into_iter()
            .map(|m| Disk {
                name: m.medium,
                state: m.state,
                used: m.used_slots,
                capacity: m.capacity_slots,
                free: if m.free_s > 0.0 {
                    duration(m.free_s)
                } else {
                    "–".into()
                },
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_battery_identity_and_media() {
        let status = parse(r#"{"device":"Tornante C606","firmware":"0.1.0","battery":86,"ftp":250,"lthr":160,"mode":"bluetooth","volatile":true,"indexing":false,"clear":null,"media":[{"medium":"internal","state":"ok","used_slots":3,"capacity_slots":64,"free_s":3600}]}"#).unwrap();
        assert_eq!(status.device, "Tornante C606");
        assert_eq!(status.battery_text, "86%");
        assert_eq!(status.serial, "Not reported");
        assert_eq!(status.media.len(), 1);
        assert_eq!(status.media[0].free, "1:00:00");
        assert_eq!(status.clear, "");
    }

    #[test]
    fn missing_battery_is_not_reported() {
        let status = parse(r#"{"device":"Tornante","firmware":"1","battery":null,"ftp":0,"lthr":0,"mode":"bluetooth","volatile":false,"indexing":false,"clear":"cleared","media":[]}"#).unwrap();
        assert_eq!(status.battery_text, "Not reported");
        assert_eq!(status.clear, "cleared");
    }
}
