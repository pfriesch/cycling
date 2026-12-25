//! Segments: stretches of road the rider races against their own best time.
//!
//! The phone brings them, each with the rider's best time and, where it is
//! known, when that ride passed each point (`kept::segments`). `Chase` reads
//! every new fix of a ride. It says when a start is near, starts the clock as
//! the rider crosses the start line in the segment's direction, follows them
//! along it, and stops the clock at the end line. Both crossings are timed
//! between the two fixes about them, since a receiver reports once a second.
//!
//! The clock runs on through a stop, as Strava's elapsed time does. One
//! segment is raced at a time: one that starts during another is not timed.
use super::climb::{STEP_MM, Steepness};
use super::course::{Folder, NAME};
use super::geo::{Frame, distance};
use crate::kept::segments::MAX_BYTES;
use libm::sqrtf;

/// Points a segment keeps.
pub const POINTS: usize = 128;
/// Segments kept at once.
pub const SEGMENTS: usize = 12;

/// The rider crosses a line this far to either side of its point, metres.
const LINE_M: f32 = 25.0;
/// The way a line faces is read over this much of the segment.
const FACING_M: f32 = 15.0;
/// Two fixes further apart than this, or longer ago, are no crossing.
const STEP_M: f32 = 250.0;
const STEP_MS: u64 = 10_000;
/// A start this close ahead of the rider is announced, and kept until it is
/// `LOSE_M` away.
const NEAR_M: f32 = 300.0;
const LOSE_M: f32 = 360.0;
/// It is lost too this much farther away than the rider has been, and another
/// start takes its place only this much closer.
const LOSE_BY_M: f32 = 100.0;
const CLOSER_M: f32 = 50.0;
/// The rider heads for a start within about 60 degrees of straight at it.
const TOWARDS: f32 = 0.5;
/// Farther than this from the segment the rider is off it, and gives it up
/// after `OFF_MS`, or at once past `GONE_M`.
const OFF_M: f32 = 40.0;
const OFF_MS: u64 = 15_000;
const GONE_M: f32 = 250.0;
/// The rider is looked for this far behind where they were last, and ahead
/// as far as a fast descent takes them.
const BACK_MM: u32 = 30_000;
const AHEAD_MM: u32 = 50_000;
const FASTEST_MM_MS: u32 = 30;
/// The end line counts only this close to the segment's end, so a loop does
/// not end where it starts.
const END_MM: u32 = 100_000;
/// How long the result shows.
pub const RESULT_MS: u64 = 15_000;
/// Steepness is the grade over this much of the segment about a place.
const GRADE_MM: u32 = 100_000;
/// Where a road is ridden twice, a later place on it must be this much nearer
/// than an earlier one to be the rider's.
const LATER_M: f32 = 10.0;

/// A segment that gains or loses this much of its length in all, in tenths of
/// a percent, is a mountain's; and one flat enough that all its ups and downs
/// together stay under `FLAT_TENTHS` is flat.
const MOUNTAIN_TENTHS: i32 = 30;
const FLAT_TENTHS: i32 = 15;

/// The road a segment is, as its page is laid out for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terrain {
    /// Up or down nearly all the way.
    Mountain,
    Flat,
    /// Flats and climbs, or up and down.
    Both,
}

/// A point along a segment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub lat_e7: i32,
    pub lon_e7: i32,
    /// Millimetres along the segment.
    pub along_mm: u32,
    pub altitude_dm: i16,
    /// Seconds into the best ride as it passed; zero without `splits`.
    pub best_s: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    /// Strava's number for it.
    pub id: u64,
    pub(crate) name: [u8; NAME],
    pub(crate) name_len: u8,
    pub(crate) len: u8,
    /// The rider's best time in seconds, 0 before there is one.
    pub best_s: u32,
    /// The points hold when the best ride passed them. Without, the best is
    /// taken to have been ridden at an even speed.
    pub splits: bool,
    pub(crate) points: [Point; POINTS],
}

