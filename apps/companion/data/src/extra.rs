//! The data sources added for the rider-facing companion features: device
//! status, GPX courses, the phone's rider/bike profile and the FIT analysis.

use crate::analytics;
use crate::course;
use crate::device;
use crate::fit::{self, Fit};
use crate::pass;
use crate::profile;
use crate::shapes::{ContractValue, Outcome as Done};
use crate::sync::{ride_file, RideEntry, MANIFEST};
use crate::{arg, Record, Vana};
use exact_runner::{Answer, DataError, Outcome, Value};
use serde_json::{json, Value as Json};

const COURSE_MAX: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CourseStage {
    Read,
    Upload,
}

pub(crate) struct CourseJob {
    pub(crate) stage: CourseStage,
}

#[derive(Clone, Debug)]
pub(crate) enum AnalysisKind {
    History,
    Calendar(i64, f64),
    Stats(String, f64),
    Pmc(f64),
    Activity(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum AnalysisStage {
    Profile,
    Manifest,
    File,
}

pub(crate) struct AnalysisJob {
    pub(crate) kind: AnalysisKind,
    stage: AnalysisStage,
    names: Vec<String>,
    next: usize,
    prepared: bool,
}

impl AnalysisJob {
    fn new(kind: AnalysisKind) -> AnalysisJob {
        AnalysisJob {
            kind,
            stage: AnalysisStage::Profile,
            names: Vec::new(),
            next: 0,
            prepared: false,
        }
    }
}

pub(crate) fn analysis_source(source: &str) -> bool {
    matches!(
        source,
        "history" | "calendar" | "stats" | "pmc" | "analysis"
    )
}

impl Vana {
    /// A status reply as the Status shape.
    pub(crate) fn status_settle(&mut self, outcome: Outcome) -> Result<Value, DataError> {
        let raw = self.body(outcome).map_err(DataError::Unavailable)?;
        crate::status::parse(&raw)
            .map(|s| s.to_value())
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn course_settle(&mut self, outcome: Outcome) -> Result<Value, DataError> {
        let raw = self.body(outcome).map_err(DataError::Unavailable)?;
        course::parse(&raw)
            .map(|c| c.to_value())
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn profile_settle(&mut self, outcome: Outcome) -> Result<Value, DataError> {
        self.load_profile_outcome(outcome);
        Ok(self.profile_shape().to_value())
    }

    pub(crate) fn profile_shape(&self) -> crate::shapes::Profile {
        self.profile.clone().unwrap_or_default().shape()
    }

    pub(crate) fn load_profile_outcome(&mut self, outcome: Outcome) {
        self.profile_loaded = true;
        let stored = match stored_bytes(outcome) {
            Ok(bytes) => profile::Stored::read(&bytes),
            Err(_) => profile::Stored::default(),
        };
        self.profile = Some(stored);
    }

    pub(crate) fn profile_answer(&mut self) -> Result<Answer, DataError> {
        if self.profile_loaded {
            return Ok(Answer::Now(self.profile_shape().to_value()));
        }
        Ok(pass::storage(
            "fs.readFile",
            json!({ "path": profile::FILE }),
        ))
    }

    pub(crate) fn profile_mutation(
        &mut self,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        if !self.profile_loaded {
            return Err(DataError::Unavailable(
                "The profile is still loading. Try again in a moment.".into(),
            ));
        }
        let mut next = self.profile.clone().unwrap_or_default();
        let result = match source {
            "saveRider" => next.set_rider(args),
            "saveBike" => next.save_bike(args),
            "activateBike" => {
                next.activate_bike(&arg(args, 0));
                Ok(())
            }
            "removeBike" => {
                next.remove_bike(&arg(args, 0));
                Ok(())
            }
            "saveMode" => next.save_mode(args),
            "activateMode" => {
                next.activate_mode(&arg(args, 0));
                Ok(())
            }
            "removeMode" => {
                next.remove_mode(&arg(args, 0));
                Ok(())
            }
            _ => Err("unknown profile change".to_string()),
        };
        result.map_err(DataError::Unavailable)?;
        self.pending_profiles
            .insert(source.to_string(), next.clone());
        Ok(pass::storage(
            "fs.atomicWriteFile",
            json!({ "path": profile::FILE, "bytes": next.bytes() }),
        ))
    }

    pub(crate) fn profile_resume(
        &mut self,
        source: &str,
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        let next = self
            .pending_profiles
            .remove(source)
            .ok_or_else(|| DataError::Unavailable("The profile change was lost.".into()))?;
        stored_json(outcome).map_err(|why| {
            DataError::Unavailable(format!("Could not save the profile ({why})."))
        })?;
        self.profile = Some(next.clone());
        Ok(Answer::Now(next.shape().to_value()))
    }

    pub(crate) fn load_course(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let path = arg(args, 0);
        if path.is_empty() {
            return Err(DataError::Unavailable("Choose a GPX file to load.".into()));
        }
        self.course_job = Some(CourseJob {
            stage: CourseStage::Read,
        });
        Ok(pass::storage("fs.readFile", json!({ "path": path })))
    }

    pub(crate) fn load_course_resume(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let Some(job) = self.course_job.take() else {
            return Err(DataError::Unavailable(
                "The course request was lost.".into(),
            ));
        };
        match job.stage {
            CourseStage::Read => {
                let bytes = stored_bytes(outcome).map_err(|why| {
                    DataError::Unavailable(format!("Could not read that GPX file: {why}"))
                })?;
                if bytes.is_empty() {
                    return Err(DataError::Unavailable("This file is empty.".into()));
                }
                if bytes.len() > COURSE_MAX {
                    return Err(DataError::Unavailable(
                        "This file is over 4 MB. Simplify the course in your planner.".into(),
                    ));
                }
                self.course_job = Some(CourseJob {
                    stage: CourseStage::Upload,
                });
                self.exchange("PUT", "/api/course", &bytes, 0, 120_000)
                    .map_err(DataError::Unavailable)
            }
            CourseStage::Upload => {
                let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
                let reply = device::response(&raw).map_err(DataError::Unavailable)?;
                if (200..300).contains(&reply.status) {
                    Ok(Answer::Now(
                        Done {
                            ok: true,
                            text: "Route loaded".into(),
                        }
                        .to_value(),
                    ))
                } else {
                    Err(DataError::Unavailable(course_error(
                        reply.status,
                        reply.body,
                    )))
                }
            }
        }
    }

    pub(crate) fn clear_course_settle(&mut self, outcome: Outcome) -> Result<Value, DataError> {
        let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
        let reply = device::response(&raw).map_err(DataError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            Ok(Done {
                ok: true,
                text: "Route cleared".into(),
            }
            .to_value())
        } else {
            Err(DataError::Unavailable(course_error(
                reply.status,
                reply.body,
            )))
        }
    }

    pub(crate) fn clear_rides_settle(&mut self, outcome: Outcome) -> Result<Value, DataError> {
        let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
        let reply = device::response(&raw).map_err(DataError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            let clear = serde_json::from_str::<Json>(reply.body)
                .ok()
                .and_then(|v| v["clear"].as_str().map(str::to_string))
                .unwrap_or_default();
            let text = match clear.as_str() {
                "" | "clearing" => "Clearing rides…",
                "asking" => "Confirm on the bike computer",
                "cleared" => "Rides cleared",
                "kept" => "Rides kept",
                "failed" => {
                    return Err(DataError::Unavailable(
                        "The bike computer could not clear its rides.".into(),
                    ))
                }
                _ => "Clearing rides…",
            };
            Ok(Done {
                ok: true,
                text: text.into(),
            }
            .to_value())
        } else {
            let error = reply_error(reply.body);
            let text = match error.as_str() {
                "durable" => {
                    "These rides are kept in the journal, so the phone does not clear them."
                        .to_string()
                }
                "indexing" => "The bike computer is still reading its rides.".to_string(),
                "busy" => "Bike computer is busy".to_string(),
                other if !other.is_empty() => other.to_string(),
                _ => format!("the bike computer answered {}", reply.status),
            };
            Err(DataError::Unavailable(text))
        }
    }

    pub(crate) fn analysis_answer(
        &mut self,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        let kind = match source {
            "history" => AnalysisKind::History,
            "calendar" => AnalysisKind::Calendar(offset(args.first()), number(args.get(1))),
            "stats" => AnalysisKind::Stats(arg(args, 0), number(args.get(1))),
            "pmc" => AnalysisKind::Pmc(number(args.first())),
            "analysis" => AnalysisKind::Activity(arg(args, 0)),
            _ => return Err(DataError::UnknownSource(source.into())),
        };
        self.analysis_jobs
            .insert(source.to_string(), AnalysisJob::new(kind));
        self.analysis_continue(source)
    }

    fn analysis_continue(&mut self, source: &str) -> Result<Answer, DataError> {
        if !self.profile_loaded {
            self.analysis_jobs
                .get_mut(source)
                .expect("a job runs")
                .stage = AnalysisStage::Profile;
            return Ok(pass::storage(
                "fs.readFile",
                json!({ "path": profile::FILE }),
            ));
        }
        if matches!(self.record, Record::Unread) {
            self.analysis_jobs
                .get_mut(source)
                .expect("a job runs")
                .stage = AnalysisStage::Manifest;
            return Ok(pass::storage("fs.readFile", json!({ "path": MANIFEST })));
        }
        if matches!(self.record, Record::Unreadable(_)) {
            let job = self.analysis_jobs.remove(source).expect("a job runs");
            return Ok(Answer::Now(empty_analysis(job.kind, self.utc_offset_min)?));
        }
        let prepared = self.analysis_jobs.get(source).is_some_and(|j| j.prepared);
        if !prepared {
            let names = {
                let job = self.analysis_jobs.get(source).expect("a job runs");
                ride_names(&self.record, &job.kind)
            };
            match names {
                Ok(names) => {
                    let job = self.analysis_jobs.get_mut(source).expect("a job runs");
                    job.names = names;
                    job.next = 0;
                    job.prepared = true;
                }
                Err(why) => {
                    self.analysis_jobs.remove(source);
                    return Err(DataError::Unavailable(why));
                }
            }
        }
        loop {
            let (name, done) = {
                let job = self.analysis_jobs.get(source).expect("a job runs");
                if job.next >= job.names.len() {
                    (None, true)
                } else {
                    (Some(job.names[job.next].clone()), false)
                }
            };
            if done {
                break;
            }
            let Some(name) = name else { break };
            if self.fits.contains_key(&name) {
                let job = self.analysis_jobs.get_mut(source).expect("a job runs");
                job.next += 1;
                continue;
            }
            self.analysis_jobs
                .get_mut(source)
                .expect("a job runs")
                .stage = AnalysisStage::File;
            return Ok(pass::storage(
                "fs.readFile",
                json!({ "path": ride_file(&name) }),
            ));
        }
        self.finish_analysis(source)
    }

    pub(crate) fn analysis_resume(
        &mut self,
        source: &str,
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        let Some(stage) = self.analysis_jobs.get(source).map(|j| j.stage) else {
            return Err(DataError::Unavailable(
                "The analysis request was lost.".into(),
            ));
        };
        match stage {
            AnalysisStage::Profile => {
                self.load_profile_outcome(outcome);
                self.analysis_jobs
                    .get_mut(source)
                    .expect("a job runs")
                    .stage = AnalysisStage::Manifest;
            }
            AnalysisStage::Manifest => {
                self.load(outcome);
                self.analysis_jobs
                    .get_mut(source)
                    .expect("a job runs")
                    .stage = AnalysisStage::File;
            }
            AnalysisStage::File => {
                let name = {
                    let job = self.analysis_jobs.get(source).expect("a job runs");
                    job.names.get(job.next).cloned()
                };
                let Some(name) = name else {
                    return self.analysis_continue(source);
                };
                let parsed = match stored_bytes(outcome) {
                    Ok(bytes) => Fit::parse(&bytes),
                    Err(why) => Err(why),
                };
                self.fits.insert(name, parsed);
                let job = self.analysis_jobs.get_mut(source).expect("a job runs");
                job.next += 1;
            }
        }
        self.analysis_continue(source)
    }

    fn finish_analysis(&mut self, source: &str) -> Result<Answer, DataError> {
        let job = self.analysis_jobs.remove(source).expect("a job runs");
        let stored = self.profile.clone().unwrap_or_default();
        let rider: fit::Rider = (&stored.rider).into();
        let tz = self.utc_offset_min;
        let manifest = match &self.record {
            Record::Read(m) => m,
            _ => {
                return Err(DataError::Unavailable(
                    "This iPhone has no sync record.".into(),
                ))
            }
        };
        let mut list = Vec::new();
        for name in &job.names {
            let Some(Ok(fit)) = self.fits.get(name) else {
                continue;
            };
            let Some(RideEntry::Kept { id, .. }) = manifest.rides.get(name) else {
                continue;
            };
            list.push(analytics::history_ride(
                id.clone(),
                name.clone(),
                fit,
                rider,
                tz,
            ));
        }
        let value = match job.kind {
            AnalysisKind::History => analytics::history(list).to_value(),
            AnalysisKind::Calendar(month, now) => {
                analytics::calendar(month, &list, now, tz).to_value()
            }
            AnalysisKind::Stats(range, now) => analytics::stats(&range, &list, now, tz).to_value(),
            AnalysisKind::Pmc(now) => analytics::pmc(&list, now, tz).to_value(),
            AnalysisKind::Activity(id) => {
                let name = job.names.first().ok_or_else(|| {
                    DataError::Unavailable("This ride is not on this iPhone yet.".into())
                })?;
                let fit = match self.fits.get(name) {
                    Some(Ok(fit)) => fit,
                    Some(Err(why)) => {
                        return Err(DataError::Unavailable(format!(
                            "This ride's FIT file did not read ({why})."
                        )))
                    }
                    None => {
                        return Err(DataError::Unavailable(
                            "This ride's FIT file is not on this iPhone yet.".into(),
                        ))
                    }
                };
                analytics::activity(&id, name, fit, rider, tz).to_value()
            }
        };
        Ok(Answer::Now(value))
    }
}

fn number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Number(n)) => *n,
        Some(v) => v.as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0),
        None => 0.0,
    }
}

