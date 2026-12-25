//! The ride screen: pages that MOVE or a swipe steps through.
//!
//! The shared chrome draws the status bar (ride state, clock, page dots) and
//! toasts. While a radar is paired its strip paints the [`radar_columns`]
//! every ride tree keeps clear. Keep the least important readings at the
//! bottom: toasts cover `chrome::toast_band` for a moment.
//!
//! To add a page: add a variant to `RidePage` and `RidePage::ALL` and its
//! tree in `compose::builtin`.
//!
//! The climb page also follows the road: it comes up before a climb or once
//! one is under way, and when the road is clear it returns to the page the
//! rider was on, unless they changed page during the climb (see
//! `app::climb_page`). The segment page does the same for a segment.
use super::workout::{Body, Graphics, Scene, View};
use crate::compose::builtin::ScreenId;
use crate::compose::data::Vehicle;
use core::fmt::Write;
use firmware_shell::rendering::font::{Align, Label, Line};
use firmware_shell::shell::Parts;
use tornante_domain::ride::laps::Lap;
use tornante_domain::ride::segment::{Leg, Segment};
use tornante_domain::ride::zones::TrainingProfile;
use tornante_domain::sensors::radar::{self, close};
use tornante_draw::Device;
use tornante_draw::chrome::{self, Rect};
use tornante_draw::icons::SignForm;
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::LAYOUT;

pub mod climb;
pub mod laps;
mod main;
pub mod map;
mod route;
mod stats;
pub mod workout;
mod zones;

pub(super) use zones::{GAUGE_WIDTH, Mark, Marks, gauges, marks};

pub use climb::{Frame as ClimbFrame, Lent as ClimbLent, Outlook, Road as ClimbRoad};
pub use laps::{LapRow, LapSheet};
pub use map::{
    Cache as MapCache, Fetched, Filled as FilledMap, Frame as MapFrame, Track, Zoom as MapZoom,
};
pub use route::Route;
pub use workout::{Chart as WorkoutChart, Training, chart as workout_chart};

use chrome::{ACCENT, AMBER, POWER, Row};

/// The largest `$size` over the `$panels` Tornante can lay out, `$at` naming
/// each one's `Scaled`: the bound of an array that holds a region of every
/// panel the build meets. It bounds each panel's own layout, never a scale-1
/// offset off the largest panel, which a smaller step can outgrow.
macro_rules! largest {
    ($panels:expr, |$at:ident| $size:expr) => {{
        let panels: &[(usize, usize)] = $panels;
        let mut largest = 0;
        let mut i = 0;
        while i < panels.len() {
            if let Some($at) = tornante_draw::scaled::Scaled::fitting(panels[i].0, panels[i].1) {
                let size = $size;
                if size > largest {
                    largest = size;
                }
            }
            i += 1;
        }
        largest
    }};
}
pub(super) use chrome::{RED, WHITE};
pub(crate) use largest;

/// The radar strip and its divider.
pub(crate) const RADAR_WIDTH: usize = 28;

/// The rows under the radar's track, for how far the nearest vehicle is.
const NEAREST_UNITS: usize = 34;

/// The columns the radar strip paints under the status bar while a radar
/// is paired: the first `RADAR_WIDTH` units, which every ride tree keeps
/// clear then, the strip's divider in their last columns.
pub const fn radar_columns(at: &Scaled) -> Rect {
    Rect {
        right: at.unit(RADAR_WIDTH),
        ..chrome::content(at)
    }
}

/// Where the radar strip's arrow, track and targets run on `at`, over the
/// `foot` rows of the glance strip.
pub const fn strip(at: &Scaled, foot: usize) -> Strip {
    let (content, radar) = (chrome::content(at), radar_columns(at));
    let radius = at.unit(5);
    Strip {
        arrow_top: content.top + at.unit(8),
        track_top: content.top + at.unit(22),
        track_bottom: chrome::toast_band(at).top - foot - 1 - radius - at.unit(NEAREST_UNITS),
        radius,
        centre: radar.left + at.unit(12),
        left: radar.left,
        right: radar.right - at.unit(2),
        body: radar.right,
    }
}

/// A ride page. The order MOVE steps through is [`RidePage::ALL`]'s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RidePage {
    /// One main number in its zone, over the fields the rider chose.
    #[default]
    Main,
    /// Grade, power and heart rate, and the climb near or under way on its
    /// profile, or the ride's elevation.
    Climb,
    /// The workout step on now; first, and only while a workout is chosen.
    Workout,
    /// The ride's own track as a breadcrumb, with the rider on it.
    Map,
    /// The road and the climb's profile together, only near or on a climb
    /// of the course followed.
    ClimbMap,
    /// The segment near, under way or just finished, against the rider's
    /// best time; only while there is one.
    Segment,
    /// The lap under way over the last ones, once a lap is finished.
    Lap,
    /// An extra page the rider can shape from the companion; its built-in
    /// is the Ride page's, and it stays hidden until changed.
    Custom,
    Custom2,
    Custom3,
    Custom4,
    Custom5,
    Custom6,
}

impl RidePage {
    /// Every page, in MOVE order.
    pub const ALL: [Self; 13] = [
        Self::Workout,
        Self::Main,
        Self::Segment,
        Self::Climb,
        Self::ClimbMap,
        Self::Lap,
        Self::Map,
        Self::Custom,
        Self::Custom2,
        Self::Custom3,
        Self::Custom4,
        Self::Custom5,
        Self::Custom6,
    ];

