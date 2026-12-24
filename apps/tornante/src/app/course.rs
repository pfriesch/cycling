//! The loaded course is the library's active one (`kept::library`). An
//! upload empties it while it streams in, so one that fails, is cut off or
//! is not made active reads the active course back.
use super::Runtime;
use super::cues::Cue;
pub use crate::screens::ride::MapFrame;
use crate::screens::ride::map::{Ground, Steeps};
use crate::screens::ride::{Fetched, FilledMap, MapCache, MapZoom, Track};
use device_api::bulk::ReadWrite;
use firmware_services::why;
use terrain::route::{Progress, Summary};
use terrain::{MapKey, PackId};
use tornante_domain::kept;
use tornante_domain::kept::library::{Entry, Kept, Library, New, Refusal, Seen};
use tornante_domain::ride::breadcrumb::rebuild::Rebuild;
use tornante_domain::ride::breadcrumb::{Breadcrumb, Fix};
use tornante_domain::ride::course::follow::{Follower, Input};
use tornante_domain::ride::course::heights::Heights;
use tornante_domain::ride::course::nav::{Event, Navigation, Sign, Way};
use tornante_domain::ride::course::route_leg::{self, RouteLeg};
use tornante_domain::ride::course::stored::{self, Finder, Finding};
use tornante_domain::ride::course::turns::Turn;
use tornante_domain::ride::course::{self, Course};
use tornante_domain::ride::current::{Outing, Ride};
use tornante_domain::ride::geo::Frame;
use tornante_domain::ride::journal::Read;
use tornante_domain::ride::log::{Slot, Status, decode};
use tornante_domain::ride::medium::Medium;
use tornante_draw::chrome::{Toast, Tone};

pub use tornante_domain::ride::breadcrumb::Crumb;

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

/// What the route being planned is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    /// A place the rider asked for, and what to say once it is found.
    To(&'static str),
    /// Back onto the course with this key, at its point `index`.
    Rejoin { index: usize, course: u32 },
}

/// 1e-7 degrees as the terrain pack's micro-degrees.
fn micro((lat, lon): (i32, i32)) -> terrain::Point {
    terrain::Point {
        lat: lat / 10,
        lon: lon / 10,
    }
}

/// What a metre of course left out costs against a metre back to it.
const SKIPPED: f32 = 0.2;

/// Where to take the course up again from `at`: near the rider, but not so far
/// on that a loop's finish wins over the loop. `segment` is the one last
/// ridden, counted from the course's end as the follower does.
fn rejoin_at(
    points: &[course::Point],
    segment: usize,
    at: (i32, i32),
) -> Option<(usize, course::Point)> {
    let next = points.len().checked_sub(segment)?;
    let frame = Frame::at(at);
    let place = |point: course::Point| frame.place(point.lat_e7, point.lon_e7);
    let length = |(east, north): (f32, f32)| libm::hypotf(east, north);
    let mut skipped_m = 0.0;
    let mut last = place(*points.get(next)?);
    points
        .iter()
        .copied()
        .enumerate()
        .skip(next)
        .map(|(index, point)| {
            let here = place(point);
            skipped_m += length((here.0 - last.0, here.1 - last.1));
            last = here;
            (length(here) + SKIPPED * skipped_m, index, point)
        })
        .min_by(|(a, ..), (b, ..)| a.total_cmp(b))
        .map(|(_, index, point)| (index, point))
}

/// The breadcrumb, the course it follows and the open ride they belong to.
pub struct RideTrack {
    breadcrumb: Breadcrumb<'static>,
    pub(super) follower: Follower<'static>,
    route_leg: RouteLeg,
    outing: Option<Outing>,
    map: MapCache<'static>,
    zoom: MapZoom,
    drag_last: Option<(u16, u16)>,
    /// The loaded course and whether it matches the stored one.
    pub(super) course: &'static mut Course,
    /// Its height profile, while it has one.
    pub(super) heights: &'static mut Heights,
    /// Finds the turns of a course while it uploads.
    finder: &'static mut Finder,
    pub(super) kept: Kept,
    /// The loaded route's own climbs, and whether they are the list shown.
    pub(super) route_climbs: kept::climbs::Climbs,
    pub(super) route_climbs_on: bool,
    resume: Resume,
    /// The route the look-ahead is planning for the course.
    route: Option<Route>,
    /// The last route that was found.
    routed: Option<Summary>,
    pub(super) work: MapWork,
    pub(super) since_attached: MapWork,
}