fn offset(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(n)) => *n as i64,
        Some(v) => v.as_str().and_then(|s| s.parse().ok()).unwrap_or_default(),
        _ => 0,
    }
}

fn empty_analysis(kind: AnalysisKind, tz: i64) -> Result<Value, DataError> {
    use crate::shapes::{History, Pmc, Stats};
    Ok(match kind {
        AnalysisKind::History => History {
            rides: Vec::new(),
            empty: true,
        }
        .to_value(),
        AnalysisKind::Calendar(month, now) => analytics::calendar(month, &[], now, tz).to_value(),
        AnalysisKind::Stats(label, _) => Stats {
            label,
            rides: 0.0,
            days: 0.0,
            time: "–".into(),
            distance: "–".into(),
            ascent: "–".into(),
            calories: "–".into(),
            tss: "–".into(),
            avg_tss: "–".into(),
            avg_distance: "–".into(),
            has_ftp: false,
        }
        .to_value(),
        AnalysisKind::Pmc(_) => Pmc {
            has_data: false,
            note: "No rides on this iPhone yet.".into(),
            tss: "–".into(),
            ctl: "–".into(),
            atl: "–".into(),
            tsb: "–".into(),
            ctl_line: String::new(),
            atl_line: String::new(),
            tsb_line: String::new(),
            start_label: String::new(),
            mid_label: String::new(),
            end_label: String::new(),
        }
        .to_value(),
        AnalysisKind::Activity(_) => {
            return Err(DataError::Unavailable(
                "This iPhone could not read its sync record.".into(),
            ))
        }
    })
}

