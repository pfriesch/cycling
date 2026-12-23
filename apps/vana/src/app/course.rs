//! An upload empties the course while it streams in, so one that fails or is
//! cut off reads the stored course back.
use super::Runtime;
use super::cues::Cue;
use super::lookahead::Terrain;
pub use crate::screens::ride::MapFrame;
use crate::screens::ride::map::{Ground, Steeps};
use crate::screens::ride::{Fetched, FilledMap, MapCache, MapZoom, Track};
use device_api::bulk::ReadWrite;
use firmware_services::why;
use terrain::{MapKey, PackId};
use vana_domain::kept;
use vana_domain::kept::course::{Kept, Seen};
use vana_domain::ride::breadcrumb::rebuild::Rebuild;
use vana_domain::ride::breadcrumb::{Breadcrumb, Fix};
use vana_domain::ride::course::follow::{Follower, Input};
use vana_domain::ride::course::nav::{Event, Navigation, Sign, Way};
use vana_domain::ride::course::route_leg::{self, RouteLeg};
use vana_domain::ride::course::stored::{self, Finder, Finding};
use vana_domain::ride::course::turns::Turn;
use vana_domain::ride::course::{self, Course};
use vana_domain::ride::current::{Outing, Ride};
use vana_domain::ride::journal::Read;
use vana_domain::ride::log::{Slot, Status, decode};
use vana_domain::ride::medium::Medium;
use vana_draw::chrome::{Toast, Tone};

pub use vana_domain::ride::breadcrumb::Crumb;

/// Points the breadcrumb keeps: 48 KiB, thinned to fit a ride of any length.
pub const TRACK_CRUMBS: usize = 4096;
const NUDGE_MS: u64 = 2 * super::presentation::TOAST_MS;
/// Slots the rebuild reads per tick, as the history replay does.
const REBUILD_INTERNAL: usize = 32;
const REBUILD_BULK: usize = 8;

/// A ride a restart cut short, whose track the next ride picks up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Resume {
    None,
    /// A restart closed ride `ride_id` on `medium` as recovered; the next
    /// ride there reads its track back.
    Waiting {
        medium: Medium,
        ride_id: u32,
    },
    /// The ride under way is reading the track back from `medium`.
    Reading {
        medium: Medium,
        rebuild: Rebuild,
    },
}

impl Resume {
    /// What the next ride on `ride`'s medium picks up, while none is open.
    fn waiting(ride: &Ride) -> Self {
        let medium = ride.medium();
        let recorder = ride.recorder(medium);
        if recorder.status() != Status::Recovered || recorder.recovering() {
            return Self::None;
        }
        let last = usize::from(recorder.summary_count()).saturating_sub(1);
        match recorder.summary(last) {
            Some(summary) if summary.recovered => Self::Waiting {
                medium,
                ride_id: summary.ride_id,
            },
            _ => Self::None,
        }
    }
}

/// Runs of one piece of the map's work and their time, in microseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timed {
    pub runs: u32,
    pub busy_us: u32,
    pub max_us: u32,
}

impl Timed {
    fn add(&mut self, us: u64) {
        let us = u32::try_from(us).unwrap_or(u32::MAX);
        self.runs = self.runs.saturating_add(1);
        self.busy_us = self.busy_us.saturating_add(us);
        self.max_us = self.max_us.max(us);
    }
}

/// The map's fills (projecting the course and the roads) and road
/// extractions, timed by the composition's microsecond clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MapWork {
    pub fill: Timed,
    pub extract: Timed,
    /// Extracted tiles whose minor roads did not all fit.
    pub cuts: u32,
}

/// The breadcrumb, the course it follows and the open ride they belong to.
pub struct RideTrack {
    breadcrumb: Breadcrumb<'static>,
    follower: Follower<'static>,
    route_leg: RouteLeg,
    outing: Option<Outing>,
    map: MapCache<'static>,
    zoom: MapZoom,
    drag_last: Option<(u16, u16)>,
    /// The loaded course and whether it matches the stored one.
    pub(super) course: &'static mut Course,
    /// Finds the turns of a course while it uploads.
    finder: &'static mut Finder,
    pub(super) kept: Kept,
    resume: Resume,
    pub(super) work: MapWork,
    pub(super) since_attached: MapWork,
}