impl Segment {
    pub(crate) const BLANK: Self = Self {
        id: 0,
        name: [0; NAME],
        name_len: 0,
        len: 0,
        best_s: 0,
        splits: false,
        points: [Point {
            lat_e7: 0,
            lon_e7: 0,
            along_mm: 0,
            altitude_dm: 0,
            best_s: 0,
        }; POINTS],
    };

    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..usize::from(self.name_len)]).unwrap_or("")
    }

    /// Keep `text`, folded to what the device's faces draw.
    pub(crate) fn set_name(&mut self, text: &[u8]) {
        self.name = [0; NAME];
        self.name_len = 0;
        let mut folder = Folder::new();
        for &byte in text {
            folder.push(byte, |byte| {
                self.name[usize::from(self.name_len)] = byte;
                self.name_len += 1;
            });
        }
        if self.name_len == 0 {
            self.set_name(b"SEGMENT");
        }
    }

    pub fn points(&self) -> &[Point] {
        &self.points[..usize::from(self.len)]
    }

    pub fn length_mm(&self) -> u32 {
        self.points().last().map_or(0, |point| point.along_mm)
    }

    pub fn best_s(&self) -> Option<u32> {
        (self.best_s > 0).then_some(self.best_s)
    }

    /// The points before and after `along_mm`.
    fn about(&self, along_mm: u32) -> Option<(&Point, &Point)> {
        let points = self.points();
        let after = points
            .partition_point(|point| point.along_mm <= along_mm)
            .clamp(1, points.len().max(2) - 1);
        Some((points.get(after - 1)?, points.get(after)?))
    }

    pub fn altitude_dm(&self, along_mm: u32) -> i32 {
        self.about(along_mm).map_or(0, |(a, b)| {
            between(
                along_mm,
                (a.along_mm, b.along_mm),
                (i64::from(a.altitude_dm), i64::from(b.altitude_dm)),
            ) as i32
        })
    }

    /// The grade about `along_mm`, in tenths of a percent.
    pub fn grade_tenths(&self, along_mm: u32) -> i32 {
        let from = along_mm.saturating_sub(GRADE_MM / 2);
        let to = (along_mm + GRADE_MM / 2).min(self.length_mm());
        self.grade_over(from, to)
    }

    pub fn average_grade_tenths(&self) -> i32 {
        self.grade_over(0, self.length_mm())
    }

    fn grade_over(&self, from: u32, to: u32) -> i32 {
        let run = i64::from(to.saturating_sub(from));
        if run < STEP_MM as i64 {
            return 0;
        }
        let rise = i64::from(self.altitude_dm(to) - self.altitude_dm(from));
        (rise * 100_000 / run) as i32
    }

    pub fn terrain(&self) -> Terrain {
        if self.average_grade_tenths().abs() >= MOUNTAIN_TENTHS {
            return Terrain::Mountain;
        }
        let moved: i64 = (self.points().windows(2))
            .map(|pair| (i64::from(pair[1].altitude_dm) - i64::from(pair[0].altitude_dm)).abs())
            .sum();
        // Decimetres over millimetres, in tenths of a percent.
        let tenths = moved * 100_000 / i64::from(self.length_mm().max(1));
        if tenths < i64::from(FLAT_TENTHS) {
            Terrain::Flat
        } else {
            Terrain::Both
        }
    }

    pub fn steepness(&self, along_mm: u32) -> Steepness {
        Steepness::of(self.grade_tenths(along_mm))
    }

    /// Milliseconds into the best ride at `along_mm`.
    pub fn best_ms_at(&self, along_mm: u32) -> Option<u64> {
        let best = i64::from(self.best_s()?) * 1000;
        let length = self.length_mm().max(1);
        if along_mm >= length {
            return Some(best as u64);
        }
        if !self.splits {
            return Some((best * i64::from(along_mm) / i64::from(length)) as u64);
        }
        let (a, b) = self.about(along_mm)?;
        let ms = |point: &Point| i64::from(point.best_s) * 1000;
        Some(between(along_mm, (a.along_mm, b.along_mm), (ms(a), ms(b))) as u64)
    }

    /// Where the best ride was `ms` after its start.
    pub fn best_along_mm(&self, ms: u64) -> Option<u32> {
        let best = u64::from(self.best_s()?) * 1000;
        let length = self.length_mm();
        if ms >= best {
            return Some(length);
        }
        if !self.splits {
            return Some((u64::from(length) * ms / best) as u32);
        }
        let points = self.points();
        let at = |point: &Point| u64::from(point.best_s) * 1000;
        let after = points
            .partition_point(|point| at(point) <= ms)
            .clamp(1, points.len() - 1);
        let (a, b) = (&points[after - 1], &points[after]);
        let (from, to) = (at(a), at(b).max(at(a) + 1));
        let into = u64::from(b.along_mm - a.along_mm) * ms.saturating_sub(from).min(to - from)
            / (to - from);
        Some(a.along_mm + into as u32)
    }
}