fn ride_names(record: &Record, kind: &AnalysisKind) -> Result<Vec<String>, String> {
    let Record::Read(m) = record else {
        return Err("This iPhone has no sync record.".into());
    };
    match kind {
        AnalysisKind::Activity(id) => m
            .rides
            .iter()
            .find_map(|(name, entry)| match entry {
                RideEntry::Kept { id: ride_id, .. } if ride_id == id => Some(name.clone()),
                _ => None,
            })
            .map(|name| vec![name])
            .ok_or_else(|| {
                "This ride is not on this iPhone yet. It downloads when the bike computer is near."
                    .into()
            }),
        _ => Ok(m
            .rides
            .iter()
            .filter(|(_, entry)| matches!(entry, RideEntry::Kept { .. }))
            .map(|(name, _)| name.clone())
            .collect()),
    }
}

pub(crate) fn stored_json(outcome: Outcome) -> Result<Json, String> {
    match outcome {
        Outcome::Storage(bytes) => {
            let v: Json = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            match v.get("error") {
                Some(e) => Err(e.as_str().map_or_else(|| e.to_string(), str::to_string)),
                None => Ok(v),
            }
        }
        Outcome::Failed { message, .. } => Err(message),
        _ => Err("expected a storage result".into()),
    }
}

pub(crate) fn stored_bytes(outcome: Outcome) -> Result<Vec<u8>, String> {
    let v = stored_json(outcome)?;
    let text = v["base64"].as_str().unwrap_or_default();
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .map_err(|e| e.to_string())
}

