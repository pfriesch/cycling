//! `/api/segments`: the segments the phone brings from Strava. GET lists
//! them, `{"max":12,"segments":[{"id":"229781","name":"HAWK HILL",
//! "best_s":151}]}`, the id as text, since it may not fit a number in the
//! phone's JSON. PUT brings one, in the bytes `kept::segments` keeps, in
//! place of the one with its id. DELETE removes `?id=`, or all of them.
use super::{Job, Runtime};
use core::fmt::Write;
use device_api::bulk::ReadWrite;
use device_api::server::{Request, Server};
use firmware_services::http::query_value;
use tornante_domain::kept::segments::{self, MAX_BYTES, Refusal};
use tornante_domain::ride::segment::SEGMENTS;

const STORAGE: &str = r#"{"error":"storage"}"#;

impl Runtime {
    pub(super) fn segments_reply(&mut self, id: u32, bulk: &mut impl ReadWrite) {
        let Some(segments) = self.race.ready(bulk) else {
            return self.reply(id, 503, Some(STORAGE));
        };
        let mut json = heapless::String::<1120>::new();
        let _ = write!(json, r#"{{"max":{SEGMENTS},"segments":["#);
        for (index, segment) in segments.list().iter().enumerate() {
            let comma = if index == 0 { "" } else { "," };
            let _ = write!(
                json,
                r#"{comma}{{"id":"{}","name":"{}","best_s":{}}}"#,
                segment.id,
                segment.name(),
                segment.best_s
            );
        }
        let _ = json.push_str("]}");
        self.reply(id, 200, Some(json.as_str()));
    }

    pub(super) fn start_segment(&mut self, request: &Request) {
        let id = request.id;
        if request.body == 0 {
            return self.reply(id, 400, Some(r#"{"error":"empty"}"#));
        }
        let work = self.phone.w();
        work.text.clear();
        work.job = Job::Segment { id, received: 0 };
    }

    pub(super) fn progress_segment(
        &mut self,
        server: &mut impl Server,
        bulk: &mut impl ReadWrite,
        now: u64,
    ) {
        let Job::Segment { id, received } = core::mem::replace(&mut self.phone.w().job, Job::Idle)
        else {
            return;
        };
        let Some(body) = server.request().filter(|r| r.id == id).map(|r| r.body) else {
            return;
        };
        // Read to its end even when refused, so the phone gets the answer.
        let received = self.take_body(server, id, received, body, now);
        if received < body {
            self.phone.w().job = Job::Segment { id, received };
            return;
        }
        if body as usize > MAX_BYTES {
            return self.reply(id, 413, Some(r#"{"error":"too_large"}"#));
        }
        let Some(segments) = self.race.ready(bulk) else {
            return self.reply(id, 503, Some(STORAGE));
        };
        let Some(work) = self.phone.work.as_deref() else {
            return;
        };
        match segments::put(bulk, segments, &work.text) {
            Ok(()) => {
                self.race.changed();
                log::info!(target: "phone", "TORNANTE_PHONE segment_received bytes={body}");
                self.reply(id, 204, None);
            }
            Err(Refusal::Version | Refusal::Damaged) => {
                self.reply(id, 422, Some(r#"{"error":"format"}"#));
            }
            Err(Refusal::Invalid) => self.reply(id, 422, Some(r#"{"error":"segment"}"#)),
            Err(Refusal::Full) => self.reply(id, 409, Some(r#"{"error":"library_full"}"#)),
            Err(Refusal::Store(_)) => self.reply(id, 507, Some(STORAGE)),
        }
    }

    pub(super) fn delete_segment(&mut self, request: &Request, bulk: &mut impl ReadWrite) {
        let id = request.id;
        let Some(segments) = self.race.ready(bulk) else {
            return self.reply(id, 503, Some(STORAGE));
        };
        let removed = match query_value(request.query.as_str(), "id") {
            Some(segment) => match segment.parse::<u64>() {
                Ok(segment) => segments::remove(bulk, segments, segment),
                Err(_) => return self.reply(id, 422, Some(r#"{"error":"id"}"#)),
            },
            None => segments::clear(bulk, segments).map(|()| true),
        };
        self.race.changed();
        match removed {
            Ok(true) => self.reply(id, 204, None),
            Ok(false) => self.reply(id, 404, Some(r#"{"error":"segment"}"#)),
            Err(_) => self.reply(id, 507, Some(STORAGE)),
        }
    }
}