/// `values` read at `at` between `ends`, held at either.
fn between(at: u32, ends: (u32, u32), values: (i64, i64)) -> i64 {
    let run = i64::from(ends.1.saturating_sub(ends.0));
    let into = i64::from(at.clamp(ends.0, ends.1) - ends.0);
    if run == 0 {
        return values.1;
    }
    values.0 + (values.1 - values.0) * into / run
}

/// The segments kept, in the order the phone brought them.
pub struct Segments {
    pub(crate) items: [Segment; SEGMENTS],
    pub(crate) len: u8,
    /// How many places on FILES were read.
    pub(crate) read: u8,
    /// Room to read a record and to check it before it takes a place.
    pub(crate) bytes: [u8; MAX_BYTES],
    pub(crate) spare: Segment,
}

impl Default for Segments {
    fn default() -> Self {
        Self::new()
    }
}

impl Segments {
    pub const fn new() -> Self {
        Self {
            items: [Segment::BLANK; SEGMENTS],
            len: 0,
            read: 0,
            bytes: [0; MAX_BYTES],
            spare: Segment::BLANK,
        }
    }

    pub fn list(&self) -> &[Segment] {
        &self.items[..usize::from(self.len)]
    }

    pub fn get(&self, index: usize) -> Option<&Segment> {
        self.list().get(index)
    }

    pub fn position(&self, id: u64) -> Option<usize> {
        self.list().iter().position(|segment| segment.id == id)
    }
}