fn course_error(status: u16, body: &str) -> String {
    let code = reply_error(body);
    match code.as_str() {
        "coordinates" => {
            "A point in this file has no real position. Export the course again from your planner."
                .into()
        }
        "no_route" => "This file has no track or route to follow. Choose a GPX course.".into(),
        "unavailable" => {
            "VANA keeps a course on its memory card, and it has no formatted card.".into()
        }
        "full" => "The memory card has no room for the course.".into(),
        "storage" => "The memory card did not take the course. Try again.".into(),
        "memory" => "This VANA has no memory set aside for a course.".into(),
        "empty" => "This file is empty.".into(),
        "ride" | "busy" => "A ride is recording. Set the course before you start.".into(),
        _ if status > 0 => format!("The bike computer answered {status}."),
        _ => "The bike computer did not take the course.".into(),
    }
}

fn reply_error(body: &str) -> String {
    serde_json::from_str::<Json>(body)
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_string))
        .unwrap_or_default()
}

impl Vana {
    pub(crate) fn screen_answer(&mut self) -> Result<Answer, DataError> {
        self.screen_head = None;
        self.get("/api/screens")
    }

    pub(crate) fn screen_resume(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
        let reply = device::response(&raw).map_err(DataError::Unavailable)?;
        if !(200..300).contains(&reply.status) {
            return Err(DataError::Unavailable(format!("The bike computer answered {} for the screen.", reply.status)));
        }
        if self.screen_head.is_none() {
            let head = crate::screens::parse_screens(reply.body).map_err(DataError::Unavailable)?;
            self.screen_head = Some(head);
            return self.get("/api/screens/catalogue");
        }
        let catalogue = crate::screens::parse_catalogue(reply.body).map_err(DataError::Unavailable)?;
        let head = self.screen_head.take().expect("the screen was read");
        let screen = crate::screens::shape(head, catalogue).map_err(DataError::Unavailable)?;
        Ok(Answer::Now(screen.to_value()))
    }

