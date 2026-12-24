//! Climb planning files for route-wide ClimbPro.
use super::super::Runtime;
use device_api::bulk::ReadWrite;
use device_api::server::Request;
use firmware_services::http::{decode_value, query_value};
use tornante_domain::kept::climbs;

impl Runtime {
    /// Whether the loaded route's own climb list is the one shown.
    pub(super) fn route_climbs_shown(&self) -> bool {
        self.track
            .as_deref()
            .is_some_and(|track| track.route_climbs_on)
    }

    pub(super) fn climbs_reply(&mut self, id: u32, bulk: &mut impl ReadWrite) {
        if !self.route_climbs_shown() && !self.ensure_climbs(bulk) {
            self.reply(id, 503, Some(r#"{"error":"storage"}"#));
            return;
        }
        let mut json = heapless::String::<1120>::new();
        let _ = json.push_str("{\"climbs\":[");
        let mut first = true;
        for index in 0..climbs::CAPACITY {
            append_climb(&mut json, self.climb_plan().get(index), index, &mut first);
        }
        let _ = json.push_str("]}");
        self.reply(id, 200, Some(json.as_str()));
    }

    pub(super) fn put_climb(&mut self, request: &Request, bulk: &mut impl ReadWrite) {
        let id = request.id;
        let query = request.query.as_str();
        if query_value(query, "index").is_some() && self.route_climbs_shown() {
            self.reply(id, 409, Some(r#"{"error":"route"}"#));
            return;
        }
        if !self.ensure_climbs(bulk) {
            self.reply(id, 503, Some(r#"{"error":"storage"}"#));
            return;
        }
        let Some(name) = query_value(query, "name") else {
            self.reply(id, 422, Some(r#"{"error":"name"}"#));
            return;
        };
        // One byte more than a name holds, so a longer one is refused.
        let mut decoded = [0; climbs::NAME_LEN + 1];
        let len = decode_value(name, &mut decoded);
        let name = core::str::from_utf8(&decoded[..len]).unwrap_or("");
        let lat = query_value(query, "lat_e7").and_then(|v| v.parse::<i32>().ok());
        let lon = query_value(query, "lon_e7").and_then(|v| v.parse::<i32>().ok());
        let length = query_value(query, "length_m").and_then(|v| v.parse::<u16>().ok());
        let gain = query_value(query, "gain_m").and_then(|v| v.parse::<u16>().ok());
        let category = query_value(query, "category").and_then(|v| v.parse::<u8>().ok());
        let (Some(lat), Some(lon), Some(length), Some(gain), Some(category)) =
            (lat, lon, length, gain, category)
        else {
            self.reply(id, 422, Some(r#"{"error":"climb"}"#));
            return;
        };
        let Some(climb) = climbs::Climb::new(name, lat, lon, length, gain, category) else {
            self.reply(id, 422, Some(r#"{"error":"climb"}"#));
            return;
        };
        let added = if let Some(index) = query_value(query, "index").and_then(|v| v.parse().ok()) {
            self.climbs.set(index, climb)
        } else {
            self.climbs.add(climb).is_some()
        };
        if !added {
            self.reply(id, 409, Some(r#"{"error":"full"}"#));
            return;
        }
        match climbs::save(bulk, &self.climbs) {
            Ok(()) => self.reply(id, 204, None),
            Err(_) => self.reply(id, 507, Some(r#"{"error":"storage"}"#)),
        }
    }

    pub(super) fn route_climb(&mut self, request: &Request, bulk: &mut impl ReadWrite) {
        let id = request.id;
        if !self.ensure_climbs(bulk) {
            self.reply(id, 503, Some(r#"{"error":"storage"}"#));
            return;
        }
        if self.ride.outing().is_none() {
            self.reply(id, 409, Some(r#"{"error":"ride"}"#));
            return;
        }
        let Some(index) = query_value(request.query.as_str(), "index")
            .and_then(|value| value.parse::<usize>().ok())
        else {
            self.reply(id, 422, Some(r#"{"error":"index"}"#));
            return;
        };
        let Some(climb) = self.climb_plan().get(index) else {
            self.reply(id, 404, Some(r#"{"error":"climb"}"#));
            return;
        };
        self.place_target = Some((climb.lat_e7, climb.lon_e7));
        self.reply(id, 204, None);
    }

    pub(super) fn delete_climb(&mut self, request: &Request, bulk: &mut impl ReadWrite) {
        let id = request.id;
        let query = request.query.as_str();
        if query_value(query, "index").is_some() && self.route_climbs_shown() {
            self.reply(id, 409, Some(r#"{"error":"route"}"#));
            return;
        }
        if !self.ensure_climbs(bulk) {
            self.reply(id, 503, Some(r#"{"error":"storage"}"#));
            return;
        }
        if let Some(index) = query_value(query, "index") {
            let Ok(index) = index.parse::<usize>() else {
                self.reply(id, 422, Some(r#"{"error":"index"}"#));
                return;
            };
            if self.climbs.remove(index).is_none() {
                self.reply(id, 404, Some(r#"{"error":"climb"}"#));
                return;
            }
        } else {
            self.climbs.clear();
        }
        match climbs::save(bulk, &self.climbs) {
            Ok(()) => self.reply(id, 204, None),
            Err(_) => self.reply(id, 507, Some(r#"{"error":"storage"}"#)),
        }
    }
}

fn append_climb<const N: usize>(
    json: &mut heapless::String<N>,
    climb: Option<climbs::Climb>,
    index: usize,
    first: &mut bool,
) {
    let Some(climb) = climb else {
        return;
    };
    if !*first {
        let _ = json.push(',');
    }
    *first = false;
    let _ = json.push_str("{\"index\":");
    push_number(json, index as i32);
    let _ = json.push_str(",\"name\":\"");
    let _ = json.push_str(climb.name());
    let _ = json.push_str("\",\"lat_e7\":");
    push_number(json, climb.lat_e7);
    let _ = json.push_str(",\"lon_e7\":");
    push_number(json, climb.lon_e7);
    let _ = json.push_str(",\"length_m\":");
    push_number(json, i32::from(climb.length_m));
    let _ = json.push_str(",\"gain_m\":");
    push_number(json, i32::from(climb.gain_m));
    let _ = json.push_str(",\"category\":");
    push_number(json, i32::from(climb.category));
    let _ = json.push('}');
}

fn push_number<const N: usize>(out: &mut heapless::String<N>, value: i32) {
    let mut buf = [0u8; 12];
    let negative = value < 0;
    let mut n = value.unsigned_abs();
    let mut at = buf.len();
    loop {
        at -= 1;
        buf[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    if negative {
        at -= 1;
        buf[at] = b'-';
    }
    if let Ok(text) = core::str::from_utf8(&buf[at..]) {
        let _ = out.push_str(text);
    }
}