    /// The rider's own pages.
    pub const CUSTOM: [Self; 6] = [
        Self::Custom,
        Self::Custom2,
        Self::Custom3,
        Self::Custom4,
        Self::Custom5,
        Self::Custom6,
    ];

    /// The pages the rider may turn off.
    pub const OPTIONAL: [Self; 4] = [Self::Climb, Self::ClimbMap, Self::Lap, Self::Map];

    /// The page's bit in a set of pages.
    pub const fn bit(self) -> u16 {
        1 << self as u8
    }

    /// The page as a trace names it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Main => "ride/main",
            Self::Climb => "ride/climb",
            Self::Workout => "ride/workout",
            Self::Map => "ride/map",
            Self::ClimbMap => "ride/climb-map",
            Self::Segment => "ride/segment",
            Self::Lap => "ride/lap",
            Self::Custom => "ride/custom",
            Self::Custom2 => "ride/custom2",
            Self::Custom3 => "ride/custom3",
            Self::Custom4 => "ride/custom4",
            Self::Custom5 => "ride/custom5",
            Self::Custom6 => "ride/custom6",
        }
    }

    /// The page as `OPTION PAGE_<NAME>` names it, in small letters.
    pub const fn setting(self) -> &'static str {
        match self {
            Self::Main => "ride",
            Self::Climb => "climb",
            Self::Workout => "workout",
            Self::Map => "map",
            Self::ClimbMap => "climb_map",
            Self::Segment => "segment",
            Self::Lap => "lap",
            Self::Custom => "custom",
            Self::Custom2 => "custom2",
            Self::Custom3 => "custom3",
            Self::Custom4 => "custom4",
            Self::Custom5 => "custom5",
            Self::Custom6 => "custom6",
        }
    }

    /// The page named as a trace names it.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|page| page.name() == name)
    }

    /// Which of the trace's shown readings ([`READINGS`]) the page draws
    /// live; none for the workout page, which draws the step's target
    /// metric.
    pub fn readings(self) -> Option<heapless::Vec<&'static str, 7>> {
        let id = match self {
            Self::Main => ScreenId::RideMain,
            Self::Climb => ScreenId::RideClimb,
            Self::Workout => ScreenId::RideWorkout,
            Self::Map => ScreenId::RideMap,
            Self::ClimbMap => ScreenId::RideClimbMap,
            Self::Segment => ScreenId::RideSegment,
            Self::Lap => ScreenId::RideLap,
            Self::Custom => ScreenId::RideCustom,
            Self::Custom2 => ScreenId::RideCustom2,
            Self::Custom3 => ScreenId::RideCustom3,
            Self::Custom4 => ScreenId::RideCustom4,
            Self::Custom5 => ScreenId::RideCustom5,
            Self::Custom6 => ScreenId::RideCustom6,
        };
        tree_readings(id)
    }

    /// A number unique to the page, for touch ownership.
    pub fn index(self) -> usize {
        self as usize
    }
}

/// The shown readings the tiles of `id`'s built-in read; none when a tile
/// reads the workout step's target, whose metric the step picks.
fn tree_readings(id: ScreenId) -> Option<heapless::Vec<&'static str, 7>> {
    use crate::compose::data::Reads;
    use crate::compose::node::What;
    let builtin = id.builtin();
    let nodes = (builtin.tree)();
    let mut read = heapless::Vec::<&str, 7>::new();
    for node in &nodes {
        let Some(What::Leaf { component, arg }) = node.what() else {
            continue;
        };
        let mut note = |metric: crate::compose::data::Metric| {
            if let Some(name) = metric.shown().filter(|name| !read.contains(name)) {
                let _ = read.push(name);
            }
        };
        match crate::compose::registry::tile(component).reads(arg) {
            Some(Reads::Target) => return None,
            Some(Reads::Metric(metric)) => note(metric),
            Some(Reads::Card(card)) => card
                .spec()
                .rows
                .iter()
                .filter_map(|fact| fact.metric())
                .for_each(&mut note),
            Some(Reads::Strip(strip)) => strip.spec().metrics().for_each(&mut note),
            None => {}
        }
    }
    Some(READINGS.into_iter().filter(|r| read.contains(r)).collect())
}

/// The ride pages MOVE steps through now, a subset of [`RidePage::ALL`] in
/// its order. The main page is always there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deck(u16);

impl Default for Deck {
    fn default() -> Self {
        Self::of(|_| false)
    }
}

impl Deck {
    /// The main page and those `shows` picks.
    pub fn of(shows: impl Fn(RidePage) -> bool) -> Self {
        let picked = RidePage::ALL
            .into_iter()
            .filter(|&page| page == RidePage::Main || shows(page));
        Self(picked.fold(0, |bits, page| bits | page.bit()))
    }

    /// The pages in MOVE order.
    pub fn pages(self) -> impl DoubleEndedIterator<Item = RidePage> {
        RidePage::ALL
            .into_iter()
            .filter(move |&page| self.contains(page))
    }

    pub fn first(self) -> RidePage {
        self.pages().next().unwrap_or_default()
    }

    pub fn last(self) -> RidePage {
        self.pages().next_back().unwrap_or_default()
    }

    pub const fn contains(self, page: RidePage) -> bool {
        self.0 & page.bit() != 0
    }

    /// The page after `page`; none after the last.
    pub fn next(self, page: RidePage) -> Option<RidePage> {
        self.pages().skip_while(|&shown| shown != page).nth(1)
    }