#[cfg(not(target_os = "none"))]
impl firmware_services::why::State for RideTrack {
    fn fields(&self, out: &mut firmware_services::why::Fields<'_>) {
        out.field("outing", &self.outing);
        out.field("zoom", &self.zoom);
        out.field("resume", &self.resume);
        out.field("work", &self.work);
        out.field("since_attached", &self.since_attached);
        out.owner("breadcrumb", &self.breadcrumb);
        out.owner("follow", &self.follower);
        out.owner("route_leg", &self.route_leg);
        out.owner("course", &*self.course);
        out.owner("course_kept", &self.kept);
    }
}

impl RideTrack {
    /// The way the rider goes; none at rest.
    pub(super) fn heading(&self) -> Option<u16> {
        self.breadcrumb.heading()
    }

    /// Metres left on the course followed.
    pub(super) fn left_m(&self) -> Option<u32> {
        self.follower.to_end_m()
    }

    /// The breadcrumb in `crumbs`, the course and room for it in the
    /// ride's frame in `line`; all may be zeroed memory.
    pub fn new(
        crumbs: &'static mut [Crumb],
        line: &'static mut [Crumb],
        turns: &'static mut [Turn],
        map: &'static mut MapFrame,
        course: &'static mut Course,
        finder: &'static mut Finder,
    ) -> Self {
        Self {
            breadcrumb: Breadcrumb::new(crumbs),
            follower: Follower::new(line, turns),
            route_leg: RouteLeg::default(),
            outing: None,
            map: MapCache::new(map),
            zoom: MapZoom::default(),
            drag_last: None,
            course,
            finder,
            kept: Kept::default(),
            resume: Resume::None,
            work: MapWork::default(),
            since_attached: MapWork::default(),
        }
    }

    /// A tap on the map steps the zoom level (and recentres at automatic).
    pub(super) fn cycle_zoom(&mut self) {
        self.zoom.cycle();
    }

    /// A finger moved to `(x, y)` on the map: pan by the movement since the
    /// last drag point.
    pub(super) fn drag_map(&mut self, x: u16, y: u16) {
        let last = self.drag_last.replace((x, y));
        let Some((lx, ly)) = last else {
            return;
        };
        let (dx, dy) = (i32::from(x) - i32::from(lx), i32::from(y) - i32::from(ly));
        if dx == 0 && dy == 0 {
            return;
        }
        if let Some((heading, px_per_m)) = self.map.last_pose_view() {
            self.zoom
                .pan_by_screen(dx as f32, dy as f32, heading, px_per_m);
        }
    }

    pub(super) fn end_map_drag(&mut self) {
        self.drag_last = None;
    }

    pub(super) fn base_hold(&mut self, pack: Option<PackId>) {
        let frame = self.breadcrumb.frame();
        self.map.base_hold(pack, frame);
    }

    pub(super) fn select_base(&mut self) {
        if let Some(frame) = self.breadcrumb.frame() {
            self.map.select_base(frame);
        }
    }

    pub(super) fn base_wants(&self) -> heapless::Vec<MapKey, 16> {
        self.map.base_wants()
    }

    pub(super) fn base_holds(&self, key: MapKey) -> bool {
        self.map.base_holds(key)
    }

    pub(super) fn base_insert(
        &mut self,
        view: &[MapKey],
        key: MapKey,
        tile: terrain::MapTile<'_>,
    ) -> bool {
        let Some(frame) = self.breadcrumb.frame() else {
            return false;
        };
        self.map.base_insert(view, key, tile, frame)
    }

