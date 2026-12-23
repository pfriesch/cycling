//! Phone map upload: stream a terrain pack into the TERRAIN volume in
//! bounded requests, with resumable offsets and a committing CRC check.

use super::*;

/// Phone map upload begin metadata: `VANAMAP1`, length, crc, stamp, tag and
/// digest.
const TERRAIN_META: usize = 76;
const TERRAIN_META_MAGIC: &[u8; 8] = b"VANAMAP1";

impl Runtime {
    pub(super) fn terrain_status_json(&self) -> heapless::String<96> {
        let mut json = heapless::String::new();
        match self.terrain_upload_status() {
            Some((offset, length)) => {
                let _ = write!(
                    json,
                    r#"{{"state":"writing","length":{length},"offset":{offset}}}"#
                );
            }
            None => {
                let _ = json.push_str(r#"{"state":"idle","length":0,"offset":0}"#);
            }
        }
        json
    }

    pub(super) fn terrain_status_reply(&mut self, id: u32) {
        let json = self.terrain_status_json();
        self.reply(id, 200, Some(json.as_str()));
    }

    pub(super) fn start_terrain_begin(&mut self, request: &Request) {
        let id = request.id;
        if request.body as usize != TERRAIN_META {
            return self.reply(
                id,
                400,
                Some(r#"{"error":"metadata","detail":"76-byte VANAMAP1 metadata required"}"#),
            );
        }
        if self.terrain_upload_status().is_some() {
            return self.reply(id, 409, Some(r#"{"error":"uploading"}"#));
        }
        log::info!(target: "phone", "TORNANTE_PHONE terrain_begin bytes={}", request.body);
        self.phone.w().text.clear();
        self.phone.w().job = Job::TerrainBegin { id, received: 0 };
    }

    pub(super) fn progress_terrain_begin(
        &mut self,
        server: &mut impl Server,
        bulk: &mut impl ReadWrite,
        now: u64,
    ) {
        let Job::TerrainBegin { id, received } =
            core::mem::replace(&mut self.phone.w().job, Job::Idle)
        else {
            return;
        };
        let Some(body) = server.request().filter(|r| r.id == id).map(|r| r.body) else {
            return;
        };
        let before = received;
        let received = self.take_body(server, id, received, body, now);
        if received > before
            && let Some(session) = self.phone.session.as_mut()
        {
            session.last_request_ms = now;
        }
        if received < body {
            self.phone.w().job = Job::TerrainBegin { id, received };
            return;
        }
        let Some(spec) = parse_terrain_meta(&self.phone.w().text) else {
            return self.reply(id, 400, Some(r#"{"error":"metadata"}"#));
        };
        match self.begin_terrain_upload(bulk, spec) {
            Ok(()) => self.terrain_status_reply(id),
            Err(error) => {
                log::warn!(target: "phone", "TORNANTE_PHONE terrain_begin_failed error={error:?}");
                let (status, json) = match error {
                    pack::Error::Range => (507, r#"{"error":"too_large"}"#),
                    pack::Error::Media(_) => (503, r#"{"error":"storage"}"#),
                    _ => (503, r#"{"error":"unavailable"}"#),
                };
                self.reply(id, status, Some(json));
            }
        }
    }

    pub(super) fn start_terrain_chunk(&mut self, request: &Request) {
        let id = request.id;
        if request.body == 0 {
            return self.reply(id, 400, Some(r#"{"error":"empty"}"#));
        }
        let Some(offset) =
            query_value(&request.query, "offset").and_then(|v| v.parse::<u64>().ok())
        else {
            return self.reply(id, 400, Some(r#"{"error":"offset"}"#));
        };
        let Some((accepted, _)) = self.terrain_upload_status() else {
            return self.reply(id, 409, Some(r#"{"error":"no_upload"}"#));
        };
        if offset != accepted {
            let mut json = heapless::String::<64>::new();
            let _ = write!(json, r#"{{"error":"offset","offset":{accepted}}}"#);
            return self.reply(id, 409, Some(json.as_str()));
        }
        log::info!(
            target: "phone",
            "TORNANTE_PHONE terrain_chunk offset={offset} bytes={}",
            request.body
        );
        self.phone.w().job = Job::TerrainChunk {
            id,
            received: 0,
            offset,
            failed: false,
        };
    }

    pub(super) fn progress_terrain_chunk(
        &mut self,
        server: &mut impl Server,
        bulk: &mut impl ReadWrite,
        now: u64,
    ) {
        let Job::TerrainChunk {
            id,
            mut received,
            offset,
            mut failed,
        } = core::mem::replace(&mut self.phone.w().job, Job::Idle)
        else {
            return;
        };
        let Some(body) = server.request().filter(|r| r.id == id).map(|r| r.body) else {
            return;
        };
        let before = received;
        let mut piece = [0u8; UPLOAD_PIECE];
        for _ in 0..UPLOAD_READS {
            let wanted = (body - received).min(UPLOAD_PIECE as u32) as usize;
            let n = server.read(id, &mut piece[..wanted]);
            if n == 0 {
                break;
            }
            received += n as u32;
            if !failed && let Err(error) = self.write_terrain_upload(bulk, &piece[..n]) {
                log::warn!(target: "phone", "TORNANTE_PHONE terrain_write_failed error={error:?}");
                failed = true;
            }
        }
        if received > before
            && let Some(session) = self.phone.session.as_mut()
        {
            session.last_request_ms = now;
        }
        if received < body {
            self.phone.w().job = Job::TerrainChunk {
                id,
                received,
                offset,
                failed,
            };
            return;
        }
        let _ = offset;
        if failed {
            return self.reply(id, 507, Some(r#"{"error":"write"}"#));
        }
        self.terrain_status_reply(id);
    }

    pub(super) fn commit_terrain(&mut self, request: &Request, bulk: &mut impl ReadWrite) {
        let id = request.id;
        let Some((accepted, length)) = self.terrain_upload_status() else {
            return self.reply(id, 409, Some(r#"{"error":"no_upload"}"#));
        };
        if accepted != length {
            let mut json = heapless::String::<64>::new();
            let _ = write!(
                json,
                r#"{{"error":"incomplete","offset":{accepted},"length":{length}}}"#
            );
            return self.reply(id, 409, Some(json.as_str()));
        }
        match self.commit_terrain_upload(bulk) {
            Ok(()) => {
                log::info!(target: "phone", "TORNANTE_PHONE terrain_commit length={length}");
                let mut json = heapless::String::<64>::new();
                let _ = write!(json, r#"{{"state":"ready","length":{length}}}"#);
                self.reply(id, 200, Some(json.as_str()));
            }
            Err(error) => {
                log::warn!(target: "phone", "TORNANTE_PHONE terrain_commit_failed error={error:?}");
                self.reply(id, 422, Some(r#"{"error":"invalid"}"#));
            }
        }
    }
}

fn parse_terrain_meta(bytes: &[u8]) -> Option<pack::Spec> {
    if bytes.len() != TERRAIN_META || &bytes[..8] != TERRAIN_META_MAGIC {
        return None;
    }
    let length = u64::from_le_bytes(bytes[8..16].try_into().ok()?);
    let crc = u32::from_le_bytes(bytes[16..20].try_into().ok()?);
    let stamp = u64::from_le_bytes(bytes[20..28].try_into().ok()?);
    let mut tag = [0u8; 16];
    tag.copy_from_slice(&bytes[28..44]);
    let mut digest = [0u8; 32];
    digest.copy_from_slice(&bytes[44..76]);
    Some(pack::Spec {
        length,
        crc,
        tag,
        digest,
        stamp,
    })
}