    /// The page before `page`, wrapping.
    pub fn preceding(self, page: RidePage) -> RidePage {
        self.pages()
            .take_while(|&shown| shown != page)
            .last()
            .unwrap_or_else(|| self.last())
    }
}

/// The segment the Segment page shows, and where the rider is with it.
#[derive(Clone, Copy, Debug)]
pub struct Race<'a> {
    pub segment: &'a Segment,
    pub leg: Leg,
}

impl Race<'_> {
    /// How far along the rider is, and their best ride.
    fn places(&self) -> (Option<u32>, Option<u32>) {
        match self.leg {
            Leg::Before { .. } => (None, None),
            Leg::On {
                along_mm, best_mm, ..
            } => (Some(along_mm), best_mm),
            Leg::After(_) => (Some(self.segment.length_mm()), None),
        }
    }
}

/// A segment of a kilometre that steepens to its end up two hairpins, its
/// best ride at an even pace.
#[cfg(test)]
pub(crate) fn a_segment(best_s: Option<u32>) -> &'static Segment {
    a_segment_on(tornante_domain::ride::segment::Terrain::Mountain, best_s)
}

/// `a_segment` on another road: a flat loop of a lake, or a road that climbs
/// only in its second half.
#[cfg(test)]
pub(crate) fn a_segment_on(
    terrain: tornante_domain::ride::segment::Terrain,
    best_s: Option<u32>,
) -> &'static Segment {
    use tornante_domain::kept::segments::testing;
    use tornante_domain::ride::segment::Terrain;
    let best = best_s.unwrap_or(0);
    let points: std::vec::Vec<testing::Given> = (0..=20)
        .map(|i: i32| {
            let turn = i as f32 / 20.0 * core::f32::consts::TAU;
            // In steps of 50 m.
            let (north, east, rise) = match terrain {
                Terrain::Mountain => {
                    let leg = i / 7;
                    let along = if leg % 2 == 0 { i % 7 } else { 7 - i % 7 };
                    (
                        leg as f32 * 2.0 + (i % 7) as f32 * 0.2,
                        along as f32 * 0.95,
                        i * i * 2,
                    )
                }
                Terrain::Flat => (
                    libm::sinf(turn * 0.8) * 3.4,
                    i as f32 * 0.45 - libm::cosf(turn * 0.8) * 2.6,
                    i % 3 * 4,
                ),
                Terrain::Both => (
                    libm::sinf(turn) * 1.6,
                    i as f32 * 0.86,
                    (i - 10).max(0) * 24,
                ),
            };
            let place = (
                48_000_000 + (north * 450.0) as i32,
                11_000_000 + (east * 672.0) as i32,
            );
            let passed = (best * i as u32 / 20) as u16;
            (place, (5_000 + rise) as i16, passed)
        })
        .collect();
    let record = testing::record(7, "Côte du Vieux Moulin", best, best > 0, &points);
    let kept: &'static _ = std::boxed::Box::leak(testing::list(&[record]));
    kept.get(0).expect("the segment listed")
}

/// What a ride page drawn from its tiles prepares before they draw: the
/// climb chart, in the profile tile's box. The app lays out the workout
/// chart from its player.
pub(super) fn prepare_tiles(view: &mut View, laid: &crate::compose::builtin::Laid) {
    if matches!(
        view.ride_page,
        RidePage::Climb | RidePage::ClimbMap | RidePage::Segment
    ) && let Some(profile) = laid.box_of(crate::compose::registry::ROAD_PROFILE)
    {
        let chart = crate::compose::kit::profile::chart(profile, &view.device.scaled);
        climb_frame(view, chart);
    }
    if view.ride_page == RidePage::Segment
        && let Some(rect) = laid.box_of(crate::compose::registry::ROUTE)
    {
        let route = route::route(view, rect);
        view.set_route(route);
    }
}

/// Drop the words the course banner covers on the ride page shown: a band's
/// title, whose number keeps showing under it.
pub(super) fn hide_banner(view: &mut View) {
    let device = view.device;
    let banner = super::sign::on_page(view.ride_page, view.nav, view.radar_paired, device, None)
        .filter(|sign| sign.form() == SignForm::Banner);
    let (Some(banner), Body::Canvas(canvas)) = (banner, &mut view.body) else {
        return;
    };
    let covered = banner.rect();
    canvas.hide_words(covered.top..covered.bottom);
}

/// The climb chart, prepared in its own frame (#167).
#[inline(never)]
fn climb_frame(view: &mut View, chart: Rect) {
    let climb = climb::frame(view, chart);
    view.set_climb_frame(climb);
}

/// Paint a content row over the black the scene laid: the radar strip
/// while a radar is paired, then the page's tiles over its chart.
pub(super) fn paint(scene: &Scene, page: RidePage, row: &mut Row) {
    if let Some(radar) = &scene.radar {
        paint_radar(radar, &mut row.within(radar.columns()));
    }
    match page {
        RidePage::Map => paint_map(scene, row),
        RidePage::ClimbMap => {
            paint_map(scene, row);
            climb::paint_chart(scene.climb(), &mut row.plain());
        }
        RidePage::Climb => climb::paint_chart(scene.climb(), &mut row.plain()),
        RidePage::Segment => {
            climb::paint_chart(scene.climb(), &mut row.plain());
            if let Some(route) = scene.route() {
                route::paint(route, &mut row.plain());
            }
        }
        RidePage::Workout => workout::paint_chart(scene.chart(), &mut row.plain()),
        _ => {}
    }
    scene.paint_canvas(row);
}