    pub(super) fn fetch_roads(
        &mut self,
        engine: &mut terrain::Lookahead,
        clock: Option<fn() -> u64>,
    ) {
        let Some(frame) = self.breadcrumb.frame() else {
            return;
        };
        let started = clock.map(|clock| clock());
        let fetched = self.map.fetch_roads(engine, frame);
        if fetched != Fetched::Nothing {
            self.timed(started, clock, |work| &mut work.extract);
        }
        if fetched == Fetched::Cut {
            for work in [&mut self.work, &mut self.since_attached] {
                work.cuts = work.cuts.saturating_add(1);
            }
        }
    }

    fn timed(
        &mut self,
        started: Option<u64>,
        clock: Option<fn() -> u64>,
        which: fn(&mut MapWork) -> &mut Timed,
    ) {
        if let (Some(started), Some(clock)) = (started, clock) {
            let us = clock().saturating_sub(started);
            which(&mut self.work).add(us);
            which(&mut self.since_attached).add(us);
        }
    }
}

impl Runtime {
    /// Read the stored course when it is unread, unless an upload is
    /// replacing it.
    /// Load saved places from FILES when needed. Returns whether they are
    /// available in memory.
    pub(super) fn ensure_climbs(&mut self, media: &mut impl ReadWrite) -> bool {
        if self.climbs_loaded {
            return true;
        }
        if kept::climbs::load(media, &mut self.climbs).is_ok() {
            self.climbs_loaded = true;
            true
        } else {
            false
        }
    }

    pub(super) fn ensure_places(&mut self, media: &mut impl ReadWrite) -> bool {
        if self.places_loaded {
            return true;
        }
        if kept::places::load(media, &mut self.places).is_ok() {
            self.places_loaded = true;
            true
        } else {
            false
        }
    }

    pub(super) fn service_course(&mut self, media: &mut impl ReadWrite, now: u64) {
        if !self.places_loaded && self.place_load_requested && self.ensure_places(media) {
            self.place_load_requested = false;
            self.select_next_place(now);
        }
        if !self.climbs_loaded && self.climbs_load_requested && self.ensure_climbs(media) {
            self.climbs_load_requested = false;
            self.select_next_climb(now);
        }
        let seen = Seen {
            ready: self.ride.bulk().status().usable(),
            uploading: self.phone_uploading(),
        };
        let Some(track) = self.track.as_deref_mut() else {
            return;
        };
        if !track
            .kept
            .service(seen, media, &mut *track.course, now)
            .read
        {
            return;
        }
        course_changed(track, media);
        self.display.redraw();
    }

    /// The loaded course, while one is.
    pub fn course(&self) -> Option<&Course> {
        self.track
            .as_deref()
            .map(|track| &*track.course)
            .filter(|course| !course.is_empty())
    }

    /// Without a track the map says NO TRACK and no course loads.
    pub fn attach_track(&mut self, track: &'static mut RideTrack) {
        self.track = Some(track);
    }

    pub(super) fn observe_track(
        &mut self,
        store: &mut impl vana_domain::ride::storage::RideStorage,
        bulk: &mut impl device_api::bulk::ReadWrite,
        now: u64,
    ) {
        self.follow_course(store, bulk, now);
        if let Some(state) = self.track.as_deref_mut() {
            step_route_leg(state, self.readings.live.speed_mm_s, now);
        }
    }

