//! The road ahead: GPS fixes into the terrain look-ahead, its results into
//! the climb forecast, and the climb near or under way pinned to the ride
//! (`climb_ahead::Pinned`) for the climb page.
//!
//! Composition builds a `Terrain` around a tile arena, both in a block of its
//! own (PSRAM on the device), and hands it to `Runtime::attach_terrain`. Then
//! it calls `Runtime::look_ahead` once per main-loop pass with the owned MMC
//! region. The pack lives in its `TERRAIN` volume (`docs/terrain.md`); each
//! call does one bounded step. Without a `Terrain` or a ready pack the climb
//! page keeps its map-free view.
use super::Runtime;
use device_api::bulk::ReadWrite;
use firmware_services::pack::{self, Pack};
use firmware_services::volume::{self, Extent, Sector, TERRAIN, Volume};
use terrain::route::{Planner, Preferences, Progress, Summary, Work};
use tornante_domain::ride::climb_ahead::{self, Forecast, Pinned};
use tornante_domain::ride::course::heights::Heights;
use tornante_domain::ride::course::nav::Sign;

/// A fix older than this stops the look-ahead (the rider is in a tunnel or
/// the receiver lost the sky).
const FIX_LOST_MS: u64 = 5_000;
/// The tile cache composition gives `Terrain::new`: 512 KiB of 8 KiB pages,
/// room for the road ahead through the densest city tiles.
pub const TERRAIN_ARENA_BYTES: usize = 64 * terrain::PAGE_BYTES;
/// The base-map tile cache arena: 24 pages, room for a dense city tile
/// (at most 96 KiB) and several smaller overview tiles.
pub const MAP_ARENA_BYTES: usize = 24 * terrain::PAGE_BYTES;
/// How often the volume is looked at again for a new or rewritten pack
/// (four sector reads).
const RECHECK_MS: u64 = 10_000;
/// Steps of a route plan a pass takes: up to four tile chunks or 128
/// junctions.
const PLAN_STEPS: usize = 4;
/// How far ahead the road is predicted, metres.
const HORIZON_M: f32 = 10_000.0;
/// The forecast without a map.
static NO_MAP: Forecast = Forecast::NONE;

/// The ready pack in the TERRAIN volume.
#[cfg_attr(not(target_os = "none"), derive(Debug))]
struct Mounted {
    extent: Extent,
    pack: Pack,
    base: u64,
    length: u64,
}

/// A phone map upload writing a new TERRAIN pack sector by sector.
struct Upload {
    writer: pack::Writer,
    extent: Extent,
    length: u64,
    accepted: u64,
    buffered: usize,
}

/// Everything the look-ahead keeps, about 7 KB with the engine and the
/// forecast. Composition places it outside main's stack and statics (PSRAM
/// on the device), which cannot spare that much; `Runtime` holds a reference.
pub struct Terrain {
    engine: terrain::Lookahead<'static>,
    map: Option<&'static mut terrain::MapCache<'static>>,
    planner: Option<Planner<'static>>,
    mounted: Option<Mounted>,
    checked_ms: Option<u64>,
    sector: Sector,
    forecast: Forecast,
    /// When the receiver last had a fresh fix.
    last_fix_ms: Option<u64>,
    /// The last position handed to the engine: a receiver reports about once
    /// a second, the main loop runs far more often, and the matcher's
    /// hysteresis counts fixes, so only a new position is a new fix.
    fed: Option<(i32, i32)>,
    /// The map's climb under way or close, on the ride's odometer; none
    /// outside a recording ride.
    pinned: Option<Pinned>,
    status: Option<terrain::Status>,
    upload: Option<Upload>,
    /// The forecast and pin came from the course's own height profile.
    route_source: bool,
}

state!(Terrain {
    mounted,
    checked_ms,
    sector,
    forecast,
    last_fix_ms,
    fed,
    pinned,
    status,
});

