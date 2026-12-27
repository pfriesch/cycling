//! The data sources added for the rider-facing companion features: device
//! status, GPX courses, the phone's rider/bike profile and the FIT analysis.

use crate::analytics;
use crate::course;
use crate::device;
use crate::exposure;
use crate::fit::{self, Fit};
use crate::pass;
use crate::profile;
use crate::shapes::{ContractValue, MapCatalogue, MapRegion, Outcome as Done};
use crate::story;
use crate::sync::{ride_file, RideEntry, MANIFEST};
use crate::track::Track;
use crate::{arg, Record, Tornante};
use exact_data_seam::{Answer, DataError, Outcome, Value};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde_json::{json, Value as Json};

const COURSE_MAX: usize = 4 * 1024 * 1024;
const MAP_CHUNK: usize = 64 * 1024;

pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn map_error(status: u16, body: String) -> String {
    let code = reply_error(&body);
    match code.as_str() {
        "too_large" => "This map pack is larger than the bike computer's map storage.".into(),
        "uploading" => "A map upload is already in progress on the bike computer.".into(),
        "offset" => "The map upload lost its place. Start the upload again.".into(),
        "incomplete" => "The map upload was incomplete. Try again.".into(),
        "invalid" | "metadata" => "The bike computer rejected this map pack. Choose a valid .terrain map pack.".into(),
        "storage" | "unavailable" => "The bike computer's map storage did not take the pack. Try again.".into(),
        "no_upload" => "The bike computer has no map upload in progress. Start again.".into(),
        _ if status > 0 => format!("The bike computer answered {status} for the map pack."),
        _ => "The bike computer did not take the map pack.".into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CourseStage {
    Read,
    Upload,
    ClearClimbs,
    Climbs(usize),
}

pub(crate) struct CourseJob {
    pub(crate) stage: CourseStage,
    pub(crate) climbs: Vec<crate::gpx_climbs::PlannedClimb>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PlanStage {
    Download,
    Read,
    Clear,
    Climbs(usize),
}

pub(crate) struct PlanJob {
    pub(crate) stage: PlanStage,
    pub(crate) climbs: Vec<crate::gpx_climbs::PlannedClimb>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MapStage {
    Download,
    Read,
    Begin,
    Chunk,
    Commit,
}

/// One .terrain map pack being read from the phone and streamed to the
/// bike computer through the phone server's terrain upload protocol.
pub(crate) struct MapJob {
    stage: MapStage,
    bytes: Vec<u8>,
    offset: usize,
}

#[derive(Clone, Debug)]
pub(crate) enum AnalysisKind {
    History,
    Calendar(i64, f64),
    Stats(String, f64),
    Pmc(f64),
    Activity(String),
    Story(String),
    Exposure(exposure::Search),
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
    /// Why there is no answer, told once the page is open.
    refused: Option<String>,
}

impl AnalysisJob {
    fn new(kind: AnalysisKind) -> AnalysisJob {
        AnalysisJob {
            kind,
            stage: AnalysisStage::Profile,
            names: Vec::new(),
            next: 0,
            prepared: false,
            refused: None,
        }
    }
}

pub(crate) fn analysis_source(source: &str) -> bool {
    matches!(
        source,
        "history" | "calendar" | "stats" | "pmc" | "analysis" | "story" | "exposure"
    )
}

impl Tornante {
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
            json!({ "path": profile::FILE, "bytes": B64.encode(next.bytes()) }),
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
            climbs: Vec::new(),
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
                let climbs = crate::gpx_climbs::climbs(&bytes);
                self.course_job = Some(CourseJob {
                    stage: CourseStage::Upload,
                    climbs,
                });
                self.exchange("PUT", "/api/course", &bytes, 0, 120_000)
                    .map_err(DataError::Unavailable)
            }
            CourseStage::Upload => {
                let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
                let reply = device::response(&raw).map_err(DataError::Unavailable)?;
                if !(200..300).contains(&reply.status) {
                    return Err(DataError::Unavailable(course_error(
                        reply.status,
                        reply.body,
                    )));
                }
                if job.climbs.is_empty() {
                    return Ok(Answer::Now(
                        Done {
                            ok: true,
                            text: "Route loaded".into(),
                        }
                        .to_value(),
                    ));
                }
                self.course_job = Some(CourseJob {
                    stage: CourseStage::ClearClimbs,
                    climbs: job.climbs,
                });
                self.exchange("DELETE", "/api/climbs", b"", 0, 15_000)
                    .map_err(DataError::Unavailable)
            }
            CourseStage::ClearClimbs => {
                let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
                let reply = device::response(&raw).map_err(DataError::Unavailable)?;
                if !(200..300).contains(&reply.status) {
                    return Err(DataError::Unavailable(
                        "The bike computer could not clear the old climb plan.".into(),
                    ));
                }
                self.send_climb(job, 0)
            }
            CourseStage::Climbs(index) => {
                let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
                let reply = device::response(&raw).map_err(DataError::Unavailable)?;
                if !(200..300).contains(&reply.status) {
                    return Err(DataError::Unavailable(
                        "The bike computer could not save the climb plan.".into(),
                    ));
                }
                self.send_climb(job, index + 1)
            }
        }
    }

    fn send_climb(&mut self, job: CourseJob, index: usize) -> Result<Answer, DataError> {
        let Some(climb) = job.climbs.get(index).cloned() else {
            return Ok(Answer::Now(
                Done {
                    ok: true,
                    text: "Route loaded".into(),
                }
                .to_value(),
            ));
        };
        self.course_job = Some(CourseJob {
            stage: CourseStage::Climbs(index),
            climbs: job.climbs,
        });
        let path = format!(
            "/api/climbs?name={}&lat_e7={}&lon_e7={}&length_m={}&gain_m={}&category={}",
            crate::climbs::percent_encode(&climb.name),
            climb.lat_e7,
            climb.lon_e7,
            climb.length_m,
            climb.gain_m,
            climb.category,
        );
        self.exchange("PUT", &path, b"", 0, 15_000)
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn download_climb_plan(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let url = arg(args, 0);
        if url.is_empty() {
            return Err(DataError::Unavailable("Enter a climb plan URL.".into()));
        }
        self.plan_job = Some(PlanJob {
            stage: PlanStage::Download,
            climbs: Vec::new(),
        });
        Ok(crate::native(json!({ "op": "downloadMap", "url": url })))
    }

    pub(crate) fn load_plan_resume(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let Some(job) = self.plan_job.take() else {
            return Err(DataError::Unavailable("The climb plan request was lost.".into()));
        };
        match job.stage {
            PlanStage::Download => {
                let reply = self.module_reply(outcome).map_err(DataError::Unavailable)?;
                let path = reply["path"]
                    .as_str()
                    .ok_or_else(|| DataError::Unavailable("The climb plan download returned no file.".into()))?
                    .to_string();
                self.plan_job = Some(PlanJob {
                    stage: PlanStage::Read,
                    climbs: job.climbs,
                });
                Ok(pass::storage("fs.readFile", json!({ "path": path })))
            }
            PlanStage::Read => {
                let bytes = stored_bytes(outcome).map_err(|why| {
                    DataError::Unavailable(format!("Could not read that climb plan: {why}"))
                })?;
                if bytes.is_empty() || bytes.len() > COURSE_MAX {
                    return Err(DataError::Unavailable("This climb plan is empty or over 4 MB.".into()));
                }
                let climbs = crate::gpx_climbs::climbs(&bytes);
                if climbs.is_empty() {
                    return Err(DataError::Unavailable(
                        "This GPX has no climbs of at least 80 m of gain.".into(),
                    ));
                }
                self.plan_job = Some(PlanJob {
                    stage: PlanStage::Clear,
                    climbs,
                });
                self.exchange("DELETE", "/api/climbs", b"", 0, 15_000)
                    .map_err(DataError::Unavailable)
            }
            PlanStage::Clear => {
                let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
                let reply = device::response(&raw).map_err(DataError::Unavailable)?;
                if !(200..300).contains(&reply.status) {
                    return Err(DataError::Unavailable(
                        "The bike computer could not clear the old climb plan.".into(),
                    ));
                }
                self.send_plan_climb(job, 0)
            }
            PlanStage::Climbs(index) => {
                let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
                let reply = device::response(&raw).map_err(DataError::Unavailable)?;
                if !(200..300).contains(&reply.status) {
                    return Err(DataError::Unavailable(
                        "The bike computer could not save the climb plan.".into(),
                    ));
                }
                self.send_plan_climb(job, index + 1)
            }
        }
    }

    fn send_plan_climb(&mut self, job: PlanJob, index: usize) -> Result<Answer, DataError> {
        let Some(climb) = job.climbs.get(index).cloned() else {
            return Ok(Answer::Now(
                Done {
                    ok: true,
                    text: "Climb plan loaded".into(),
                }
                .to_value(),
            ));
        };
        self.plan_job = Some(PlanJob {
            stage: PlanStage::Climbs(index),
            climbs: job.climbs,
        });
        let path = format!(
            "/api/climbs?name={}&lat_e7={}&lon_e7={}&length_m={}&gain_m={}&category={}",
            crate::climbs::percent_encode(&climb.name),
            climb.lat_e7,
            climb.lon_e7,
            climb.length_m,
            climb.gain_m,
            climb.category,
        );
        self.exchange("PUT", &path, b"", 0, 15_000)
            .map_err(DataError::Unavailable)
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

    pub(crate) fn request_notifications(&mut self) -> Answer {
        crate::native(json!({ "op": "notifications" }))
    }

    pub(crate) fn test_notification(&mut self) -> Answer {
        crate::native(json!({ "op": "testNotification", "text": "Tornante test notification" }))
    }

    pub(crate) fn test_notification_resume(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        self.module_reply(outcome).map_err(DataError::Unavailable)?;
        Ok(Answer::Now(Done { ok: true, text: "Test notification sent".into() }.to_value()))
    }

    pub(crate) fn notification_settings(&mut self) -> Answer {
        crate::native(json!({ "op": "notificationSettings" }))
    }

    pub(crate) fn request_notifications_resume(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let reply = self.module_reply(outcome).map_err(DataError::Unavailable)?;
        let text = match reply["decision"].as_str().unwrap_or("unknown") {
            "allow" => "iPhone notifications allowed",
            "limited" => "Selected iPhone apps allowed",
            "deny" => "Notification forwarding denied",
            "undetermined" => "Notification forwarding has not been decided yet",
            _ => "Notification forwarding is unavailable",
        };
        Ok(Answer::Now(Done { ok: true, text: text.into() }.to_value()))
    }

    pub(crate) fn load_map(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let path = arg(args, 0);
        if path.is_empty() {
            return Err(DataError::Unavailable("Choose an OpenStreetMap map pack.".into()));
        }
        self.map_job = Some(MapJob {
            stage: MapStage::Read,
            bytes: Vec::new(),
            offset: 0,
        });
        Ok(pass::storage("fs.readFile", json!({ "path": path })))
    }

    pub(crate) fn map_catalogue(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let url = arg(args, 0);
        if url.is_empty() {
            return Ok(Answer::Now(MapCatalogue { regions: Vec::new() }.to_value()));
        }
        Ok(crate::native(json!({ "op": "fetchCatalog", "url": url })))
    }

    pub(crate) fn map_catalogue_resume(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let reply = self.module_reply(outcome).map_err(DataError::Unavailable)?;
        let text = reply["text"]
            .as_str()
            .ok_or_else(|| DataError::Unavailable("The map catalogue reply had no text.".into()))?;
        let doc: MapCatalogueDoc = serde_json::from_str(text)
            .map_err(|_| DataError::Unavailable("The map catalogue is not valid JSON.".into()))?;
        let regions = doc
            .regions
            .into_iter()
            .filter(|region| !region.url.is_empty())
            .map(|region| MapRegion { name: region.name, detail: region.detail, url: region.url })
            .collect();
        Ok(Answer::Now(MapCatalogue { regions }.to_value()))
    }

    pub(crate) fn download_map(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let url = arg(args, 0);
        if url.is_empty() {
            return Err(DataError::Unavailable("Enter an OpenStreetMap map pack URL.".into()));
        }
        self.map_job = Some(MapJob {
            stage: MapStage::Download,
            bytes: Vec::new(),
            offset: 0,
        });
        Ok(crate::native(json!({ "op": "downloadMap", "url": url })))
    }

    pub(crate) fn load_map_resume(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let Some(stage) = self.map_job.as_ref().map(|job| job.stage) else {
            return Err(DataError::Unavailable("The map upload was lost.".into()));
        };
        match stage {
            MapStage::Download => {
                let reply = self.module_reply(outcome).map_err(DataError::Unavailable)?;
                let path = reply["path"]
                    .as_str()
                    .ok_or_else(|| DataError::Unavailable("The map pack download returned no file.".into()))?
                    .to_string();
                let job = self.map_job.as_mut().expect("the map upload is present");
                job.stage = MapStage::Read;
                Ok(pass::storage("fs.readFile", json!({ "path": path })))
            }
            MapStage::Read => {
                let bytes = stored_bytes(outcome).map_err(|why| {
                    DataError::Unavailable(format!("Could not read that map pack: {why}"))
                })?;
                if bytes.is_empty() {
                    return Err(DataError::Unavailable("This map pack is empty.".into()));
                }
                let mut meta = Vec::with_capacity(76);
                meta.extend_from_slice(b"VANAMAP1");
                meta.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
                meta.extend_from_slice(&crc32(&bytes).to_le_bytes());
                meta.extend_from_slice(&0u64.to_le_bytes());
                meta.extend_from_slice(b"VANA-MAP        ");
                meta.extend_from_slice(&[0u8; 32]);
                let job = self.map_job.as_mut().expect("the map upload is present");
                job.bytes = bytes;
                job.stage = MapStage::Begin;
                self.exchange("POST", "/api/terrain/begin", &meta, 0, 30_000)
                    .map_err(DataError::Unavailable)
            }
            MapStage::Begin => {
                let (status, body) = self.map_reply(outcome)?;
                if !(200..300).contains(&status) {
                    return Err(DataError::Unavailable(map_error(status, body)));
                }
                let job = self.map_job.as_mut().expect("the map upload is present");
                job.stage = MapStage::Chunk;
                self.map_chunk().map_err(DataError::Unavailable)
            }
            MapStage::Chunk => {
                let (status, body) = self.map_reply(outcome)?;
                if !(200..300).contains(&status) {
                    return Err(DataError::Unavailable(map_error(status, body)));
                }
                let job = self.map_job.as_mut().expect("the map upload is present");
                let sent = (job.bytes.len() - job.offset).min(MAP_CHUNK);
                job.offset += sent;
                let more = job.offset < job.bytes.len();
                if more {
                    self.map_chunk().map_err(DataError::Unavailable)
                } else {
                    job.stage = MapStage::Commit;
                    self.exchange("POST", "/api/terrain/commit", &[], 0, 60_000)
                        .map_err(DataError::Unavailable)
                }
            }
            MapStage::Commit => {
                let (status, body) = self.map_reply(outcome)?;
                if (200..300).contains(&status) {
                    self.map_job = None;
                    Ok(Answer::Now(
                        Done {
                            ok: true,
                            text: "Map pack uploaded".into(),
                        }
                        .to_value(),
                    ))
                } else {
                    Err(DataError::Unavailable(map_error(status, body)))
                }
            }
        }
    }

    fn map_chunk(&mut self) -> Result<Answer, String> {
        let Some(job) = self.map_job.as_ref() else {
            return Err("The map upload was lost.".into());
        };
        let end = (job.offset + MAP_CHUNK).min(job.bytes.len());
        let body = job.bytes[job.offset..end].to_vec();
        let path = format!("/api/terrain/chunk?offset={}", job.offset);
        self.exchange("POST", &path, &body, 0, 120_000)
    }

    fn map_reply(&mut self, outcome: Outcome) -> Result<(u16, String), DataError> {
        let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
        let reply = device::response(&raw).map_err(DataError::Unavailable)?;
        Ok((reply.status, reply.body.to_string()))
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
            "story" => AnalysisKind::Story(arg(args, 0)),
            "exposure" => AnalysisKind::Exposure(exposure::Search::parse(&arg(args, 0))),
            _ => return Err(DataError::UnknownSource(source.into())),
        };
        self.analysis_jobs
            .insert(source.to_string(), AnalysisJob::new(kind.clone()));
        match self.analysis_continue(source) {
            // An error in the first answer refuses the tap that asked, so
            // the page that would tell it never opens. Any reply will do.
            Err(DataError::Unavailable(why)) => {
                let mut job = AnalysisJob::new(kind);
                job.refused = Some(why);
                self.analysis_jobs.insert(source.to_string(), job);
                Ok(pass::storage("fs.readFile", json!({ "path": MANIFEST })))
            }
            answer => answer,
        }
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
        if let Some(why) = self.analysis_jobs.get_mut(source).and_then(|j| j.refused.take()) {
            self.analysis_jobs.remove(source);
            return Err(DataError::Unavailable(why));
        }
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
        let mut kept = Vec::new();
        for name in &job.names {
            let Some(Ok(fit)) = self.fits.get(name) else {
                continue;
            };
            let Some(RideEntry::Kept { id, .. }) = manifest.rides.get(name) else {
                continue;
            };
            kept.push((name, fit));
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
                let (name, fit) = self.one_ride(&job.names)?;
                analytics::activity(&id, name, fit, rider, tz).to_value()
            }
            AnalysisKind::Story(_) => {
                let (name, fit) = self.one_ride(&job.names)?;
                story::story(&Track::new(fit, analytics::start_of(fit, name)), rider, tz).to_value()
            }
            AnalysisKind::Exposure(search) => {
                let rides: Vec<(&str, Track)> = list
                    .iter()
                    .zip(kept)
                    .map(|(ride, (name, fit))| (ride.id.as_str(), Track::new(fit, analytics::start_of(fit, name))))
                    .collect();
                exposure::exposure(&rides, search, tz).to_value()
            }
        };
        Ok(Answer::Now(value))
    }

    /// The file of the one ride an analysis is about.
    fn one_ride<'a>(&'a self, names: &'a [String]) -> Result<(&'a str, &'a Fit), DataError> {
        let unavailable = |why: String| Err(DataError::Unavailable(why));
        let Some(name) = names.first() else {
            return unavailable("This ride is not on this iPhone yet.".into());
        };
        match self.fits.get(name) {
            Some(Ok(fit)) => Ok((name, fit)),
            Some(Err(why)) => unavailable(format!("This ride's FIT file did not read ({why}).")),
            None => unavailable("This ride's FIT file is not on this iPhone yet.".into()),
        }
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
        AnalysisKind::Exposure(search) => exposure::exposure(&[], search, tz).to_value(),
        AnalysisKind::Activity(_) | AnalysisKind::Story(_) => {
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
        AnalysisKind::Activity(id) | AnalysisKind::Story(id) => m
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
            "Tornante keeps a course on its memory card, and it has no formatted card.".into()
        }
        "full" => "The memory card has no room for the course.".into(),
        "storage" => "The memory card did not take the course. Try again.".into(),
        "memory" => "This Tornante has no memory set aside for a course.".into(),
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

impl Tornante {
    pub(crate) fn screen_answer(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let name = arg(args, 0);
        self.screen_name = if name.is_empty() { "ride/main".into() } else { name };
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
            let head = crate::screens::parse_screens(reply.body, &self.screen_name).map_err(DataError::Unavailable)?;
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
            "layout" => crate::screens::set_layout(&nodes, a as u8, hero),
            _ => Err("Unknown screen edit".to_string()),
        }
        .map_err(DataError::Unavailable)?;
        let path = format!("/api/screens/{}?base={revision}", self.screen_name);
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
        self.send("DELETE", &format!("/api/screens/{}?base={revision}", self.screen_name), "", 0, 15_000)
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
        Some("memory") => "This Tornante has no memory set aside for screens.".into(),
        Some(other) => format!("The bike computer refused the screen ({other})."),
        None => format!("The bike computer answered {status} for the screen."),
    }
}


#[derive(serde::Deserialize)]
struct MapCatalogueDoc {
    #[serde(default)]
    regions: Vec<MapRegionDoc>,
}

#[derive(serde::Deserialize)]
struct MapRegionDoc {
    #[serde(default)]
    name: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    url: String,
}