pub(super) fn parts(scene: &Scene, page: RidePage, parts: &mut Parts) {
    if let Some(radar) = &scene.radar {
        let strip = &radar.strip;
        parts.add(strip.track_top..strip.track_bottom + 1, &radar.track);
        for label in radar.nearest.iter().flatten() {
            parts.add(label.top..label.bottom(), label);
        }
        for marker in radar.markers.iter().flatten() {
            let y = usize::from(marker.0);
            parts.add(y - strip.radius..y + strip.radius + 1, marker);
        }
    }
    match page {
        RidePage::Main
        | RidePage::Lap
        | RidePage::Custom
        | RidePage::Custom2
        | RidePage::Custom3
        | RidePage::Custom4
        | RidePage::Custom5
        | RidePage::Custom6 => {}
        RidePage::Workout => workout::chart_parts(scene.chart(), parts),
        RidePage::Climb => climb::chart_parts(scene.climb(), parts),
        RidePage::Segment => {
            climb::chart_parts(scene.climb(), parts);
            if let Some(route) = scene.route() {
                route::parts(route, parts);
            }
        }
        RidePage::Map => map_parts(scene, parts),
        RidePage::ClimbMap => {
            map_parts(scene, parts);
            climb::chart_parts(scene.climb(), parts);
        }
    }
    scene.canvas().parts(parts);
}

fn map_parts(scene: &Scene, parts: &mut Parts) {
    if let Some(ground) = scene.map().and_then(|map| map.frame().ground()) {
        parts.add(ground.drawn.top..ground.drawn.bottom, &scene.map());
    }
}

fn paint_map(scene: &Scene, row: &mut Row) {
    if let Some((map, ground)) = scene
        .map()
        .and_then(|map| Some((map.frame(), map.frame().ground()?)))
    {
        let shown = ground.shown;
        map::paint(map, &mut row.within(shown.left..shown.right));
    }
}

/// Where the radar strip draws: the arrow, then the track from the rider at
/// the top to 200 m at the bottom, and under it how far the nearest vehicle
/// is. Both end above the toast band, so a toast never hides a target, a disc `radius` rows above and below its
/// range, centred on column `centre`. It paints columns `left..right`, and
/// black divides it from the body, which starts at column `body`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Strip {
    arrow_top: usize,
    track_top: usize,
    track_bottom: usize,
    radius: usize,
    centre: usize,
    left: usize,
    right: usize,
    body: usize,
}

const RANGE_MM: u32 = 200_000;

/// Where the gliding graphics land: each gliding tile's lit run, and each
/// radar marker's row and whether it is red. A glide needs a frame only
/// when this changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pixels {
    glides: [Option<crate::compose::Rect16>; main::GLIDES],
    markers: [Option<(u16, bool)>; 8],
}

impl Pixels {
    pub const fn new() -> Self {
        Self {
            glides: [const { None }; main::GLIDES],
            markers: [const { None }; 8],
        }
    }
}

impl Default for Pixels {
    fn default() -> Self {
        Self::new()
    }
}

/// The glides of `main`, when the main page shows, and of the radar strip.
pub fn pixels(
    graphics: &Graphics,
    profile: &TrainingProfile,
    main: Option<&crate::compose::builtin::Laid>,
    device: &'static Device,
    foot: usize,
) -> Pixels {
    let gliding = super::data::Gliding { graphics, profile };
    Pixels {
        glides: main.map_or([None; main::GLIDES], |main| main.glides(&gliding)),
        markers: radar(&graphics.radar, &device.scaled, foot).markers,
    }
}

pub use main::{
    chip as main_chip, flags as main_flags, flags_of as main_flags_of, laid as main_laid,
    status_bar as main_status_bar,
};

#[derive(Clone, Copy, Hash)]
#[cfg_attr(not(target_os = "none"), derive(Debug))]
pub struct Radar {
    track: u16,
    markers: [Option<(u16, bool)>; 8],
    /// Metres to the nearest vehicle over their unit; none on a clear road.
    nearest: Option<[Label<3>; 2]>,
    strip: Strip,
}

impl Radar {
    /// The columns the strip paints.
    fn columns(&self) -> core::ops::Range<usize> {
        self.strip.left..self.strip.right
    }
}

/// How far the nearest vehicle is, centred under the track.
fn nearest(snapshot: &radar::Snapshot, strip: &Strip, at: &Scaled) -> Option<[Label<3>; 2]> {
    let range = (snapshot.targets.iter().flatten())
        .map(|target| target.range_mm)
        .min()?;
    let metres = (range.saturating_add(500) / 1000).min(999);
    let mut number = heapless::String::<3>::new();
    let _ = write!(number, "{metres}");
    let tag = at.face(LAYOUT.face.tag);
    let digits = if metres < 100 {
        at.face(LAYOUT.face.label)
    } else {
        tag
    };
    let below = strip.track_bottom + strip.radius + at.unit(usize::from(LAYOUT.space.tight));
    let unit = below + digits.fit_height() + 1;
    let label = |face, text: &[u8], top| {
        Label::new(Line::new(face, text), strip.centre, top, Align::Center, RED)
    };
    Some([
        label(digits, number.as_bytes(), below),
        label(tag, b"M", unit),
    ])
}