    fn follow_course(
        &mut self,
        store: &mut impl vana_domain::ride::storage::RideStorage,
        bulk: &mut impl device_api::bulk::ReadWrite,
        now: u64,
    ) {
        let Some(state) = self.track.as_deref_mut() else {
            return;
        };
        let outing = self.ride.outing();
        let riding = outing.is_some();
        if riding && outing != state.outing {
            self.ride_start_e7 = self.readings.live.location_e7;
            state.breadcrumb.reset();
            state.follower.handle(Input::NewRide);
            state.zoom = MapZoom::default();
            state.drag_last = None;
            state.resume = match state.resume {
                Resume::Waiting { medium, ride_id } if medium == self.ride.shown() => {
                    let upper = self.ride.recorder(medium).next_slot();
                    Resume::Reading {
                        medium,
                        rebuild: Rebuild::new(ride_id, upper),
                    }
                }
                _ => Resume::None,
            };
        }
        state.outing = outing;
        if !riding {
            self.ride_start_e7 = None;
            self.back_to_start = false;
            self.place_target = None;
            state.resume = Resume::waiting(&self.ride);
            return;
        }
        if self.ride_start_e7.is_none() {
            self.ride_start_e7 = self.readings.live.location_e7;
        }
        if let Resume::Reading {
            medium,
            mut rebuild,
        } = state.resume
        {
            let live = &self.readings.live;
            let fix = live.location_e7.map(|_| live.utc_ms);
            let done = if medium != self.ride.shown() {
                // A ride that moved to another medium has its fixes there.
                rebuild.settle(&mut state.breadcrumb, fix.flatten());
                true
            } else {
                let upper = self.ride.recorder(medium).next_slot();
                let budget = match medium {
                    Medium::Internal => REBUILD_INTERNAL,
                    Medium::Bulk => REBUILD_BULK,
                };
                let (ride, mut slot) = (&mut self.ride, Slot::default());
                let read = rebuild.step(&mut state.breadcrumb, upper, budget, |index| {
                    match ride.read_slot(medium, store, bulk, index, &mut slot) {
                        Read::Slot => decode(&slot),
                        Read::Invalid | Read::Failed => None,
                    }
                });
                read || match fix {
                    Some(utc_ms) if rebuild.caught_up(upper) => {
                        rebuild.settle(&mut state.breadcrumb, utc_ms);
                        true
                    }
                    _ => false,
                }
            };
            place_course(state, bulk);
            if !done {
                state.resume = Resume::Reading { medium, rebuild };
                return;
            }
            state.breadcrumb.end_replay();
            state.resume = Resume::None;
        }
        let fix = state.breadcrumb.observe(self.readings.reported, now);
        let speed = self.readings.live.speed_mm_s;
        let paused = self.ride.active().status() == Status::Paused;
        if let (Some(Fix { moved: true, .. }), Some(speed), false) = (fix, speed, paused) {
            state.zoom.observe_riding_at(speed);
        }
        let event = state.follower.handle(Input::Observe {
            now,
            fix,
            speed_mm_s: speed,
            paused,
        });
        place_course(state, bulk);
        if state.breadcrumb.take_pass() {
            let playing = self.training.player.is_some();
            if let Some(lap) =
                self.ride
                    .passed_start(self.preferences.options.auto_lap, playing, now)
            {
                self.notices.lap_closed(lap, now);
            }
            self.display.redraw();
        }
        let Some(event) = event else {
            return;
        };
        let target = if self.back_to_start {
            self.back_to_start = false;
            self.ride_start_e7.map(|to| (to, "BACK TO START"))
        } else {
            self.place_target.take().map(|to| (to, "SAVED PLACE"))
        };
        if let Some((to, label)) = target
            && let Some(from) = self.readings.live.location_e7
            && let Some(terrain) = self.lookahead.as_deref_mut()
            && route_to(state, terrain, bulk, from, to)
        {
            self.navigation.toast(label, Tone::Info, now);
            self.display.redraw();
        }
        if event == Event::OffCourse
            && let Some(terrain) = self.lookahead.as_deref_mut()
        {
            let _ = reroute_track(state, terrain, bulk, self.readings.live.location_e7);
        }
        if event == Event::Following {
            let toast = Toast::new("FOLLOWING COURSE", Tone::Good);
            self.navigation.show(toast, NUDGE_MS, now);
        }
        let kind = match event {
            Event::Following | Event::OnCourse => Navigation::OnCourse,
            Event::TurnSoon => Navigation::TurnSoon,
            Event::TurnNow => Navigation::TurnNow,
            Event::OffCourse | Event::StillOff => Navigation::OffCourse,
            Event::Arrived => Navigation::Arrived,
        };
        let state = self.track.as_deref();
        let told = state.and_then(|state| state.follower.told(kind));
        let back = match sign_of(&self.track, now) {
            Sign::OffCourse { back } => back.metres(),
            _ => 0,
        };
        if self.preferences.options.audio_nav {
            self.guide.tell(kind, told, back);
        }
        let way = told.and_then(|told| Way::of(told.glyph));
        let cue = match (kind, way) {
            (Navigation::OnCourse, _) => Cue::OnCourse,
            (Navigation::OffCourse, _) => Cue::OffCourse,
            (Navigation::Arrived, _) => Cue::Arrived,
            (Navigation::TurnSoon, Some(way)) => Cue::TurnSoon(way),
            (Navigation::TurnNow, Some(way)) => Cue::TurnNow(way),
            (Navigation::TurnSoon | Navigation::TurnNow, None) => {
                why!("course.turn_untold", kind);
                return self.display.redraw();
            }
        };
        self.cue(cue, now);
        self.display.redraw();
    }