impl Terrain {
    /// The look-ahead around a tile cache (`TERRAIN_ARENA_BYTES`), the
    /// base-map tile cache (`MAP_ARENA_BYTES`) and the route planner's
    /// memory. Without the last no route is planned.
    pub fn new(
        arena: &'static mut [u8],
        map: Option<&'static mut terrain::MapCache<'static>>,
        plans: Option<&'static mut Work>,
    ) -> Self {
        Self {
            engine: terrain::Lookahead::new(arena, HORIZON_M),
            map,
            planner: plans.map(Planner::new),
            mounted: None,
            checked_ms: None,
            sector: [0; 512],
            forecast: Forecast::NONE,
            last_fix_ms: None,
            fed: None,
            pinned: None,
            status: None,
            upload: None,
            route_source: false,
        }
    }

    /// Start over as if new, keeping the tile arena: no fix, no pack, no
    /// forecast.
    pub fn reset(&mut self) {
        self.engine.lost();
        self.engine.reset();
        if let Some(map) = self.map.as_deref_mut() {
            map.clear();
        }
        self.drop_plan();
        self.mounted = None;
        self.checked_ms = None;
        self.sector = [0; 512];
        self.forecast.forget();
        self.forecast.map = false;
        self.last_fix_ms = None;
        self.fed = None;
        self.pinned = None;
        self.status = None;
        self.upload = None;
        self.route_source = false;
    }

    /// Another route was selected: drop its pinned climb, and without a pack
    /// forget the old route's forecast at once.
    pub(super) fn route_selected(&mut self) {
        self.pinned = None;
        if self.mounted.is_none() {
            self.forecast.forget();
            self.route_source = false;
        }
    }
}

impl Terrain {
    /// Plan a route between two micro-degree points over the terrain pack,
    /// dropping any plan under way. `look_ahead` works on it from its next
    /// pass. False without a pack or the planner's memory.
    pub(super) fn plan(
        &mut self,
        from: terrain::Point,
        to: terrain::Point,
        wants: Preferences,
    ) -> bool {
        let ready = self.upload.is_none() && self.mounted.is_some();
        let Some(planner) = self.planner.as_mut().filter(|_| ready) else {
            return false;
        };
        planner.start(from, to, wants);
        true
    }

    /// The route asked for, or `Progress::Idle` once it is dropped, as when
    /// the pack changes under it.
    pub(super) fn planned(&self) -> (Progress, &[terrain::Point], Summary) {
        self.planner
            .as_ref()
            .map_or((Progress::Idle, &[], Summary::default()), |planner| {
                (planner.progress(), planner.points(), planner.summary())
            })
    }

    pub(super) fn drop_plan(&mut self) {
        if let Some(planner) = &mut self.planner {
            planner.cancel();
        }
    }

    fn begin_upload(
        &mut self,
        media: &mut impl ReadWrite,
        spec: pack::Spec,
    ) -> Result<(), pack::Error> {
        let mut terrain =
            volume::open(media, &TERRAIN, &mut self.sector).map_err(|_| pack::Error::State)?;
        let extent = terrain.extent();
        let writer = pack::begin(&mut terrain, spec, &mut self.sector)?;
        self.reset();
        self.upload = Some(Upload {
            writer,
            extent,
            length: spec.length,
            accepted: 0,
            buffered: 0,
        });
        Ok(())
    }