/// The nearest vehicle in `snapshot`, as the glance strip says it.
pub(super) fn vehicle(snapshot: &radar::Snapshot) -> Vehicle {
    let targets = snapshot.targets.iter().flatten();
    let nearest = targets.clone().map(|target| target.range_mm).min();
    nearest.map_or(Vehicle::None, |range| Vehicle::Behind {
        metres: range.saturating_add(500) / 1000,
        close: targets.copied().any(close),
    })
}

pub(super) fn radar(snapshot: &radar::Snapshot, at: &Scaled, foot: usize) -> Radar {
    let strip = strip(at, foot);
    Radar {
        track: track_color(snapshot.status),
        markers: snapshot
            .targets
            .map(|target| target.map(|target| (target_y(target, &strip), close(target)))),
        nearest: nearest(snapshot, &strip, at),
        strip,
    }
}

fn target_y(target: radar::Target, strip: &Strip) -> u16 {
    let span = (strip.track_bottom - strip.track_top) as u32;
    (strip.track_top as u32 + target.range_mm.min(RANGE_MM) * span / RANGE_MM) as u16
}

fn track_color(status: radar::Status) -> u16 {
    match status {
        radar::Status::Ready => ACCENT,
        radar::Status::Error | radar::Status::ReservedThreat => RED,
        _ => AMBER,
    }
}

/// The radar strip: the arrow, the track, then targets, the first on top.
fn paint_radar(radar: &Radar, row: &mut Row) {
    let y = row.y();
    let strip = &radar.strip;
    let centre = strip.centre;
    if (strip.arrow_top..strip.arrow_top + 11).contains(&y) {
        let half = (y - strip.arrow_top) / 2;
        row.span(centre - half..centre + 1 + half, WHITE);
    }
    if (strip.track_top..=strip.track_bottom).contains(&y) {
        row.span(centre - 1..centre + 2, radar.track);
    }
    let radius = strip.radius as i32;
    for &(target_y, close) in radar.markers.iter().rev().flatten() {
        let dy = y as i32 - i32::from(target_y);
        if dy * dy > radius * radius {
            continue;
        }
        let mut half = 0;
        while (half + 1) * (half + 1) + dy * dy <= radius * radius {
            half += 1;
        }
        let color = if close { RED } else { POWER };
        row.span(centre - half as usize..centre + 1 + half as usize, color);
    }
    for label in radar.nearest.iter().flatten() {
        label.paint(row);
    }
}

/// The per-pixel original of `paint`, kept as the reference it must match.
#[cfg(test)]
pub(super) fn reference_pixel(scene: &Scene, page: RidePage, x: usize, y: usize) -> chrome::Shown {
    let look = scene.look();
    let black = look.ink(chrome::BLACK);
    let Some(theme) = scene.theme() else {
        return black;
    };
    let bg = chrome::Shown(theme.bg);
    let chart = |color: Option<u16>| color.map(chrome::Shown);
    let map = || {
        let frame = scene.map()?.frame();
        let shown = frame.ground()?.shown;
        let rows = (shown.left..shown.right).contains(&x);
        rows.then(|| map::pixel(frame, look, x, y, bg))
    };
    let under = match (&scene.radar, page) {
        (Some(radar), _) if radar.columns().contains(&x) => {
            let under = match reference_radar_pixel(radar, x, y) {
                chrome::BLACK => bg,
                mark => look.ink(mark),
            };
            let labels = radar.nearest.iter().flatten();
            labels.fold(under, |under, label| {
                label.pixel(look, x, y, under).unwrap_or(under)
            })
        }
        (_, RidePage::Workout) => chart(workout::chart_pixel(scene.chart(), x, y)).unwrap_or(bg),
        (_, RidePage::Climb) => chart(climb::chart_pixel(scene.climb(), x, y)).unwrap_or(bg),
        (_, RidePage::Segment) => {
            let under = chart(climb::chart_pixel(scene.climb(), x, y)).unwrap_or(bg);
            scene.route().map_or(under, |route| {
                route::pixel(route, chrome::Look::PLAIN, (x, y), under)
            })
        }
        (_, RidePage::Map) => map().unwrap_or(bg),
        (_, RidePage::ClimbMap) => chart(climb::chart_pixel(scene.climb(), x, y))
            .or_else(map)
            .unwrap_or(bg),
        _ => bg,
    };
    scene.canvas().pixel(chrome::Look::PLAIN, x, y, under)
}

#[cfg(test)]
fn reference_radar_pixel(radar: &Radar, x: usize, y: usize) -> u16 {
    let strip = &radar.strip;
    let (centre, radius) = (strip.centre as i32, strip.radius as i32);
    for &(target_y, close) in radar.markers.iter().flatten() {
        let dx = x as i32 - centre;
        let dy = y as i32 - i32::from(target_y);
        if dx * dx + dy * dy <= radius * radius {
            return if close { RED } else { POWER };
        }
    }
    if (strip.centre - 1..=strip.centre + 1).contains(&x)
        && (strip.track_top..=strip.track_bottom).contains(&y)
    {
        return radar.track;
    }
    let top = strip.arrow_top;
    if (top..top + 11).contains(&y) && (x as i32 - centre).abs() <= (y - top) as i32 / 2 {
        return WHITE;
    }
    chrome::BLACK
}

/// A finished lap's toast: number, time and average power.
pub fn lap_toast(lap: Lap) -> Text<19> {
    let mut toast = Text::new();
    let mut time = Text::<12>::new();
    lap_time(&mut time, lap.time_ms / 1000);
    let time = time.as_str();
    let written = match lap.avg_power() {
        Some(watts) => write!(toast, "LAP {} {time} {watts}W", lap.number),
        None => write!(toast, "LAP {} {time} --W", lap.number),
    };
    // Past lap 99 and an hour the power no longer fits.
    if written.is_err() {
        toast = Text::new();
        let _ = write!(toast, "LAP {} {time}", lap.number);
    }
    toast
}

