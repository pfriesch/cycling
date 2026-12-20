//! Sensor management for the companion app: the saved sensors and their
//! live battery/connection state, a search, connecting/selecting a sensor,
//! forgetting one, and zeroing the active power meter. It sits over the
//! same `Runtime::request_sensor` and `Runtime::calibrate` paths the device's
//! sensor pages use, so the phone and the bike cannot disagree.

use super::{HEAD_GAP, Job, Runtime, TEXT, frame};
use crate::app::calibration::Phase;
use crate::screens::sensors::{Action, Selected, names};
use core::fmt::Write;
use device_api::ant::{Ant, Identity};
use device_api::server::{Method, Request};
use firmware_services::http::query_value;
use vana_domain::sensors::ant::device_type;

impl Runtime {
    pub(super) fn route_sensors(&mut self, request: &Request, ant: &mut impl Ant, now: u64) {
        let id = request.id;
        let path = request.path.as_str();
        let peer = identity(&request.query);
        if request.method == Method::Get && path == "/api/sensors" {
            self.sensors_reply(id, ant, now);
        } else if request.method == Method::Get && path == "/api/sensors/nearby" {
            self.nearby_reply(id, ant, now);
        } else if request.method == Method::Post && path == "/api/sensors/search" {
            self.request_search(ant, now);
            self.reply(id, 202, Some(r#"{"searching":true}"#));
        } else if request.method == Method::Delete && path == "/api/sensors/search" {
            self.cancel_search(ant, now);
            self.reply(id, 204, None);
        } else if request.method == Method::Post && path == "/api/sensors/connect" {
            let Some(peer) = peer else {
                return self.reply(id, 400, Some(r#"{"error":"sensor"}"#));
            };
            if !self.preferences.sensors.contains(peer) && self.preferences.sensors.is_full() {
                return self.reply(id, 409, Some(r#"{"error":"slots_full"}"#));
            }
            self.request_sensor(Action::Connect(peer), ant, now);
            self.reply(id, 204, None);
        } else if request.method == Method::Post && path == "/api/sensors/forget" {
            let Some(peer) = peer else {
                return self.reply(id, 400, Some(r#"{"error":"sensor"}"#));
            };
            if !self.preferences.sensors.contains(peer) {
                return self.reply(id, 404, Some(r#"{"error":"sensor"}"#));
            }
            self.request_sensor(Action::Forget(peer), ant, now);
            self.reply(id, 204, None);
        } else if request.method == Method::Post && path == "/api/sensors/calibrate" {
            if self.recorder_busy() {
                return self.reply(id, 409, Some(r#"{"error":"ride"}"#));
            }
            let Some((_, meter)) = self.preferences.sensors.active(device_type::POWER) else {
                return self.reply(id, 404, Some(r#"{"error":"power_meter"}"#));
            };
            self.calibrate(meter, ant, now);
            self.reply(id, 202, Some(r#"{"calibration":"requested"}"#));
        } else if path.starts_with("/api/sensors") {
            self.reply(id, 405, None);
        } else {
            self.reply(id, 404, Some(r#"{"error":"not_found"}"#));
        }
    }

    fn sensors_reply(&mut self, id: u32, ant: &mut impl Ant, now: u64) {
        let saved = self.preferences.sensors;
        let tiles = self.sensor_tiles(ant, now);
        let searching = self.discovery.searching();
        let (state, offset, failure) = match self.calibration {
            Phase::Idle => ("idle", None, None),
            Phase::Requested { .. } => ("requested", None, None),
            Phase::Waiting { .. } => ("waiting", None, None),
            Phase::Done { offset, .. } => ("done", Some(offset), None),
            Phase::Failed { failure, .. } => {
                use crate::app::calibration::Failure;
                (
                    "failed",
                    None,
                    Some(match failure {
                        Failure::WhileRiding => "while_riding",
                        Failure::NotConnected => "not_connected",
                        Failure::NotSent => "not_sent",
                        Failure::RadioStuck => "radio_stuck",
                        Failure::Rejected => "rejected",
                        Failure::TimedOut => "timed_out",
                    }),
                )
            }
        };
        let work = self.phone.w();
        let text = &mut work.text;
        text.clear();
        let _ = text.resize(HEAD_GAP, 0);
        let _ = write!(
            text,
            r#"{{"searching":{searching},"calibration":{{"state":"{state}","offset":"#
        );
        match offset {
            Some(offset) => {
                let _ = write!(text, "{offset}");
            }
            None => {
                let _ = text.extend_from_slice(b"null");
            }
        }
        let _ = text.extend_from_slice(br#","failure":"#);
        match failure {
            Some(failure) => {
                let _ = write!(text, r#""{failure}""#);
            }
            None => {
                let _ = text.extend_from_slice(b"null");
            }
        }
        let _ = text.extend_from_slice(br#"},"sensors":["#);
        let mut written = 0usize;
        for (slot, peer) in saved.peers() {
            let tile = tiles[slot];
            let mark = text.len();
            if written > 0 && text.push(b',').is_err() {
                text.truncate(mark);
                break;
            }
            if entry(text, peer, saved.is_active(slot), tile).is_err() || text.len() + 2 > TEXT {
                text.truncate(mark);
                break;
            }
            written += 1;
        }
        let _ = text.extend_from_slice(b"]}");
        frame(text, 200);
        work.job = Job::Text { id, at: 0 };
    }

    fn nearby_reply(&mut self, id: u32, ant: &mut impl Ant, now: u64) {
        let _ = now;
        let saved = self.preferences.sensors;
        let searching = self.discovery.searching();
        let found = ant.discoveries();
        let work = self.phone.w();
        let text = &mut work.text;
        text.clear();
        let _ = text.resize(HEAD_GAP, 0);
        let _ = write!(text, r#"{{"searching":{searching},"sensors":["#);
        let mut written = 0usize;
        for found in found.into_iter().flatten() {
            let mark = text.len();
            if written > 0 && text.push(b',').is_err() {
                text.truncate(mark);
                break;
            }
            let peer = found.identity;
            let name = names(peer.device_type).long;
            if write!(
                text,
                r#"{{"type":{},"number":{},"transmission":{},"name":"{name}","rssi":{},"saved":{}}}"#,
                peer.device_type,
                peer.device_number,
                peer.transmission_type,
                found.rssi,
                saved.contains(peer)
            )
            .is_err()
                || text.len() + 2 > TEXT
            {
                text.truncate(mark);
                break;
            }
            written += 1;
        }
        let _ = text.extend_from_slice(b"]}");
        frame(text, 200);
        work.job = Job::Text { id, at: 0 };
    }
}

fn identity(query: &str) -> Option<Identity> {
    let peer = Identity {
        device_type: query_value(query, "type")?.parse().ok()?,
        device_number: query_value(query, "number")?.parse().ok()?,
        transmission_type: query_value(query, "transmission")?.parse().ok()?,
    };
    (peer.device_type != 0 && peer.device_number != 0 && peer.transmission_type != 0).then_some(peer)
}

fn entry(
    text: &mut heapless::Vec<u8, TEXT>,
    peer: Identity,
    active: bool,
    tile: Option<Selected>,
) -> Result<(), ()> {
    write!(
        text,
        r#"{{"type":{},"number":{},"transmission":{},"name":"{}","active":{active},"connection":"{}","battery":"#,
        peer.device_type,
        peer.device_number,
        peer.transmission_type,
        names(peer.device_type).long,
        tile.map_or("saved", |tile| tile.connection.text()),
    )
    .map_err(drop)?;
    let battery = tile.and_then(|tile| tile.battery);
    match battery {
        Some(battery) => {
            write!(
                text,
                r#""{}","battery_mv":"#,
                battery.status.text()
            )
            .map_err(drop)?;
            match battery.millivolts {
                Some(mv) => write!(text, "{mv}").map_err(drop)?,
                None => text.extend_from_slice(b"null").map_err(drop)?,
            }
        }
        None => {
            text.extend_from_slice(b"null,\"battery_mv\":null").map_err(drop)?;
        }
    }
    let product = tile.map(|tile| tile.product).unwrap_or_default();
    text.extend_from_slice(b",\"manufacturer\":").map_err(drop)?;
    match product.manufacturer {
        Some(id) => write!(text, "{id}").map_err(drop)?,
        None => text.extend_from_slice(b"null").map_err(drop)?,
    }
    text.extend_from_slice(b",\"model\":").map_err(drop)?;
    match product.model {
        Some(id) => write!(text, "{id}").map_err(drop)?,
        None => text.extend_from_slice(b"null").map_err(drop)?,
    }
    let reading = tile.and_then(|tile| tile.reading);
    text.extend_from_slice(b",\"reading\":").map_err(drop)?;
    match reading {
        Some(value) => write!(text, "{value}").map_err(drop)?,
        None => text.extend_from_slice(b"null").map_err(drop)?,
    }
    text.extend_from_slice(b"}").map_err(drop)
}