    pub(crate) fn save_screen(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let revision = number(args.first()).round() as i64;
        let nodes = arg(args, 1);
        let leaf_kind = number(args.get(2)) as u8;
        let hero = number(args.get(3)) as u8;
        let index = number(args.get(4)) as usize;
        let tile_id = number(args.get(5)) as u8;
        let tile_arg = number(args.get(6)) as u8;
        let bytes = crate::screens::replace_leaf(&nodes, index, leaf_kind, hero, tile_id, tile_arg)
            .map_err(DataError::Unavailable)?;
        let path = format!("/api/screens/ride/main?base={revision}");
        self.exchange("PUT", &path, &bytes, 0, 15_000).map_err(DataError::Unavailable)
    }


    pub(crate) fn edit_screen(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let revision = number(args.first()).round() as i64;
        let nodes = arg(args, 1);
        let leaf_kind = number(args.get(2)) as u8;
        let hero = number(args.get(3)) as u8;
        let row_kind = number(args.get(4)) as u8;
        let col_kind = number(args.get(5)) as u8;
        let stack_kind = number(args.get(6)) as u8;
        let op = arg(args, 7);
        let index = number(args.get(8)) as usize;
        let a = number(args.get(9)) as i64;
        let b = number(args.get(10)) as u8;
        let bytes = match op.as_str() {
            "move" => crate::screens::move_leaf(
                &nodes, index, a, leaf_kind, hero, row_kind, col_kind, stack_kind,
            ),
            "remove" => crate::screens::remove_leaf(
                &nodes, index, leaf_kind, hero, row_kind, col_kind, stack_kind,
            ),
            "add" => crate::screens::add_leaf(
                &nodes, a as u8, b, leaf_kind, hero, row_kind, col_kind, stack_kind,
            ),
            "replace" => {
                crate::screens::replace_leaf(&nodes, index, leaf_kind, hero, a as u8, b)
            }
            _ => Err("Unknown screen edit".to_string()),
        }
        .map_err(DataError::Unavailable)?;
        let path = format!("/api/screens/ride/main?base={revision}");
        self.exchange("PUT", &path, &bytes, 0, 15_000).map_err(DataError::Unavailable)
    }