#[cfg(not(target_os = "none"))]
impl firmware_services::why::State for RideTrack {
    fn fields(&self, out: &mut firmware_services::why::Fields<'_>) {
        out.field("outing", &self.outing);
        out.field("zoom", &self.zoom);
        out.field("resume", &self.resume);
        out.field("route", &self.route);
        out.field("routed", &self.routed);
        out.field("work", &self.work);
        out.field("since_attached", &self.since_attached);
        out.owner("breadcrumb", &self.breadcrumb);
        out.owner("follow", &self.follower);
        out.owner("route_leg", &self.route_leg);
        out.owner("course", &*self.course);
        out.owner("heights", &*self.heights);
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
        heights: &'static mut Heights,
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
            heights,
            finder,
            kept: Kept::default(),
            route_climbs: kept::climbs::Climbs::new(),
            route_climbs_on: false,
            resume: Resume::None,
            route: None,
            routed: None,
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
        let (read, outlined) = {
            let Some(track) = self.track.as_deref_mut() else {
                return;
            };
            let out = track.kept.service(seen, media, &mut *track.course, now);
            if out.read {
                load_heights(track, media);
                course_changed(track, media);
            }
            (out.read, out.outlined)
        };
        if outlined && self.routes_open() {
            self.refresh_setup();
            self.display.redraw();
        }
        if read {
            self.display.redraw();
        }
    }

    /// The loaded course, while one is.
    pub fn course(&self) -> Option<&Course> {
        self.track
            .as_deref()
            .map(|track| &*track.course)
            .filter(|course| !course.is_empty())
    }

    /// The courses kept and which one is active, as last read or changed;
    /// none without room for a course in memory.
    pub fn courses(&self) -> Option<&Library> {
        self.track.as_deref().map(|track| track.kept.library())
    }

    /// Make the kept course `id`, or none, the loaded course, which a ride
    /// follows from then on, one under way included.
    pub fn select_course(
        &mut self,
        media: &mut impl ReadWrite,
        id: Option<u32>,
        now: u64,
    ) -> Result<(), Refusal> {
        let Some(track) = self.track.as_deref_mut() else {
            return Err(Refusal::Store(kept::StoreError::Unavailable));
        };
        let result = track.kept.select(media, track.course, id, now);
        if result.is_err() && !track.course.is_empty() {
            return result;
        }
        load_heights(track, media);
        // Chosen anew, the course can be joined though the ride had arrived
        // or let go of one; a route planned for the last one is not for it.
        track.route = None;
        reroute_course(track, media);
        if let Some(terrain) = self.lookahead.as_deref_mut() {
            terrain.drop_plan();
            terrain.route_selected();
        }
        self.climb_cursor = 0;
        self.display.redraw();
        result
    }

    /// Without a track the map says NO TRACK and no course loads.
    pub fn attach_track(&mut self, track: &'static mut RideTrack) {
        self.track = Some(track);
    }