/// Where the rider is with a segment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Away,
    /// Its start is this far ahead, as the crow flies.
    Near { index: u8, start_mm: u32 },
    On {
        index: u8,
        start_ms: u64,
        along_mm: u32,
        /// When the rider was at `along_mm`.
        at_ms: u64,
        /// Since when they are off it.
        off_ms: Option<u64>,
    },
    /// Ridden to its end; it shows until `until_ms`.
    Done {
        index: u8,
        result: Finish,
        until_ms: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finish {
    pub time_ms: u32,
    /// The best time before this one, in seconds.
    pub before_s: Option<u32>,
}

impl Finish {
    /// The time as Strava writes it: whole seconds.
    pub const fn seconds(self) -> u32 {
        (self.time_ms + 500) / 1000
    }

    /// Faster than any time before, or the first.
    pub fn best(self) -> bool {
        self.before_s.is_none_or(|before| self.seconds() < before)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Near,
    Started,
    Finished(Finish),
    /// The rider left the segment before its end.
    Left,
}

/// What the Segment page shows of the chase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub index: u8,
    pub leg: Leg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leg {
    Before {
        start_mm: u32,
    },
    On {
        time_s: u32,
        along_mm: u32,
        /// Seconds ahead of the best, negative behind.
        ahead_s: Option<i32>,
        /// Where the best ride was by now.
        best_mm: Option<u32>,
    },
    After(Finish),
}

pub struct Chase {
    stage: Stage,
    /// The last fix and when it was taken.
    last: Option<((i32, i32), u64)>,
    /// When this ride passed each point of the segment under way, and how
    /// many it has.
    passed_s: [u16; POINTS],
    passed: u8,
    /// The closest the rider was to the start near, metres.
    closest_m: f32,
    /// A start crossed as a segment ends, and when: the next lap, or the
    /// segment that follows.
    again: Option<(u8, u64)>,
}

impl Default for Chase {
    fn default() -> Self {
        Self::new()
    }
}

/// The straight between two fixes.
struct Step {
    from: (i32, i32),
    to: (i32, i32),
    from_ms: u64,
    to_ms: u64,
}

impl Step {
    /// Quick enough to say when a line was crossed.
    const fn quick(&self) -> bool {
        self.to_ms - self.from_ms <= STEP_MS
    }

    /// When the step crosses the line at `at` that `facing` crosses squarely.
    fn crosses(&self, at: &Point, facing: (f32, f32)) -> Option<u64> {
        let frame = Frame::at((at.lat_e7, at.lon_e7));
        let (a, b) = (
            frame.place(self.from.0, self.from.1),
            frame.place(self.to.0, self.to.1),
        );
        let along = |p: (f32, f32)| p.0 * facing.0 + p.1 * facing.1;
        let (before, after) = (along(a), along(b));
        if !(before < 0.0 && after >= 0.0) || distance(a, b) > STEP_M {
            return None;
        }
        let share = before / (before - after);
        let there = (a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share);
        let aside = there.0 * facing.1 - there.1 * facing.0;
        (aside.abs() <= LINE_M)
            .then(|| self.from_ms + ((self.to_ms - self.from_ms) as f32 * share) as u64)
    }
}

fn unit(v: (f32, f32)) -> Option<(f32, f32)> {
    let length = sqrtf(v.0 * v.0 + v.1 * v.1);
    (length > 0.01).then(|| (v.0 / length, v.1 / length))
}

/// The way `points` go from `at`, the first of them, or towards it from the
/// others.
fn facing<'a>(at: &Point, mut points: impl Iterator<Item = &'a Point>) -> Option<(f32, f32)> {
    let frame = Frame::at((at.lat_e7, at.lon_e7));
    let place = |point: &Point| frame.place(point.lat_e7, point.lon_e7);
    let mut last = None;
    let far = points.by_ref().map(place).find(|&p| {
        last = Some(p);
        distance((0.0, 0.0), p) >= FACING_M
    });
    unit(far.or(last)?)
}

impl Segment {
    fn started(&self, step: &Step) -> Option<u64> {
        let (first, rest) = self.points().split_first()?;
        step.crosses(first, facing(first, rest.iter())?)
    }

    fn ended(&self, step: &Step) -> Option<u64> {
        let (last, rest) = self.points().split_last()?;
        let (east, north) = facing(last, rest.iter().rev())?;
        step.crosses(last, (-east, -north))
    }

    /// The place on the segment nearest to `at` from `from_mm` to `to_mm`
    /// along it, and how far off it is in metres.
    fn nearest(&self, at: (i32, i32), from_mm: u32, to_mm: u32) -> Option<(u32, f32)> {
        let frame = Frame::at(at);
        let place = |point: &Point| frame.place(point.lat_e7, point.lon_e7);
        let legs = (self.points().windows(2))
            .filter(|leg| leg[1].along_mm >= from_mm && leg[0].along_mm <= to_mm);
        legs.map(|leg| {
            let (a, b) = (place(&leg[0]), place(&leg[1]));
            let (east, north) = (b.0 - a.0, b.1 - a.1);
            let square = east * east + north * north;
            let run = (leg[1].along_mm - leg[0].along_mm) as f32;
            let share_at = |mm: u32| match run > 0.0 {
                true => (mm.saturating_sub(leg[0].along_mm) as f32 / run).min(1.0),
                false => 0.0,
            };
            let share = if square > 0.0 {
                let share = -(a.0 * east + a.1 * north) / square;
                share.max(share_at(from_mm)).min(share_at(to_mm))
            } else {
                0.0
            };
            let off = distance((0.0, 0.0), (a.0 + east * share, a.1 + north * share));
            (leg[0].along_mm + (run * share) as u32, off)
        })
        .reduce(|best, next| {
            let follows = next.0 <= best.0.saturating_add(BACK_MM);
            let nearer = if follows { 0.0 } else { LATER_M };
            if next.1 + nearer < best.1 { next } else { best }
        })
    }
}

/// The segment whose start `step` crosses, and when.
fn start_in(segments: &Segments, step: &Step) -> Option<(u8, u64)> {
    if !step.quick() {
        return None;
    }
    let mut started = (segments.list().iter().enumerate())
        .filter_map(|(index, segment)| Some((index as u8, segment.started(step)?)));
    started.next()
}

impl Chase {
    pub const fn new() -> Self {
        Self {
            stage: Stage::Away,
            last: None,
            passed_s: [0; POINTS],
            passed: 0,
            closest_m: 0.0,
            again: None,
        }
    }

    /// The segment just finished runs straight into the next: its result
    /// does not stay on the page.
    pub const fn runs_on(&self) -> bool {
        self.again.is_some()
    }

    pub const fn stage(&self) -> Stage {
        self.stage
    }

    /// Forget everything, as between rides or once the segments change.
    pub fn reset(&mut self) {
        self.stage = Stage::Away;
        self.last = None;
        self.passed = 0;
        self.again = None;
    }

    /// Take the ride's position, taken at `at_ms`, and what it says now.
    pub fn observe(
        &mut self,
        segments: &Segments,
        fix: Option<((i32, i32), u64)>,
        now: u64,
    ) -> Option<Event> {
        if let Stage::Done { until_ms, .. } = self.stage
            && now >= until_ms
        {
            self.stage = Stage::Away;
        }
        let new = fix.filter(|&(_, ms)| self.last.is_none_or(|(_, last)| last != ms));
        let Some((to, to_ms)) = new else {
            return self.give_up(now);
        };
        if self.last.is_some_and(|(last, _)| last == to) {
            // Standing still: the way from here starts now.
            self.last = Some((to, to_ms));
            if let Stage::On {
                at_ms,
                off_ms: None,
                ..
            } = &mut self.stage
            {
                *at_ms = to_ms;
            }
            return self.give_up(now);
        }
        let last = self.last.replace((to, to_ms));
        let step = last
            .filter(|&(_, from_ms)| to_ms > from_ms)
            .map(|(from, from_ms)| Step {
                from,
                to,
                from_ms,
                to_ms,
            });
        if let Stage::On { .. } = self.stage {
            return self.follow(segments, to, to_ms, step.as_ref());
        }
        let start =
            (self.again.take()).or_else(|| step.as_ref().and_then(|step| start_in(segments, step)));
        if let Some(start) = start {
            self.begin(start);
            self.follow(segments, to, to_ms, None);
            return Some(Event::Started);
        }
        let step = step?;
        if matches!(self.stage, Stage::Done { .. }) {
            return None;
        }
        self.approach(segments, &step)
    }

    fn begin(&mut self, (index, start_ms): (u8, u64)) {
        self.stage = Stage::On {
            index,
            start_ms,
            along_mm: 0,
            at_ms: start_ms,
            off_ms: None,
        };
        self.passed_s[0] = 0;
        self.passed = 1;
        self.again = None;
    }

    fn approach(&mut self, segments: &Segments, step: &Step) -> Option<Event> {
        let frame = Frame::at(step.to);
        let from = frame.place(step.from.0, step.from.1);
        let way = unit((-from.0, -from.1));
        let near = match self.stage {
            Stage::Near { index, .. } => Some(usize::from(index)),
            _ => None,
        };
        let next = (segments.list().iter().enumerate())
            .filter_map(|(index, segment)| {
                let first = segment.points().first()?;
                let start = frame.place(first.lat_e7, first.lon_e7);
                let away = distance((0.0, 0.0), start);
                if near == Some(index) {
                    // A bend in the approach is no turning away.
                    let kept = away <= LOSE_M && away <= self.closest_m + LOSE_BY_M;
                    return kept.then_some((index, away, away - CLOSER_M));
                }
                let (to, way) = (unit(start)?, way?);
                let towards = way.0 * to.0 + way.1 * to.1 >= TOWARDS;
                (towards && away <= NEAR_M).then_some((index, away, away))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2));
        if let Some((index, away, _)) = next {
            let same = near == Some(index);
            self.closest_m = if same { away.min(self.closest_m) } else { away };
        }
        self.stage = match next {
            Some((index, away, _)) => Stage::Near {
                index: index as u8,
                start_mm: (away * 1000.0) as u32,
            },
            None => Stage::Away,
        };
        (near.is_none() && next.is_some()).then_some(Event::Near)
    }

    /// The segment under way, once the rider has been off it too long.
    fn give_up(&mut self, now: u64) -> Option<Event> {
        let Stage::On {
            off_ms: Some(off_ms),
            ..
        } = self.stage
        else {
            return None;
        };
        (now.saturating_sub(off_ms) >= OFF_MS).then(|| {
            self.stage = Stage::Away;
            self.again = None;
            Event::Left
        })
    }

    fn follow(
        &mut self,
        segments: &Segments,
        to: (i32, i32),
        to_ms: u64,
        step: Option<&Step>,
    ) -> Option<Event> {
        let Stage::On {
            index,
            start_ms,
            along_mm,
            at_ms,
            off_ms,
        } = self.stage
        else {
            return None;
        };
        let Some(segment) = segments.get(usize::from(index)) else {
            self.reset();
            return None;
        };
        let length = segment.length_mm();
        let again = step
            .filter(|step| step.quick())
            .and_then(|step| segment.started(step));
        if let Some(again_ms) = again {
            if along_mm > length / 2 {
                if along_mm.saturating_add(END_MM) >= length {
                    // The next lap starts a little before this one ends.
                    self.again = Some((index, again_ms));
                }
            } else if along_mm <= END_MM {
                // They came back to the line for a proper start.
                self.begin((index, again_ms));
                return self.follow(segments, to, to_ms, None);
            }
        }
        let ridden = u32::try_from(to_ms.saturating_sub(at_ms)).unwrap_or(u32::MAX);
        let reach = ridden.saturating_mul(FASTEST_MM_MS).max(AHEAD_MM);
        let ahead_mm = along_mm.saturating_add(reach);
        if ahead_mm.saturating_add(END_MM) >= length
            && along_mm.saturating_add(reach.max(END_MM)) >= length
            && let Some(end_ms) = step.and_then(|step| segment.ended(step))
        {
            self.pass(segment, (along_mm, at_ms), (length, end_ms), start_ms);
            let result = Finish {
                time_ms: u32::try_from(end_ms.saturating_sub(start_ms)).unwrap_or(u32::MAX),
                before_s: segment.best_s(),
            };
            self.stage = Stage::Done {
                index,
                result,
                until_ms: end_ms + RESULT_MS,
            };
            if let Some(start) = step.and_then(|step| start_in(segments, step)) {
                self.again = Some(start);
            }
            return Some(Event::Finished(result));
        }
        let place = segment.nearest(to, along_mm.saturating_sub(BACK_MM), ahead_mm);
        let (found_mm, off_m) = place?;
        if off_m > GONE_M {
            self.stage = Stage::Away;
            self.again = None;
            return Some(Event::Left);
        }
        if off_m > OFF_M {
            self.stage = Stage::On {
                index,
                start_ms,
                along_mm,
                at_ms,
                off_ms: off_ms.or(Some(to_ms)),
            };
            return self.give_up(to_ms);
        }
        let on_mm = found_mm.max(along_mm);
        self.pass(segment, (along_mm, at_ms), (on_mm, to_ms), start_ms);
        self.stage = Stage::On {
            index,
            start_ms,
            along_mm: on_mm,
            at_ms: to_ms,
            off_ms: None,
        };
        None
    }

    /// Note when the points between two places on the segment were passed.
    fn pass(&mut self, segment: &Segment, from: (u32, u64), to: (u32, u64), start_ms: u64) {
        let points = segment.points();
        while let Some(point) = points.get(usize::from(self.passed))
            && point.along_mm <= to.0
        {
            let ms = between(point.along_mm, (from.0, to.0), (from.1 as i64, to.1 as i64));
            let s = (ms.saturating_sub(start_ms as i64) + 500) / 1000;
            self.passed_s[usize::from(self.passed)] = s.clamp(0, i64::from(u16::MAX)) as u16;
            self.passed += 1;
        }
    }

    /// Make the ride just finished the best to race from here on, if it is.
    /// In memory only: the phone brings the rider's best from Strava.
    pub fn keep_best(&self, segments: &mut Segments) {
        let Stage::Done { index, result, .. } = self.stage else {
            return;
        };
        let Some(segment) = segments.items.get_mut(usize::from(index)) else {
            return;
        };
        if !result.best() || self.passed != segment.len {
            return;
        }
        segment.best_s = result.seconds();
        segment.splits = result.seconds() <= u32::from(u16::MAX);
        for (point, &s) in segment.points.iter_mut().zip(&self.passed_s) {
            point.best_s = s;
        }
    }

    /// What the page shows at `now`.
    pub fn shown(&self, segments: &Segments, now: u64) -> Option<Shown> {
        let (index, leg) = match self.stage {
            Stage::Away => return None,
            Stage::Near { index, start_mm } => (index, Leg::Before { start_mm }),
            Stage::On {
                index,
                start_ms,
                along_mm,
                at_ms,
                ..
            } => {
                let segment = segments.get(usize::from(index))?;
                let time_ms = now.saturating_sub(start_ms);
                // Against the clock at the last place known, so a second
                // without a fix is no second lost.
                let ahead_s = segment.best_ms_at(along_mm).map(|best| {
                    let ms = best as i64 - at_ms.saturating_sub(start_ms) as i64;
                    ((ms + 500).div_euclid(1000)).clamp(-35_999, 35_999) as i32
                });
                (
                    index,
                    Leg::On {
                        time_s: u32::try_from(time_ms / 1000).unwrap_or(u32::MAX),
                        along_mm,
                        ahead_s,
                        best_mm: segment.best_along_mm(time_ms),
                    },
                )
            }
            Stage::Done { index, result, .. } => (index, Leg::After(result)),
        };
        segments.get(usize::from(index))?;
        Some(Shown { index, leg })
    }
}

#[cfg(test)]
mod tests;
