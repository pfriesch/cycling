//! Saved-place and POI management for the phone API.
use super::super::Runtime;
use device_api::bulk::ReadWrite;
use device_api::server::Request;
use firmware_services::http::{decode_value, query_value};
use tornante_domain::kept::places;

impl Runtime {
    pub(super) fn places_reply(&mut self, id: u32) {
        let mut json = heapless::String::<512>::new();
        let _ = json.push_str("{\"places\":[");
        let mut first = true;
        append_place(&mut json, self.places.get(0), 0, &mut first);
        append_place(&mut json, self.places.get(1), 1, &mut first);
        append_place(&mut json, self.places.get(2), 2, &mut first);
        append_place(&mut json, self.places.get(3), 3, &mut first);
        append_place(&mut json, self.places.get(4), 4, &mut first);
        append_place(&mut json, self.places.get(5), 5, &mut first);
        append_place(&mut json, self.places.get(6), 6, &mut first);
        append_place(&mut json, self.places.get(7), 7, &mut first);
        let _ = json.push_str("]}");
        self.reply(id, 200, Some(json.as_str()));
    }

    pub(super) fn put_place(&mut self, request: &Request, bulk: &mut impl ReadWrite) {
        let id = request.id;
        if !self.ensure_places(bulk) {
            self.reply(id, 503, Some(r#"{"error":"storage"}"#));
            return;
        }
        let query = request.query.as_str();
        let Some(name) = query_value(query, "name") else {
            self.reply(id, 422, Some(r#"{"error":"name"}"#));
            return;
        };
        // One byte more than a name holds, so a longer one is refused.
        let mut decoded = [0; places::NAME_LEN + 1];
        let len = decode_value(name, &mut decoded);
        let name = core::str::from_utf8(&decoded[..len]).unwrap_or("");
        let lat = query_value(query, "lat_e7").and_then(|v| v.parse::<i32>().ok());
        let lon = query_value(query, "lon_e7").and_then(|v| v.parse::<i32>().ok());
        let kind_name = query_value(query, "kind").unwrap_or("saved");
        let kind = if kind_name == "water" {
            places::KIND_WATER
        } else if kind_name == "food" {
            places::KIND_FOOD
        } else if kind_name == "repair" {
            places::KIND_REPAIR
        } else if kind_name == "other" {
            places::KIND_OTHER
        } else {
            places::KIND_SAVED
        };
        let (Some(lat), Some(lon)) = (lat, lon) else {
            self.reply(id, 422, Some(r#"{"error":"position"}"#));
            return;
        };
        let Some(place) = places::Place::new(name, lat, lon, kind) else {
            self.reply(id, 422, Some(r#"{"error":"place"}"#));
            return;
        };
        let added = if let Some(index) = query_value(query, "index").and_then(|v| v.parse().ok()) {
            self.places.set(index, place)
        } else {
            self.places.add(place).is_some()
        };
        if !added {
            self.reply(id, 409, Some(r#"{"error":"full"}"#));
            return;
        }
        match places::save(bulk, &self.places) {
            Ok(()) => self.reply(id, 204, None),
            Err(_) => self.reply(id, 507, Some(r#"{"error":"storage"}"#)),
        }
    }

    pub(super) fn route_place(&mut self, request: &Request, bulk: &mut impl ReadWrite) {
        let id = request.id;
        if !self.ensure_places(bulk) {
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
        let Some(place) = self.places.get(index) else {
            self.reply(id, 404, Some(r#"{"error":"place"}"#));
            return;
        };
        self.place_target = Some((place.lat_e7, place.lon_e7));
        self.reply(id, 204, None);
    }

    pub(super) fn delete_place(&mut self, request: &Request, bulk: &mut impl ReadWrite) {
        let id = request.id;
        if !self.ensure_places(bulk) {
            self.reply(id, 503, Some(r#"{"error":"storage"}"#));
            return;
        }
        let query = request.query.as_str();
        if let Some(index) = query_value(query, "index") {
            let Some(index) = index.parse::<usize>().ok() else {
                self.reply(id, 422, Some(r#"{"error":"index"}"#));
                return;
            };
            if self.places.remove(index).is_none() {
                self.reply(id, 404, Some(r#"{"error":"place"}"#));
                return;
            }
        } else {
            self.places.clear();
        }
        match places::save(bulk, &self.places) {
            Ok(()) => self.reply(id, 204, None),
            Err(_) => self.reply(id, 507, Some(r#"{"error":"storage"}"#)),
        }
    }
}

fn append_place<const N: usize>(
    json: &mut heapless::String<N>,
    place: Option<places::Place>,
    index: usize,
    first: &mut bool,
) {
    let Some(place) = place else {
        return;
    };
    if !*first {
        let _ = json.push(',');
    }
    *first = false;
    let _ = json.push_str("{\"index\":");
    push_number(json, index as i32);
    let _ = json.push_str(",\"name\":\"");
    let _ = json.push_str(place.name());
    let _ = json.push_str("\",\"lat_e7\":");
    push_number(json, place.lat_e7);
    let _ = json.push_str(",\"lon_e7\":");
    push_number(json, place.lon_e7);
    let _ = json.push_str(",\"kind\":");
    push_number(json, i32::from(place.kind));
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