    pub(super) fn observe_track(
        &mut self,
        store: &mut impl tornante_domain::ride::storage::RideStorage,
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
        store: &mut impl tornante_domain::ride::storage::RideStorage,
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
            if state.route.take().is_some()
                && let Some(terrain) = self.lookahead.as_deref_mut()
            {
                terrain.drop_plan();
            }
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
        self.plan_routes(event, bulk, now);
        let Some(event) = event else {
            return;
        };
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

    /// Ask for the routes this pass wants, and follow the one that is ready.
    fn plan_routes(&mut self, event: Option<Event>, media: &mut impl ReadWrite, now: u64) {
        let (Some(state), Some(terrain)) =
            (self.track.as_deref_mut(), self.lookahead.as_deref_mut())
        else {
            return;
        };
        let wants = self.preferences.app.routing;
        if let Some(from) = self.readings.live.location_e7 {
            let to = if core::mem::take(&mut self.back_to_start) {
                self.ride_start_e7.map(|to| (to, "BACK TO START"))
            } else {
                self.place_target.take().map(|to| (to, "SAVED PLACE"))
            };
            if let Some((to, label)) = to {
                state.route = Some(Route::To(label));
                if !terrain.plan(micro(from), micro(to), wants) {
                    state.route = None;
                    self.navigation.toast("NO MAP TO ROUTE", Tone::Warn, now);
                    self.display.redraw();
                }
            } else if let Some((segment, _)) = state.follower.ahead()
                && event == Some(Event::OffCourse)
                && state.route.is_none()
                && let Some((index, to)) = rejoin_at(state.course.points(), segment, from)
                && terrain.plan(micro(from), micro(to.into()), wants)
            {
                state.route = Some(Route::Rejoin {
                    index,
                    course: course::key(state.course),
                });
            }
        }
        if matches!(state.route, Some(Route::Rejoin { .. })) && event == Some(Event::OnCourse) {
            state.route = None;
            terrain.drop_plan();
        }
        let Some(route) = state.route else {
            return;
        };
        let (progress, points, summary) = terrain.planned();
        if progress == Progress::Working {
            return;
        }
        state.route = None;
        let from = match route {
            Route::To(_) => state.course.points().len(),
            Route::Rejoin { index, course } if course == course::key(state.course) => index,
            Route::Rejoin { .. } => return terrain.drop_plan(),
        };
        let points = points
            .iter()
            .filter_map(|point| course::Point::new(point.lat * 10, point.lon * 10));
        let found = progress == Progress::Done && state.course.lead_in(points, from);
        log::info!(
            target: "sdk.course",
            "route found={found} length_m={} unpaved_m={} major_m={}",
            summary.length_m as u32,
            summary.unpaved_m as u32,
            summary.major_m as u32
        );
        terrain.drop_plan();
        if found {
            state.routed = Some(summary);
            if let Route::To(_) = route {
                state.heights.clear();
            }
            reroute_course(state, media);
        }
        if let Route::To(label) = route {
            let (text, tone) = if found {
                (label, Tone::Info)
            } else {
                ("NO ROUTE FOUND", Tone::Warn)
            };
            self.navigation.toast(text, tone, now);
        }
        self.display.redraw();
    }

    /// The rider navigates by ear now: a ride records and follows its
    /// course, so the screen may rest dark. A pause lights it.
    pub(super) fn by_ear(&self) -> bool {
        self.preferences.options.audio_nav
            && self.navigation.page() == crate::screens::workout::Page::Ride
            && self.ride.active().status() == tornante_domain::ride::log::Status::Recording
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
            if matches!(state.route, Some(Route::Rejoin { .. })) {
                state.route = None;
                if let Some(terrain) = self.lookahead.as_deref_mut() {
                    terrain.drop_plan();
                }
            }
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
    let files = track.kept.active_files();
    let mut read = |turns: &mut [Turn]| {
        let files = files?;
        match kept::course::load_turns(media, files, course::key(course), turns) {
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

fn place_course(track: &mut RideTrack, media: &mut impl ReadWrite) {
    if track.follower.unplaced() && track.breadcrumb.frame().is_some() {
        course_changed(track, media);
    }
}

/// Add the course uploaded into memory to the library, with the turns
/// `found` as it uploaded (none to trust stores none) and its height
/// profile when it has one. Made active, it is the loaded course;
/// otherwise the active course is read back.
pub(super) fn keep_upload(
    track: &mut RideTrack,
    media: &mut impl ReadWrite,
    found: Option<stored::Found>,
    new: New,
    now: u64,
) -> Result<Entry, Refusal> {
    let turns = found.map(|found| {
        log::info!(
            target: "phone",
            "TORNANTE_PHONE course_turns count={} full={} reach={}",
            found.count,
            found.full,
            found.reach
        );
        (&track.follower.upload_room()[..found.count], found.full)
    });
    let heights = (!track.heights.is_empty()).then_some(&*track.heights);
    let entry = track
        .kept
        .add(media, track.course, turns, heights, new, now)?;
    load_heights(track, media);
    course_changed(track, media);
    Ok(entry)
}

/// Remove the kept course `id`; removing the active one leaves no course
/// loaded.
pub(super) fn remove_kept(
    track: &mut RideTrack,
    media: &mut impl ReadWrite,
    id: u32,
) -> Result<Entry, Refusal> {
    let loaded = !track.course.is_empty();
    let entry = track.kept.remove(media, track.course, id)?;
    if loaded && track.course.is_empty() {
        load_heights(track, media);
        course_changed(track, media);
    }
    Ok(entry)
}

/// Read the loaded course's height profile from the store, when there is a
/// loaded course and its files, and find its climbs. Empty when there is
/// none, or it does not decode.
pub(super) fn load_heights(track: &mut RideTrack, media: &mut impl ReadWrite) {
    track.heights.clear();
    track.route_climbs.clear();
    track.route_climbs_on = false;
    if track.course.is_empty() {
        return;
    }
    let Some(files) = track.kept.active_files() else {
        return;
    };
    let key = course::key(track.course);
    match kept::course::load_heights(media, files, key, track.heights) {
        Ok(true) => {
            log::info!(
                target: "sdk.course",
                "heights_stored length_mm={}",
                track.heights.length_mm()
            );
            track.route_climbs = track.heights.climbs(track.course);
            track.route_climbs_on = true;
        }
        Ok(false) => {
            log::info!(target: "sdk.course", "heights_none");
        }
        Err(error) => {
            log::warn!(target: "sdk.course", "heights_not_read error={error:?}");
        }
    }
}

/// The course to build from an upload, and the turn finder and height
/// profile that follow it meanwhile.
pub(super) fn upload<'a>(
    track: &'a mut RideTrack,
) -> (&'a mut Course, (Finding<'a>, &'a mut Heights)) {
    let finding = Finding {
        finder: track.finder,
        turns: track.follower.upload_room(),
    };
    (track.course, (finding, &mut *track.heights))
}

pub(super) fn crumbs<'a>(track: &'a Option<&'static mut RideTrack>) -> &'a [Crumb] {
    track
        .as_deref()
        .map_or(&[], |state| state.breadcrumb.crumbs())
}

/// How the shown page draws the map.
pub(super) struct MapLook {
    pub radar: bool,
    pub style: tornante_draw::theme::Style,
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
            frame: Some(tornante_domain::ride::geo::Frame::at((0, 0))),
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

    /// About Santiago, metres east and north of a fixed start.
    fn at(east: f64, north: f64) -> course::Point {
        let lat = -33.45 + north / 111_195.0;
        let lon = -70.66 + east / (111_195.0 * (-33.45f64).to_radians().cos());
        course::Point::new((lat * 1e7) as i32, (lon * 1e7) as i32).unwrap()
    }

    #[test]
    fn a_loop_is_taken_up_near_its_start_and_not_at_its_finish() {
        let corners = [(0.0, 0.0), (0.0, 4e3), (4e3, 4e3), (4e3, 0.0), (0.0, 0.0)];
        let course: std::vec::Vec<_> = corners
            .windows(2)
            .flat_map(|leg| {
                let ((a, b), (c, d)) = (leg[0], leg[1]);
                (0..40).map(move |k| {
                    let t = f64::from(k) / 40.0;
                    at(a + t * (c - a), b + t * (d - b))
                })
            })
            .chain([at(0.0, 0.0)])
            .collect();
        // South of the start, where the finish is nearer than what was
        // passed.
        let (index, _) = rejoin_at(&course, course.len() - 2, at(60.0, 20.0).into()).unwrap();
        assert_eq!(index, 2);
        // A short cut across to the far side skips what it cuts off.
        let (index, _) = rejoin_at(&course, course.len() - 2, at(3_900.0, 3_000.0).into()).unwrap();
        assert!((85..=95).contains(&index), "{index}");
        assert_eq!(rejoin_at(&[], 0, (0, 0)), None);
    }
}