    /// The rider navigates by ear now: a ride records and follows its
    /// course, so the screen may rest dark. A pause lights it.
    pub(super) fn by_ear(&self) -> bool {
        self.preferences.options.audio_nav
            && self.navigation.page() == crate::screens::workout::Page::Ride
            && self.ride.active().status() == vana_domain::ride::log::Status::Recording
            && self.following()
    }

    /// Ask the next course pass to route back to this ride's start.
    pub(super) fn request_back_to_start(&mut self) {
        self.back_to_start = true;
    }

    pub(super) fn following(&self) -> bool {
        self.track
            .as_deref()
            .is_some_and(|state| state.follower.following())
    }

    pub(super) fn stop_following_from_map(&mut self, now: u64) {
        if let Some(state) = self.track.as_deref_mut()
            && state.follower.following()
        {
            state.follower.handle(Input::LetGo);
            self.navigation.toast("COURSE OFF", Tone::Info, now);
            self.display.redraw();
        }
    }
}

/// Follow the course as it is now, or nothing once it is cleared. Once
/// it is placed, its turns are those stored beside it on `media`, or
/// found by the scan when none of its own are there.
pub(super) fn course_changed(track: &mut RideTrack, media: &mut impl ReadWrite) {
    apply_course(track, media, false);
}

fn reroute_course(track: &mut RideTrack, media: &mut impl ReadWrite) {
    apply_course(track, media, true);
}

fn apply_course(track: &mut RideTrack, media: &mut impl ReadWrite, reroute: bool) {
    let course = &*track.course;
    let mut read =
        |turns: &mut [Turn]| match kept::course::load_turns(media, course::key(course), turns) {
            Ok(Some(stored)) => {
                log::info!(
                    target: "sdk.course",
                    "turns_stored count={} full={}",
                    stored.count,
                    stored.full
                );
                Some((stored.count, stored.full))
            }
            Ok(None) => {
                log::info!(target: "sdk.course", "turns_scanned");
                None
            }
            Err(error) => {
                log::warn!(target: "sdk.course", "turns_not_read error={error:?}");
                None
            }
        };
    if reroute {
        track.follower.handle(Input::Reroute {
            points: course.points(),
            frame: track.breadcrumb.frame(),
            read: &mut read,
        });
    } else {
        track.follower.handle(Input::Course {
            points: course.points(),
            frame: track.breadcrumb.frame(),
            read: &mut read,
        });
    }
}

/// Replace the followed course with a terrain-graph route to its nearest
/// point, then rejoin. Returns whether a new course was set.
fn reroute_track(
    track: &mut RideTrack,
    terrain: &mut Terrain,
    media: &mut impl ReadWrite,
    fix: Option<(i32, i32)>,
) -> bool {
    let Some((lat_e7, lon_e7)) = fix else {
        return false;
    };
    let points = track.course.points();
    let Some((target_index, target)) = points.iter().enumerate().min_by_key(|(_, point)| {
        let dlat = i64::from(point.lat_e7 - lat_e7);
        let dlon = i64::from(point.lon_e7 - lon_e7);
        dlat * dlat + dlon * dlon
    }) else {
        return false;
    };
    let target = *target;
    let mut tail = [course::Point {
        lat_e7: 0,
        lon_e7: 0,
    }; 128];
    let mut tail_len = 0;
    for point in points.iter().skip(target_index + 1) {
        if tail_len == tail.len() {
            break;
        }
        tail[tail_len] = *point;
        tail_len += 1;
    }
    route_to_continued(
        track,
        terrain,
        media,
        (lat_e7, lon_e7),
        (target.lat_e7, target.lon_e7),
        &tail[..tail_len],
    )
}