    pub(crate) fn save_screen_resume(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
        let reply = device::response(&raw).map_err(DataError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            Ok(Answer::Now(Done { ok: true, text: "Field updated".into() }.to_value()))
        } else {
            Err(DataError::Unavailable(screen_error(reply.status, reply.body)))
        }
    }

    pub(crate) fn reset_screen(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let revision = number(args.first()).round() as i64;
        self.send("DELETE", &format!("/api/screens/ride/main?base={revision}"), "", 0, 15_000)
    }

    pub(crate) fn reset_screen_resume(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
        let reply = device::response(&raw).map_err(DataError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            Ok(Answer::Now(Done { ok: true, text: "Screen reset".into() }.to_value()))
        } else {
            Err(DataError::Unavailable(screen_error(reply.status, reply.body)))
        }
    }
}

fn screen_error(status: u16, body: &str) -> String {
    let v: Json = serde_json::from_str(body).unwrap_or(Json::Null);
    match v["error"].as_str() {
        Some("stale") => "The screen changed on the bike computer. Refresh and try again.".into(),
        Some("refused") => {
            let reason = v["reason"].as_str().unwrap_or("the field does not fit this screen");
            format!("The bike computer refused this screen: {reason}.")
        }
        Some("storage") => "The bike computer could not store the screen.".into(),
        Some("memory") => "This VANA has no memory set aside for screens.".into(),
        Some(other) => format!("The bike computer refused the screen ({other})."),
        None => format!("The bike computer answered {status} for the screen."),
    }
}
