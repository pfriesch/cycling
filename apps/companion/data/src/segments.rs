//! The rider's starred Strava segments on the bike computer's
//! `/api/segments`: what it holds, and bringing it the ones starred now.
//! Every segment is fetched before the first is replaced, so a Strava
//! failure leaves what the bike computer had.
use crate::shapes::ContractValue;
use crate::strava::{self, Starred};
use crate::{arg, device, native, Done, Tornante};
use exact_runner::{Answer, DataError, Outcome, Value};
use serde_json::{json, Value as Json};

enum Stage {
    Starred,
    /// Of the segment at this place: its line, the rider's efforts on it, and
    /// their best effort's streams.
    Line(usize),
    Efforts(usize),
    Best(usize),
    Clear,
    Send(usize),
}

pub(crate) struct Job {
    stage: Stage,
    starred: Vec<Starred>,
    line: Json,
    records: Vec<Vec<u8>>,
    sent: usize,
}

/// What the bike computer would not take.
enum Refused {
    /// This segment only.
    Segment,
    All(DataError),
}

impl Refused {
    fn why(self) -> DataError {
        match self {
            Refused::Segment => DataError::Unavailable("The bike computer refused the segments.".into()),
            Refused::All(why) => why,
        }
    }
}

/// `act`, as `do` carries the pairing's orders (`Tornante::stamp`).
fn strava(path: &str) -> Answer {
    native(json!({ "op": "strava", "act": "get", "path": path }))
}

