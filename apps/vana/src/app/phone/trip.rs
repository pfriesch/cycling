//! `/api/trip`: the ride helpers from the phone. GET reports them as the
//! `TRIP` command does, in JSON; PUT sets those its query names, such as
//! `?sea_level=1018.2` from the phone's own weather, all or none.
use super::Runtime;
use crate::app::trip::Refused;
use core::fmt::Write;
use device_api::server::Request;

const NAMES: [(&str, &str); 6] = [
    ("sea_level", "SEA_LEVEL"),
    ("altitude", "ALTITUDE"),
    ("pacer", "PACER"),
    ("weather", "WEATHER"),
    ("sunset", "SUNSET"),
    ("wind", "WIND"),
];

impl Runtime {
    pub(super) fn trip_reply(&mut self, id: u32) {
        let mut pairs = heapless::String::<512>::new();
        let mut json = heapless::String::<704>::new();
        let written = self.trip_status(&mut pairs).is_ok() && {
            let mut separator = '{';
            let wrote = pairs
                .split(' ')
                .filter_map(|pair| pair.split_once('='))
                .all(|(key, value)| {
                    let quoted = match value {
                        "-" => write!(json, "{separator}\"{key}\":null"),
                        number if number.parse::<f32>().is_ok() => {
                            write!(json, "{separator}\"{key}\":{number}")
                        }
                        word => write!(json, "{separator}\"{key}\":\"{word}\""),
                    };
                    separator = ',';
                    quoted.is_ok()
                });
            wrote && json.push('}').is_ok()
        };
        if written {
            self.reply(id, 200, Some(json.as_str()));
        } else {
            self.reply(id, 500, Some(r#"{"error":"reply"}"#));
        }
    }

    pub(super) fn set_trip(&mut self, request: &Request) {
        let id = request.id;
        // Each value is checked by setting it; a refusal puts them all back.
        let before = self.trip.choices();
        let mut set = 0;
        let mut refused = None;
        for pair in request.query.as_str().split('&') {
            let known = pair.split_once('=').and_then(|(key, value)| {
                Some((NAMES.iter().find(|(name, _)| *name == key)?.1, value))
            });
            let Some((name, value)) = known else {
                refused = Some(Refused::Invalid);
                break;
            };
            let mut capitals = heapless::String::<12>::new();
            let fits = value
                .chars()
                .all(|letter| capitals.push(letter.to_ascii_uppercase()).is_ok());
            let result = if fits {
                self.trip.set(name, &capitals)
            } else {
                Err(Refused::Invalid)
            };
            if let Err(why) = result {
                refused = Some(why);
                break;
            }
            set += 1;
        }
        match refused {
            None if set > 0 => {
                self.display.redraw();
                self.trip_reply(id);
            }
            Some(Refused::NoReading) => {
                self.trip.restore(before);
                self.reply(id, 409, Some(r#"{"error":"no_reading"}"#));
            }
            None | Some(Refused::Invalid) => {
                self.trip.restore(before);
                self.reply(id, 400, Some(r#"{"error":"trip"}"#));
            }
        }
    }
}