    fn write_upload(
        &mut self,
        media: &mut impl ReadWrite,
        bytes: &[u8],
    ) -> Result<u64, pack::Error> {
        let result = {
            let Terrain {
                upload: slot,
                sector: buffer,
                ..
            } = self;
            let Some(upload) = slot.as_mut() else {
                return Err(pack::Error::State);
            };
            if bytes.len() as u64 > upload.length.saturating_sub(upload.accepted) {
                return Err(pack::Error::Range);
            }
            let mut failed = None;
            let mut offset = 0usize;
            while offset < bytes.len() {
                let take = (512 - upload.buffered).min(bytes.len() - offset);
                buffer[upload.buffered..upload.buffered + take]
                    .copy_from_slice(&bytes[offset..offset + take]);
                upload.buffered += take;
                offset += take;
                upload.accepted += take as u64;
                if upload.buffered == 512 {
                    let index = upload.writer.cursor();
                    let mut volume = Volume::new(media, upload.extent);
                    if let Err(error) = upload.writer.write(&mut volume, index, &*buffer) {
                        failed = Some(error);
                        break;
                    }
                    upload.buffered = 0;
                }
            }
            match failed {
                Some(error) => Err(error),
                None => Ok(upload.accepted),
            }
        };
        if result.is_err() {
            self.upload = None;
        }
        result
    }

    fn commit_upload(&mut self, media: &mut impl ReadWrite) -> Result<(), pack::Error> {
        let Some(mut upload) = self.upload.take() else {
            return Err(pack::Error::State);
        };
        if upload.accepted != upload.length {
            self.upload = Some(upload);
            return Err(pack::Error::Range);
        }
        if upload.buffered > 0 {
            self.sector[upload.buffered..].fill(0);
            let index = upload.writer.cursor();
            let mut volume = Volume::new(media, upload.extent);
            upload.writer.write(&mut volume, index, &self.sector)?;
        }
        let mut volume = Volume::new(media, upload.extent);
        upload.writer.commit(&mut volume, &mut self.sector)?;
        Ok(())
    }

    fn upload_status(&self) -> Option<(u64, u64)> {
        self.upload
            .as_ref()
            .map(|upload| (upload.accepted, upload.length))
    }
}

/// Terrain pack bytes through the volume pack.
struct PackSource<'a, M: ReadWrite> {
    volume: Volume<'a, M>,
    pack: &'a Pack,
    sector: &'a mut Sector,
    base: u64,
    length: u64,
}

impl<M: ReadWrite> terrain::Source for PackSource<'_, M> {
    fn read(&mut self, offset: u64, buf: &mut [u8]) -> Result<(), terrain::Error> {
        let end = offset
            .checked_add(buf.len() as u64)
            .ok_or(terrain::Error::Range)?;
        if end > self.length {
            return Err(terrain::Error::Range);
        }
        let absolute = self.base.checked_add(offset).ok_or(terrain::Error::Range)?;
        match self.pack.read(&mut self.volume, absolute, buf, self.sector) {
            Ok(n) if n == buf.len() => Ok(()),
            Ok(_) | Err(pack::Error::Range) => Err(terrain::Error::Range),
            Err(_) => Err(terrain::Error::Media),
        }
    }
}

/// The ready pack in `media`'s TERRAIN volume, if there is one. Its tag
/// (`CHILE-TERRAIN-V1`) is the host's label; the engine checks the terrain
/// header's own magic and version and treats anything else as no pack.
#[inline(never)]
fn find_pack(
    media: &mut impl ReadWrite,
    sector: &mut Sector,
    fix: Option<(i32, i32)>,
) -> Option<Mounted> {
    let mut terrain = volume::open(media, &TERRAIN, sector).ok()?;
    let extent = terrain.extent();
    let pack = pack::open(&mut terrain, sector).ok()?;
    let len = pack.len();
    let mut header = [0u8; 512];
    if pack.read(&mut terrain, 0, &mut header, sector).ok()? != 512 {
        return None;
    }
    if &header[..16] == terrain::areas::MAGIC {
        let container = terrain::areas::Header::parse(&header).ok()?;
        if container.total as u64 != len {
            return None;
        }
        let mut best: Option<terrain::areas::AreaEntry> = None;
        for index in 0..container.count {
            let offset = u64::from(container.entries)
                + u64::from(index) * terrain::areas::ENTRY_BYTES as u64;
            let mut raw = [0u8; terrain::areas::ENTRY_BYTES];
            if pack.read(&mut terrain, offset, &mut raw, sector).ok()?
                != terrain::areas::ENTRY_BYTES
            {
                return None;
            }
            let entry = terrain::areas::AreaEntry::parse(&raw).ok()?;
            if u64::from(entry.offset) < offset
                || u64::from(entry.offset) + u64::from(entry.length) > len
                || entry.offset % 512 != 0
            {
                return None;
            }
            best = terrain::areas::prefer(best, entry, fix);
        }
        let entry = best?;
        if pack
            .read(&mut terrain, u64::from(entry.offset), &mut header, sector)
            .ok()?
            != 512
        {
            return None;
        }
        let area = terrain::Header::parse(&header).ok()?;
        if u64::from(area.total) > u64::from(entry.length) {
            return None;
        }
        return Some(Mounted {
            extent,
            pack,
            base: u64::from(entry.offset),
            length: u64::from(entry.length),
        });
    }
    let _ = terrain::Header::parse(&header).ok()?;
    Some(Mounted {
        extent,
        pack,
        base: 0,
        length: len,
    })
}