fn clock(seconds: u64) -> String {
    match seconds {
        0 => "No time yet".into(),
        s if s < 3600 => format!("PR {}:{:02}", s / 60, s % 60),
        s => format!("PR {}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60),
    }
}

impl Tornante {
    /// Ask the Swift module about the account, or sign in or out.
    pub(crate) fn strava_account(&mut self, what: &str, args: &[Value]) -> Answer {
        native(json!({ "op": "strava", "act": what, "id": arg(args, 0).trim(), "secret": arg(args, 1).trim() }))
    }

    pub(crate) fn strava_settle(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let reply = self.module_reply(outcome).map_err(DataError::Unavailable)?;
        let connected = reply["connected"].as_bool().unwrap_or(false);
        let text = if connected { "Strava is connected" } else { "Strava is not connected" };
        Ok(Answer::Now(Done { ok: connected, text: text.into() }.to_value()))
    }

    pub(crate) fn segments_answer(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.body(outcome).map_err(DataError::Unavailable)?;
        let doc: Json = device::json(&raw).map_err(DataError::Unavailable)?;
        let kept = doc["segments"].as_array().into_iter().flatten();
        let kept = kept.map(|s| {
            Value::record(vec![
                Value::str(s["id"].as_str().unwrap_or("")),
                Value::str(s["name"].as_str().unwrap_or("")),
                Value::str(&clock(s["best_s"].as_u64().unwrap_or(0))),
            ])
        });
        Ok(Answer::Now(Value::record(vec![Value::list(kept.collect())])))
    }

    pub(crate) fn delete_segment(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let id = arg(args, 0);
        if id.parse::<u64>().is_err() {
            return Err(DataError::Unavailable("That segment is not valid".into()));
        }
        self.exchange("DELETE", &format!("/api/segments?id={id}"), b"", 0, 15_000).map_err(DataError::Unavailable)
    }

    pub(crate) fn segment_deleted(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
        match device::response(&raw).map_err(DataError::Unavailable)?.status {
            // 404: it was gone already.
            200..=299 | 404 => Ok(Answer::Now(Done { ok: true, text: "Segment removed".into() }.to_value())),
            status => Err(DataError::Unavailable(device::refusal(status))),
        }
    }

    fn segment_taken(&mut self, outcome: Outcome) -> Result<(), Refused> {
        let all = |why: String| Refused::All(DataError::Unavailable(why));
        let raw = self.raw(outcome).map_err(all)?;
        match device::response(&raw).map_err(all)?.status {
            200..=299 => Ok(()),
            404 | 405 => Err(all("Update the bike computer to keep segments.".into())),
            422 => Err(Refused::Segment),
            507 => Err(all("The bike computer has no room for the segments.".into())),
            status => Err(all(device::refusal(status))),
        }
    }

    pub(crate) fn sync_segments(&mut self) -> Answer {
        self.segments_job = Some(Job { stage: Stage::Starred, starred: Vec::new(), line: Json::Null, records: Vec::new(), sent: 0 });
        strava("/segments/starred?per_page=100")
    }

    pub(crate) fn sync_segments_resume(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let Some(mut job) = self.segments_job.take() else {
            return Err(DataError::Unavailable("The segments request was lost.".into()));
        };
        let next = match job.stage {
            Stage::Starred => {
                job.starred = strava::starred(&self.strava_answer(outcome)?).map_err(DataError::Unavailable)?;
                if job.starred.is_empty() {
                    return Err(DataError::Unavailable("Star a cycling segment on Strava first.".into()));
                }
                self.next_segment(&mut job, 0)?
            }
            Stage::Line(index) => {
                job.line = self.strava_answer(outcome)?;
                job.stage = Stage::Efforts(index);
                strava(&format!("/segment_efforts?segment_id={}&per_page=200", job.starred[index].id))
            }
            Stage::Efforts(index) => match strava::fastest(&self.strava_answer(outcome)?) {
                Some((effort, best_s)) if job.starred[index].best_s.is_none_or(|pr| best_s <= pr) => {
                    job.starred[index].best_s = Some(best_s);
                    job.stage = Stage::Best(index);
                    strava(&format!("/segment_efforts/{effort}/streams?keys=time,distance&key_by_type=true"))
                }
                // The best is older than the efforts listed: its time without its splits.
                _ => self.keep_segment(&mut job, index, None)?,
            },
            Stage::Best(index) => {
                let best = self.strava_answer(outcome)?;
                self.keep_segment(&mut job, index, Some(best))?
            }
            Stage::Clear => {
                self.segment_taken(outcome).map_err(Refused::why)?;
                self.send_segment(&mut job, 0)?
            }
            Stage::Send(index) => {
                match self.segment_taken(outcome) {
                    Ok(()) => job.sent += 1,
                    // One it cannot time, such as a very short one, does not keep the others from the ride.
                    Err(Refused::Segment) => self.log.note(self.now_ms, "the bike computer refused a segment"),
                    Err(Refused::All(why)) => return Err(why),
                }
                if index + 1 == job.records.len() {
                    let text = match job.sent {
                        0 => return Err(DataError::Unavailable("The bike computer refused these segments.".into())),
                        1 => "1 segment sent".into(),
                        n => format!("{n} segments sent"),
                    };
                    return Ok(Answer::Now(Done { ok: true, text }.to_value()));
                }
                self.send_segment(&mut job, index + 1)?
            }
        };
        self.segments_job = Some(job);
        Ok(next)
    }

    fn strava_answer(&mut self, outcome: Outcome) -> Result<Json, DataError> {
        let reply = self.module_reply(outcome).map_err(DataError::Unavailable)?;
        serde_json::from_str(reply["text"].as_str().unwrap_or_default()).map_err(|_| DataError::Unavailable("Strava's answer did not read.".into()))
    }

    fn keep_segment(&mut self, job: &mut Job, index: usize, best: Option<Json>) -> Result<Answer, DataError> {
        match strava::record(&job.starred[index], &job.line, best.as_ref()) {
            Ok(record) => job.records.push(record),
            // One Strava cannot draw does not keep the others from the ride.
            Err(why) => self.log.note(self.now_ms, format!("segment left out: {why}")),
        }
        self.next_segment(job, index + 1)
    }

    fn next_segment(&mut self, job: &mut Job, index: usize) -> Result<Answer, DataError> {
        if let Some(segment) = job.starred.get(index) {
            job.stage = Stage::Line(index);
            return Ok(strava(&format!("/segments/{}/streams?keys=latlng,distance,altitude&key_by_type=true", segment.id)));
        }
        if job.records.is_empty() {
            return Err(DataError::Unavailable("Strava gave no line for these segments.".into()));
        }
        job.stage = Stage::Clear;
        self.exchange("DELETE", "/api/segments", b"", 0, 15_000).map_err(DataError::Unavailable)
    }

    fn send_segment(&mut self, job: &mut Job, index: usize) -> Result<Answer, DataError> {
        job.stage = Stage::Send(index);
        self.exchange("PUT", "/api/segments", &job.records[index], 0, 15_000).map_err(DataError::Unavailable)
    }
}