/// Replace the followed course with a terrain-graph route from `from` to
/// `to`, both 1e-7 degrees, then rejoin. Returns whether a new course was set.
fn route_to(
    track: &mut RideTrack,
    terrain: &mut Terrain,
    media: &mut impl ReadWrite,
    from: (i32, i32),
    to: (i32, i32),
) -> bool {
    route_to_continued(track, terrain, media, from, to, &[])
}

fn route_to_continued(
    track: &mut RideTrack,
    terrain: &mut Terrain,
    media: &mut impl ReadWrite,
    from: (i32, i32),
    to: (i32, i32),
    tail: &[course::Point],
) -> bool {
    let from = terrain::Point {
        lat: from.0 / 10,
        lon: from.1 / 10,
    };
    let to = terrain::Point {
        lat: to.0 / 10,
        lon: to.1 / 10,
    };
    let Some(route) = terrain.route(media, from, to) else {
        return false;
    };
    if route.points.len() < 2 {
        return false;
    }
    let mut replacement = [course::Point {
        lat_e7: 0,
        lon_e7: 0,
    }; 128];
    let n = route.points.len().min(replacement.len());
    for (index, point) in route.points.iter().take(n).enumerate() {
        let Some(point) = course::Point::new(point.lat * 10, point.lon * 10) else {
            return false;
        };
        replacement[index] = point;
    }
    let mut total = n;
    for point in tail {
        if total == replacement.len() {
            break;
        }
        replacement[total] = *point;
        total += 1;
    }
    track.course.replace(&replacement[..total]);
    reroute_course(track, media);
    true
}

fn place_course(track: &mut RideTrack, media: &mut impl ReadWrite) {
    if track.follower.unplaced() && track.breadcrumb.frame().is_some() {
        course_changed(track, media);
    }
}

/// Store the turns `found` while the course uploaded beside it, or,
/// with none to trust, remove what is there.
pub(super) fn save_turns(
    track: &mut RideTrack,
    media: &mut impl ReadWrite,
    found: Option<stored::Found>,
) {
    let key = course::key(track.course);
    let result = match found {
        Some(found) => {
            log::info!(
                target: "phone",
                "VANA_PHONE course_turns count={} full={} reach={}",
                found.count,
                found.full,
                found.reach
            );
            let turns = &track.follower.upload_room()[..found.count];
            kept::course::save_turns(media, key, turns, found.full)
        }
        None => kept::course::delete_turns(media),
    };
    if let Err(error) = result {
        log::warn!(target: "phone", "VANA_PHONE course_turns_not_saved error={error:?}");
    }
}

/// The course to build from an upload, and what finds its turns into
/// the turn list meanwhile.
pub(super) fn upload(track: &mut RideTrack) -> (&mut Course, Finding<'_>) {
    let finding = Finding {
        finder: track.finder,
        turns: track.follower.upload_room(),
    };
    (track.course, finding)
}

pub(super) fn crumbs<'a>(track: &'a Option<&'static mut RideTrack>) -> &'a [Crumb] {
    track
        .as_deref()
        .map_or(&[], |state| state.breadcrumb.crumbs())
}

/// How the shown page draws the map.
pub(super) struct MapLook {
    pub radar: bool,
    pub style: vana_draw::theme::Style,
    pub ground: Ground,
    pub steeps: Steeps,
    pub north_up: bool,
    pub plain_water: bool,
}