/// The forecast in `terrain`, or the map-free one: borrows only that field,
/// so the frame can hold it while the rest of `Runtime` changes.
pub(super) fn forecast_of<'a>(terrain: &'a Option<&'static mut Terrain>) -> &'a Forecast {
    terrain.as_deref().map_or(&NO_MAP, |state| &state.forecast)
}

/// The pinned climb in `terrain`, borrowing only that field.
pub(super) fn pinned_of<'a>(terrain: &'a Option<&'static mut Terrain>) -> Option<&'a Pinned> {
    terrain.as_deref().and_then(|state| state.pinned.as_ref())
}

impl Runtime {
    /// Give the look-ahead its state and tile cache; without them it never
    /// runs.
    pub fn attach_terrain(&mut self, terrain: &'static mut Terrain) {
        self.lookahead = Some(terrain);
    }

    /// Hand the look-ahead's block back, for a host that reuses it.
    pub fn detach_terrain(&mut self) -> Option<&'static mut Terrain> {
        self.lookahead.take()
    }

    /// One bounded step of the look-ahead against the TERRAIN volume of the
    /// owned region `media`.
    pub fn look_ahead(&mut self, media: &mut impl ReadWrite, now: u64) -> terrain::Status {
        if self.format.holds_host_storage() {
            return terrain::Status::NoPack;
        }
        let Some(state) = self.lookahead.as_deref_mut() else {
            return terrain::Status::NoPack;
        };
        if state.upload.is_some() {
            state.status = Some(terrain::Status::NoPack);
            state.forecast.forget();
            state.forecast.map = false;
            return terrain::Status::NoPack;
        }
        let fix = self
            .readings
            .live
            .location_e7
            .map(|(lat, lon)| (lat / 10, lon / 10));
        let media = &mut super::pace::Touched::new(media);
        let engine = &mut state.engine;
        match self.readings.live.location_e7 {
            Some((lat, lon)) => {
                if state.fed != Some((lat, lon)) {
                    state.fed = Some((lat, lon));
                    engine.fix(terrain::Fix::from_e7(lat, lon, now));
                }
                state.last_fix_ms = Some(now);
            }
            None => {
                if state
                    .last_fix_ms
                    .is_some_and(|at| now.saturating_sub(at) > FIX_LOST_MS)
                {
                    engine.lost();
                    state.last_fix_ms = None;
                    state.fed = None;
                }
            }
        }
        if state
            .checked_ms
            .is_none_or(|at| now.saturating_sub(at) >= RECHECK_MS)
        {
            state.checked_ms = Some(now);
            let found = find_pack(media, &mut state.sector, fix);
            let same = match (&found, &state.mounted) {
                (Some(new), Some(old)) => {
                    new.extent == old.extent
                        && new.pack.header() == old.pack.header()
                        && new.base == old.base
                        && new.length == old.length
                }
                (None, None) => true,
                _ => false,
            };
            // A new, rewritten or removed pack starts the look-ahead over, as
            // does a pack the engine gave up on after repeated read errors.
            if !same || (found.is_some() && state.status == Some(terrain::Status::NoPack)) {
                engine.reset();
                if let Some(planner) = &mut state.planner {
                    planner.cancel();
                }
            }
            state.mounted = found;
        }
        let status = match &state.mounted {
            Some(mounted) => {
                let mut source = PackSource {
                    volume: Volume::new(media, mounted.extent),
                    pack: &mounted.pack,
                    sector: &mut state.sector,
                    base: mounted.base,
                    length: mounted.length,
                };
                match state.planner.as_mut() {
                    // The forecast waits while a route is planned: they share
                    // the tile being read.
                    Some(planner)
                        if planner.progress() == Progress::Working && engine.pack().is_some() =>
                    {
                        for _ in 0..PLAN_STEPS {
                            if engine.plan(planner, &mut source) != Progress::Working {
                                break;
                            }
                        }
                        terrain::Status::Working
                    }
                    _ => engine.step(&mut source),
                }
            }
            None => terrain::Status::NoPack,
        };
        let pack = engine.pack().map(|(id, header)| (id, *header));
        if let Some(track) = self.track.as_deref_mut() {
            track.fetch_roads(engine, self.micros_clock);
            track.select_base();
            track.base_hold(pack.map(|(id, _)| id));
        }
        if let (Some((_, header)), Some(track)) = (pack, self.track.as_deref_mut()) {
            let wants = track.base_wants();
            if !wants.is_empty() {
                let Terrain {
                    map,
                    sector,
                    mounted,
                    ..
                } = state;
                if let Some(map) = map.as_deref_mut() {
                    for &key in &wants {
                        if track.base_holds(key) {
                            continue;
                        }
                        match map.get(key) {
                            terrain::MapLookup::Ready(tile) => {
                                let _ = track.base_insert(&wants, key, tile);
                                break;
                            }
                            terrain::MapLookup::Absent => {
                                if let Some(mounted) = mounted.as_ref() {
                                    let mut source = PackSource {
                                        volume: Volume::new(media, mounted.extent),
                                        pack: &mounted.pack,
                                        sector,
                                        base: mounted.base,
                                        length: mounted.length,
                                    };
                                    let _ = map.step(&mut source, &header, key);
                                }
                                break;
                            }
                            terrain::MapLookup::Missing => {}
                        }
                    }
                }
            }
        }
        state.status = Some(status);
        state.forecast.map = status != terrain::Status::NoPack;
        let route = {
            let track = self.track.as_deref();
            track.and_then(|track| {
                let heights: &Heights = track.heights;
                if heights.is_empty() {
                    return None;
                }
                let to_end = track.follower.to_end_m()?;
                if matches!(track.follower.shown(now).sign, Sign::OffCourse { .. }) {
                    return None;
                }
                Some((heights, u64::from(to_end) * 1000))
            })
        };
        let to_end_mm = route.map(|(_, to_end_mm)| to_end_mm);
        let fresh = if let Some((heights, to_end_mm)) = route {
            state.route_source = true;
            state.forecast.follow_route(heights, to_end_mm)
        } else if status == terrain::Status::NoPack {
            let was_route = core::mem::take(&mut state.route_source);
            // No pack, or one the engine gave up on: the last forecast is
            // stale, and the page falls back to the barometer.
            state.forecast.forget();
            if was_route {
                state.pinned = None;
            }
            false
        } else {
            let was_route = core::mem::take(&mut state.route_source);
            // The pack cannot go on with a pin only the route's heights fill.
            if was_route && state.pinned.as_ref().is_some_and(Pinned::coarse) {
                state.pinned = None;
            }
            state.forecast.update(engine.ahead())
        };
        self.storage_worked |= media.touched;
        self.pin_climb(fresh, now);
        if fresh && let Some(to_end_mm) = to_end_mm {
            self.survey_climb(to_end_mm);
        }
        status
    }

    pub(super) fn begin_terrain_upload(
        &mut self,
        media: &mut impl ReadWrite,
        spec: pack::Spec,
    ) -> Result<(), pack::Error> {
        let Some(state) = self.lookahead.as_deref_mut() else {
            return Err(pack::Error::State);
        };
        state.begin_upload(media, spec)
    }

    pub(super) fn write_terrain_upload(
        &mut self,
        media: &mut impl ReadWrite,
        bytes: &[u8],
    ) -> Result<u64, pack::Error> {
        let Some(state) = self.lookahead.as_deref_mut() else {
            return Err(pack::Error::State);
        };
        state.write_upload(media, bytes)
    }

    pub(super) fn commit_terrain_upload(
        &mut self,
        media: &mut impl ReadWrite,
    ) -> Result<(), pack::Error> {
        let Some(state) = self.lookahead.as_deref_mut() else {
            return Err(pack::Error::State);
        };
        state.commit_upload(media)
    }

    pub(super) fn abort_terrain_upload(&mut self) {
        if let Some(state) = self.lookahead.as_deref_mut() {
            state.upload = None;
        }
    }

    pub(super) fn terrain_upload_status(&self) -> Option<(u64, u64)> {
        self.lookahead
            .as_deref()
            .and_then(|state| state.upload_status())
    }

    /// A climb past the forecast's reach takes the rest from the route.
    fn survey_climb(&mut self, to_end_mm: u64) {
        let odometer = self.ride.totals().distance_mm();
        if let Some(track) = self.track.as_deref()
            && let Some(state) = self.lookahead.as_deref_mut()
            && let Some(pin) = &mut state.pinned
        {
            pin.survey(track.heights, to_end_mm, odometer);
        }
    }

    /// Pin the map's climb to the ride while one is recording, looking at
    /// the forecast if it is `fresh`; a ride's odometer starts over with each
    /// ride, so no pin outlives one.
    pub(super) fn pin_climb(&mut self, fresh: bool, now: u64) {
        let recording = self.recorder_busy();
        let odometer = self.ride.totals().distance_mm();
        let Some(state) = self.lookahead.as_deref_mut() else {
            return;
        };
        if recording {
            let forecast = fresh.then_some(&state.forecast);
            let was_pinned = state.pinned.is_some();
            climb_ahead::follow(&mut state.pinned, forecast, odometer);
            if !was_pinned && let Some(pin) = &state.pinned {
                let _ = pin.summary().category();
                self.navigation
                    .toast("CLIMB", tornante_draw::chrome::Tone::Info, now);
                self.display.redraw();
            }
        } else {
            state.pinned = None;
        }
    }

    /// What the look-ahead did last: no pack, off the map, working or idle.
    pub fn terrain_status(&self) -> Option<terrain::Status> {
        self.lookahead.as_deref().and_then(|state| state.status)
    }

    /// The forecast the climb page draws.
    pub fn forecast(&self) -> &Forecast {
        forecast_of(&self.lookahead)
    }

    /// Pin the forecast's climb as a recording ride would, for tests that
    /// stand in for the engine.
    #[cfg(test)]
    pub(super) fn pin_for_test(&mut self, fresh: bool) {
        let odometer = self.ride.totals().distance_mm();
        let state = self
            .lookahead
            .as_deref_mut()
            .expect("tests attach a Terrain first");
        let forecast = fresh.then_some(&state.forecast);
        climb_ahead::follow(&mut state.pinned, forecast, odometer);
    }

    /// The forecast, for tests that stand in for the engine.
    #[cfg(test)]
    pub(super) fn forecast_mut(&mut self) -> &mut Forecast {
        &mut self
            .lookahead
            .as_deref_mut()
            .expect("tests attach a Terrain first")
            .forecast
    }
}
