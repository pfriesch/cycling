//! `/api/wind`: the forecast the phone brings. GET names the places the
//! device wants one for, in degrees, `{"want":[[48.1,11.6]]}`; none while
//! the forecast it holds will do. PUT brings it, in the bytes
//! `ride::wind::Forecast::receive` reads.
use super::{Job, Runtime};
use core::fmt::Write;
use device_api::server::{Request, Server};
use tornante_domain::ride::wind::MAX_BYTES;

/// Tenths of a degree, as degrees.
struct Degrees(i16);

impl core::fmt::Display for Degrees {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let tenths = self.0.unsigned_abs();
        write!(f, "{sign}{}.{}", tenths / 10, tenths % 10)
    }
}

impl Runtime {
    pub(super) fn wind_reply(&mut self, id: u32) {
        let mut json = heapless::String::<192>::new();
        // Without the time the phone's clock is still to come.
        let utc_ms = self.readings.live.utc_ms;
        let places = utc_ms.map(|utc_ms| self.wind_wanted(utc_ms / 1000));
        let _ = json.push_str(r#"{"want":["#);
        for (index, (lat, lon)) in places.into_iter().flatten().enumerate() {
            let comma = if index == 0 { "" } else { "," };
            let _ = write!(json, "{comma}[{},{}]", Degrees(lat), Degrees(lon));
        }
        let _ = json.push_str("]}");
        self.reply(id, 200, Some(json.as_str()));
    }

    pub(super) fn start_wind(&mut self, request: &Request) {
        let id = request.id;
        if request.body == 0 {
            return self.reply(id, 400, Some(r#"{"error":"empty"}"#));
        }
        let work = self.phone.w();
        work.text.clear();
        work.job = Job::Wind { id, received: 0 };
    }

    pub(super) fn progress_wind(&mut self, server: &mut impl Server, now: u64) {
        let Job::Wind { id, received } = core::mem::replace(&mut self.phone.w().job, Job::Idle)
        else {
            return;
        };
        let Some(body) = server.request().filter(|r| r.id == id).map(|r| r.body) else {
            return;
        };
        // Read to its end even when refused, so the phone gets the answer.
        let received = self.take_body(server, id, received, body, now);
        if received < body {
            self.phone.w().job = Job::Wind { id, received };
            return;
        }
        if body as usize > MAX_BYTES {
            return self.reply(id, 413, Some(r#"{"error":"too_large"}"#));
        }
        let Some(work) = self.phone.work.as_deref() else {
            return;
        };
        if self.trip.winds.receive(&work.text, now).is_err() {
            return self.reply(id, 422, Some(r#"{"error":"format"}"#));
        }
        log::info!(target: "phone", "TORNANTE_PHONE wind_received bytes={body}");
        self.reply(id, 204, None);
    }
}