pub(super) fn refresh_map(
    track: &mut Option<&'static mut RideTrack>,
    now: u64,
    speed_mm_s: Option<u32>,
    look: MapLook,
    clock: Option<fn() -> u64>,
) {
    let MapLook {
        radar,
        style,
        ground,
        steeps,
        north_up,
        plain_water,
    } = look;
    let Some(state) = track.as_deref_mut() else {
        return;
    };
    let drawn = Track {
        crumbs: state.breadcrumb.crumbs(),
        here: state.breadcrumb.position(),
        here_taken_ms: state.breadcrumb.position_taken_ms(),
        heading: state.breadcrumb.heading(),
        speed_mm_s,
        course: state.follower.course(),
        placement: state.follower.placement(),
        ahead: state.follower.ahead(),
        joinable: state.follower.joinable(),
        leg: state.route_leg.end(),
        guidance: state.follower.shown(now).guidance,
        left_m: state.follower.to_end_m(),
        steeps,
        reach: state.zoom.reach(),
        pan: state.zoom.pan(),
        radar,
        style,
        north_up,
        plain_water,
    };
    let started = clock.map(|clock| clock());
    if state.map.update(&drawn, ground) {
        state.timed(started, clock, |work| &mut work.fill);
    }
}

fn step_route_leg(state: &mut RideTrack, speed_mm_s: Option<u32>, now: u64) {
    let course = state.follower.course();
    let junction = state.follower.shown(now).guidance.and_then(|g| g.junction);
    let split = route_leg::split(course, state.follower.ahead(), junction);
    state.route_leg.observe(&route_leg::Input {
        course,
        placement: state.follower.placement(),
        here: state.breadcrumb.position(),
        here_taken_ms: state.breadcrumb.position_taken_ms(),
        heading: state.breadcrumb.heading(),
        speed_mm_s,
        split: split.map(|(end, _)| end),
    });
}

pub(super) fn still_due(track: &Option<&'static mut RideTrack>, cue: Navigation, now: u64) -> bool {
    track
        .as_deref()
        .is_some_and(|state| state.follower.still_due(cue, now))
}

pub(super) fn sign_of(track: &Option<&'static mut RideTrack>, now: u64) -> Sign {
    track
        .as_deref()
        .map_or(Sign::None, |state| state.follower.shown(now).sign)
}

/// A minimal cue style keeps the map badge but drops the banners and chips
/// on the other ride pages.
pub(super) fn sign_for_style(
    sign: Sign,
    minimal: bool,
    page: crate::screens::ride::RidePage,
) -> Sign {
    if minimal && page != crate::screens::ride::RidePage::Map {
        Sign::None
    } else {
        sign
    }
}

pub(super) fn course_placed(track: &Option<&'static mut RideTrack>) -> bool {
    track
        .as_deref()
        .is_some_and(|state| !state.follower.course().is_empty())
}

pub(super) fn map_of<'a>(track: &'a Option<&'static mut RideTrack>) -> Option<FilledMap<'a>> {
    track.as_deref()?.map.filled()
}

#[cfg(test)]
impl RideTrack {
    /// Load a straight course north and ride onto it until following.
    pub(super) fn follow_a_course(&mut self) {
        let points = [
            course::Point::new(0, 0).unwrap(),
            course::Point::new(10_000, 0).unwrap(),
        ];
        self.follower.handle(Input::Course {
            points: &points,
            frame: Some(vana_domain::ride::geo::Frame::at((0, 0))),
            read: &mut |_| None,
        });
        for i in 0..9u64 {
            self.follower.handle(Input::Observe {
                now: i * 1_000,
                fix: Some(Fix {
                    at: (0.0, i as f32 * 3.0),
                    heading: Some(0),
                    moved: true,
                    taken_loop_ms: i * 1_000,
                }),
                speed_mm_s: Some(3_000),
                paused: false,
            });
        }
        assert!(self.follower.following());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::ride::RidePage;

    #[test]
    fn a_minimal_cue_style_keeps_only_the_map_badge() {
        let sign = Sign::TurnAround;
        assert_eq!(sign_for_style(sign, false, RidePage::Main), sign);
        assert_eq!(sign_for_style(sign, true, RidePage::Main), Sign::None);
        assert_eq!(sign_for_style(sign, true, RidePage::Climb), Sign::None);
        assert_eq!(sign_for_style(sign, true, RidePage::Map), sign);
    }
}