/// km/h with one truncated decimal, as the live reading always showed, or "--".
pub(crate) fn speed(value: &mut Text<12>, mm_s: Option<u32>) {
    let _ = match mm_s {
        Some(v) => {
            let k = u64::from(v) * 36 / 1000;
            write!(value, "{}.{}", k / 10, k % 10)
        }
        None => value.push_str("--"),
    };
}

/// H:MM:SS, the way a workout clock reads.
pub(crate) fn elapsed(value: &mut Text<12>, seconds: u64) {
    let t = seconds;
    let _ = write!(value, "{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60);
}

/// Kilometres with two rounded decimals, one from 100 km.
pub(crate) fn kilometres(value: &mut Text<12>, mm: u64) {
    let hundredths = (mm + 5_000) / 10_000;
    let _ = if hundredths < 10_000 {
        write!(value, "{}.{:02}", hundredths / 100, hundredths % 100)
    } else {
        write!(value, "{}.{}", hundredths / 100, hundredths % 100 / 10)
    };
}

/// Lap time: MM:SS, or H:MM:SS from an hour.
pub(crate) fn lap_time(value: &mut Text<12>, seconds: u64) {
    let t = seconds;
    let _ = if t < 3600 {
        write!(value, "{:02}:{:02}", t / 60, t % 60)
    } else {
        write!(value, "{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    };
}

/// A segment's time or a gap to it: M:SS, or H:MM:SS from an hour.
pub(crate) fn clock(value: &mut Text<12>, seconds: u32) {
    let t = seconds;
    let _ = if t < 3600 {
        write!(value, "{}:{:02}", t / 60, t % 60)
    } else {
        write!(value, "{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    };
}

/// A grade in percent with one decimal, or "--%".
pub(crate) fn grade(value: &mut Text<12>, tenths: Option<i32>) {
    let _ = match tenths {
        Some(v) => write!(
            value,
            "{}{}.{}%",
            if v < 0 { "-" } else { "" },
            v.unsigned_abs() / 10,
            v.unsigned_abs() % 10
        ),
        None => value.push_str("--%"),
    };
}

/// The live readings a trace's shown line names, in its order.
pub const READINGS: [&str; 7] = ["time", "speed", "power", "hr", "cad", "dist", "grade"];

/// Which of the trace's shown readings the paused screen draws.
pub fn paused_readings() -> heapless::Vec<&'static str, 7> {
    tree_readings(ScreenId::RidePaused).unwrap_or_default()
}

pub(crate) fn shown(
    out: &mut impl Write,
    active_secs: u64,
    sample: &tornante_domain::ride::log::Sample,
    distance_mm: u64,
) -> core::fmt::Result {
    let mut values: [Text<12>; 7] = Default::default();
    elapsed(&mut values[0], active_secs);
    speed(&mut values[1], sample.speed_mm_s);
    whole(&mut values[2], sample.power_watts);
    whole(&mut values[3], sample.heart_bpm);
    whole(
        &mut values[4],
        sample.cadence_tenths.map(|tenths| (tenths + 5) / 10),
    );
    kilometres(&mut values[5], distance_mm);
    grade(&mut values[6], sample.gradient_tenths.map(i32::from));
    for (i, (name, value)) in READINGS.iter().zip(&values).enumerate() {
        let gap = if i == 0 { "" } else { " " };
        write!(out, "{gap}{name}={}", value.as_str())?;
    }
    Ok(())
}

/// A whole reading, or "--" without one.
pub(crate) fn whole(value: &mut Text<12>, reading: Option<impl core::fmt::Display>) {
    let _ = match reading {
        Some(v) => write!(value, "{v}"),
        None => value.push_str("--"),
    };
}

/// The largest box accept gives tile `component` on `device`'s panel: the
/// tile alone, grown over the whole screen.
#[cfg(test)]
pub(crate) fn largest_box(device: &tornante_draw::Device, component: u8) -> Rect {
    use crate::compose::input::Controls;
    use crate::compose::node::{Flags, Node, Size};
    use crate::compose::parse::Screen;
    use crate::compose::solve::Solved;
    let bytes = Node::leaf(component, 0, Size::grow(1)).bytes();
    let screen = Screen::parse(0, &bytes, &device.scaled, Controls::FREE).expect("accepted");
    let mut solved = Solved::EMPTY;
    screen.solve(Flags::NONE, &mut solved);
    let rect = solved.leaves()[0].rect.rect();
    assert_eq!(rect, device.scaled.screen());
    rect
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::builtin::{Laid, ScreenId};
    use crate::compose::node::Flags;
    use crate::screens::workout::Page;
    use std::boxed::Box;

    /// `view` solved and drawn, as the runtime shows its page.
    pub(super) fn prepared(mut view: View<'static>) -> View<'static> {
        view.compose_main();
        view.prepare();
        view
    }

    #[test]
    fn the_paused_screen_and_end_ride_are_centred() {
        for id in [ScreenId::RidePaused, ScreenId::RideEnd] {
            for device in tornante_draw::panels::ALL {
                let laid = Laid::new(id, device, Flags::NONE, None).unwrap();
                let leaves = laid.leaves();
                let above = i32::from(leaves[0].rect.top);
                let bottom = i32::from(leaves[leaves.len() - 1].rect.bottom);
                let height = device.scaled.panel.height;
                let floor = laid
                    .controls()
                    .cues()
                    .into_iter()
                    .flat_map(|cues| cues.shown())
                    .map(|cue| cue.tab(&device.keys, &device.scaled))
                    .filter(|tab| tab.bottom == height)
                    .map(|tab| tab.top)
                    .min()
                    .unwrap_or(height);
                let below = floor as i32 - bottom;
                assert!(
                    (above - below).abs() <= 1,
                    "{id:?}: {above} above, {below} below"
                );
            }
        }
    }

    #[test]
    fn longest_pause_lays_out_whole_between_the_cues() {
        for device in tornante_draw::panels::ALL {
            for auto in [false, true] {
                let mut view = View::new(Page::Ride, 0, None);
                view.device = device;
                view.pause_screen = true;
                view.auto_paused = auto;
                view.paused_secs = 359_999;
                view.active_secs = 359_999;
                let sample = tornante_domain::ride::log::Sample::default();
                let totals: &'static mut tornante_domain::ride::totals::Totals =
                    Box::leak(Box::new(tornante_domain::ride::totals::Totals::new()));
                totals.add(1000, 999_999_999, &sample, None);
                view.totals = totals;
                let mut view = prepared(view);
                let scene = view.prepare();
                scene.check_layout();
                let cues = scene.cues().to_vec();
                assert_eq!(cues.len(), 2, "resume and end");
                let canvas = view.canvas();
                let what = std::format!("paused on {:?}", device.scaled.panel);
                for shown in ["99:59:59", "Ride time", "Distance", "END", "RESUME"] {
                    assert!(canvas.shows(shown), "{what}: {shown}");
                }
                assert_eq!(canvas.shows("for 99:59:59"), !auto, "{what}");
                assert_eq!(canvas.shows("Ride on to resume"), auto, "{what}");
                assert_eq!(canvas.shows("Auto paused"), auto, "{what}");
                for run in &canvas.runs {
                    let rect = tornante_draw::chrome::Rect {
                        left: run.columns().start,
                        top: run.top,
                        right: run.columns().end,
                        bottom: run.bottom(),
                    };
                    let text = core::str::from_utf8(run.line.text());
                    for cue in &cues {
                        assert!(!cue.covers(rect, device), "{what}: {text:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn end_ride_puts_back_over_move_and_end_over_act() {
        use device_api::input::Role;
        use tornante_draw::cue::Icon;
        let view = View::new(Page::EndRide, 0, None);
        let mut view = prepared(view);
        let scene = view.prepare();
        scene.check_layout();
        let shown: std::vec::Vec<(Role, Icon)> = scene
            .cues()
            .iter()
            .map(|cue| (cue.role, cue.icon))
            .collect();
        assert_eq!(shown, [(Role::Act, Icon::Stop), (Role::Move, Icon::Back)]);
        for line in ["End ride?", "It will be saved", "0:00:00", "BACK", "END"] {
            assert!(view.canvas().shows(line), "{line}");
        }
    }

    /// The readings `page` draws, found by drawing it with every reading
    /// at a value nothing else on the page takes.
    fn drawn(page: Option<RidePage>) -> std::vec::Vec<&'static str> {
        use crate::screens::workout::Page;
        use std::boxed::Box;
        use tornante_domain::ride::log::Sample;
        let sample = Sample {
            speed_mm_s: Some(10_389),
            power_watts: Some(287),
            heart_bpm: Some(153),
            cadence_tenths: Some(914),
            gradient_tenths: Some(63),
            ..Sample::default()
        };
        let crumbs = Box::leak(Box::new([
            tornante_domain::ride::breadcrumb::Crumb {
                east: 0.0,
                north: 0.0,
                along: 0.0,
            },
            tornante_domain::ride::breadcrumb::Crumb {
                east: 400.0,
                north: 300.0,
                along: 500.0,
            },
        ]));
        let track = Track {
            crumbs,
            here: Some((400.0, 300.0)),
            ..Track::default()
        };
        let frame = Box::leak(Box::default());
        let mut map = MapCache::new(frame);
        let at = &tornante_draw::scaled::BASE;
        map.update(&track, map::ground(at, map::ground_rect(at)));
        let mut view = View::new(Page::Ride, 0, None);
        view.ride_page = page.unwrap_or_default();
        view.radar_paired = true;
        view.active_secs = 5_025;
        let totals: &'static mut tornante_domain::ride::totals::Totals =
            Box::leak(Box::new(tornante_domain::ride::totals::Totals::new()));
        totals.add(1000, 12_345_000, &Sample::default(), None);
        view.totals = totals;
        view.sample = sample;
        view.power_3s = sample.power_watts;
        match page {
            Some(RidePage::Climb) => view.show_climb(ClimbLent::NONE),
            Some(RidePage::ClimbMap) => {
                view.show_climb(ClimbLent::NONE);
                view.show_climb_map(map.filled());
            }
            Some(RidePage::Lap) => view.show_laps(&LapSheet::NONE),
            Some(RidePage::Segment) => view.show_segment(Race {
                segment: a_segment(None),
                leg: Leg::Before { start_mm: 180_000 },
            }),
            Some(RidePage::Map) => view.show_map(map.filled()),
            _ => {}
        }
        view.pause_screen = page.is_none();
        view.compose_main();
        view.prepare();
        let texts = runs_and_neighbour_pairs(view.canvas());
        let mut line = std::string::String::new();
        shown(
            &mut line,
            view.active_secs,
            &sample,
            view.totals.distance_mm(),
        )
        .unwrap();
        READINGS
            .into_iter()
            .zip(line.split(' '))
            .filter(|(reading, pair)| {
                let value = pair.split_once('=').unwrap().1;
                let distance_in_tenths = |word: &str| {
                    *reading == "dist" && value.len() == word.len() + 1 && value.starts_with(word)
                };
                texts.iter().any(|text| {
                    text.split(' ')
                        .any(|word| word == value || distance_in_tenths(word))
                })
            })
            .map(|(reading, _)| reading)
            .collect()
    }

    /// Each run's text, then each two neighbouring runs joined, as a grade
    /// and its `%` draw.
    fn runs_and_neighbour_pairs(
        canvas: &tornante_draw::canvas::Canvas,
    ) -> std::vec::Vec<std::string::String> {
        let runs: std::vec::Vec<std::string::String> = canvas
            .runs
            .iter()
            .map(|run| std::string::String::from_utf8_lossy(run.line.text()).into())
            .collect();
        let pairs = runs
            .windows(2)
            .map(|pair| std::format!("{}{}", pair[0], pair[1]));
        runs.iter().cloned().chain(pairs).collect()
    }

    #[test]
    fn each_page_declares_the_readings_it_draws() {
        for page in RidePage::ALL {
            let Some(readings) = page.readings() else {
                assert_eq!(page, RidePage::Workout, "its target picks the reading");
                continue;
            };
            assert_eq!(readings.to_vec(), drawn(Some(page)), "{page:?}");
        }
        assert_eq!(paused_readings().to_vec(), drawn(None), "paused");
    }

    #[test]
    fn pages_step_in_order_and_wrap_both_ways() {
        assert_eq!(RidePage::default(), RidePage::Main);
        let all = Deck::of(|_| true);
        assert!(all.pages().eq(RidePage::ALL));
        let free =
            Deck::of(|page| matches!(page, RidePage::Main | RidePage::Climb | RidePage::Map));
        assert_eq!(free.first(), RidePage::Main);
        assert_eq!(free.last(), RidePage::Map);
        assert_eq!(free.next(RidePage::Main), Some(RidePage::Climb));
        assert_eq!(free.next(RidePage::Climb), Some(RidePage::Map));
        assert_eq!(free.next(RidePage::Map), None);
        assert_eq!(free.preceding(RidePage::Main), RidePage::Map);
        for deck in [free, all] {
            assert_eq!(deck.next(deck.last()), None);
            assert_eq!(deck.preceding(deck.first()), deck.last());
            for page in deck.pages() {
                let next = deck.next(page).unwrap_or_else(|| deck.first());
                assert_eq!(deck.preceding(next), page);
            }
        }
        assert!(!free.contains(RidePage::Lap));
    }

    /// Radar alerts are safety-critical: even the farthest target is drawn
    /// whole above the band a toast may cover.
    #[test]
    fn radar_targets_stay_clear_of_toasts() {
        for range_mm in [0, 190_000, 200_000, 400_000] {
            let target = radar::Target {
                threat: radar::Threat::Approach,
                side: radar::Side::Behind,
                range_mm,
                closing_speed_cm_s: 0,
            };
            let at = &tornante_draw::scaled::BASE;
            let strip = &strip(at, 0);
            let bottom = usize::from(target_y(target, strip)) + strip.radius;
            assert!(bottom < chrome::TOAST.top, "{range_mm} mm");
            let mut snapshot = radar::Snapshot::default();
            snapshot.targets[0] = Some(target);
            for y in chrome::TOAST.top..chrome::HEIGHT {
                for x in 0..RADAR_WIDTH {
                    assert_eq!(
                        reference_radar_pixel(&radar(&snapshot, at, 0), x, y),
                        chrome::BLACK,
                        "({x}, {y})"
                    );
                }
            }
        }
    }

    #[test]
    fn formats_distance_speed_and_readings() {
        let format = |write: &dyn Fn(&mut Text<12>)| {
            let mut value = Text::new();
            write(&mut value);
            value.as_bytes().to_vec()
        };
        assert_eq!(format(&|v| kilometres(v, 4_999_800)), b"5.00");
        assert_eq!(format(&|v| kilometres(v, 0)), b"0.00");
        assert_eq!(format(&|v| kilometres(v, 99_994_999)), b"99.99");
        assert_eq!(format(&|v| kilometres(v, 123_456_000)), b"123.4");
        assert_eq!(format(&|v| speed(v, Some(8334))), b"30.0");
        assert_eq!(format(&|v| speed(v, Some(8333))), b"29.9");
        assert_eq!(format(&|v| speed(v, None)), b"--");
        assert_eq!(format(&|v| elapsed(v, 3725)), b"1:02:05");
        assert_eq!(format(&|v| lap_time(v, 312)), b"05:12");
        assert_eq!(format(&|v| lap_time(v, 3725)), b"1:02:05");
        assert_eq!(format(&|v| whole(v, Some(42))), b"42");
        assert_eq!(format(&|v| whole(v, None::<u16>)), b"--");
        assert_eq!(format(&|v| grade(v, Some(-35))), b"-3.5%");
        assert_eq!(format(&|v| grade(v, Some(-5))), b"-0.5%");
        assert_eq!(format(&|v| grade(v, Some(120))), b"12.0%");
        assert_eq!(format(&|v| grade(v, None)), b"--%");
    }
}
