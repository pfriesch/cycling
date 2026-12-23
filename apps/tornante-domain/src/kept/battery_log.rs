//! The device battery's charges and drains, kept in `battery.dat`.
//!
//! Every spell on USB power and every spell off it is one [`Session`]: when
//! it began, how long Tornante ran in it, the charge at each end and the points
//! gained or lost. From them the log answers what a battery's age shows in:
//! how many full charges it has taken, how long a full charge lasts, and how
//! that compares with the best this device has managed.
//!
//! Tornante does not run while it is off, so a charge taken then shows as a
//! higher percent at the next start and is logged with no duration. What the
//! battery loses while Tornante is off is not counted as a drain of the ride.
//!
//! The percent is the device's own and its calibration is not validated
//! (issue #88), so the health figure is an estimate from runtime, not a
//! measured capacity. Runtime also follows the backlight and the radios: only
//! long drains count, and only the middle one of the newest three.

use super::{StoreError, file};
use device_api::bulk::ReadWrite;
use firmware_services::files;

const FILE: &str = "battery.dat";
const MAGIC: [u8; 4] = *b"VBAT";
const VERSION: u8 = 1;
/// The sessions kept, newest last.
pub const KEPT: usize = 24;
const HEAD_BYTES: usize = 12;
const SESSION_BYTES: usize = 12;
const FILE_BYTES: usize = HEAD_BYTES + KEPT * SESSION_BYTES;

/// Points a session moves between two writes of the file, so a power cut
/// loses little and the card is not written for every percent.
const SAVE_POINTS: u8 = 5;
/// A rise over the last known percent that says the battery was charged
/// while Tornante was off, rather than that it rested.
const CHARGED_OFF_POINTS: u8 = 3;
/// A spell this short that moved nothing is a loose plug, not a session.
const TRIVIAL_MINUTES: u16 = 5;
/// A drain long enough to tell how long a full charge lasts.
const TELLING_POINTS: u8 = 20;
const TELLING_MINUTES: u16 = 60;
/// How many telling drains a runtime needs.
const TELLING: usize = 3;
const MINUTE_MS: u64 = 60_000;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Kind {
    #[default]
    Drain,
    Charge,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Session {
    pub kind: Kind,
    /// UTC seconds when it began; zero while the clock was not set.
    pub start_s: u32,
    /// How long Tornante ran in it; zero for a charge taken while Tornante was off.
    pub minutes: u16,
    pub from: u8,
    pub to: u8,
    /// Percent gained or lost while Tornante watched, or gained while off.
    pub points: u8,
    /// The last voltage reported, in the companion's millivolts.
    pub millivolts: u16,
}

impl Session {
    const EMPTY: Self = Self {
        kind: Kind::Drain,
        start_s: 0,
        minutes: 0,
        from: 0,
        to: 0,
        points: 0,
        millivolts: 0,
    };

    /// Minutes a whole charge lasts at this drain's rate, if it was long
    /// enough to say.
    pub fn full_minutes(&self) -> Option<u16> {
        let telling = self.kind == Kind::Drain
            && self.points >= TELLING_POINTS
            && self.minutes >= TELLING_MINUTES;
        let minutes = u32::from(self.minutes) * 100;
        telling.then(|| (minutes / u32::from(self.points)).min(u32::from(u16::MAX)) as u16)
    }

    fn encode(&self) -> [u8; SESSION_BYTES] {
        let [a, b, c, d] = self.start_s.to_le_bytes();
        let [e, f] = self.minutes.to_le_bytes();
        let [g, h] = self.millivolts.to_le_bytes();
        let kind = u8::from(self.kind == Kind::Charge);
        [
            kind,
            a,
            b,
            c,
            d,
            e,
            f,
            self.from,
            self.to,
            self.points,
            g,
            h,
        ]
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let &[kind, a, b, c, d, e, f, from, to, points, g, h] = bytes else {
            return None;
        };
        let kind = match kind {
            0 => Kind::Drain,
            1 => Kind::Charge,
            _ => return None,
        };
        (from <= 100 && to <= 100).then_some(Self {
            kind,
            start_s: u32::from_le_bytes([a, b, c, d]),
            minutes: u16::from_le_bytes([e, f]),
            from,
            to,
            points,
            millivolts: u16::from_le_bytes([g, h]),
        })
    }
}

/// One report of the battery.
#[derive(Clone, Copy, Debug)]
pub struct Report {
    pub percent: u8,
    pub millivolts: u16,
    pub charging: bool,
    /// UTC seconds, once the clock is set.
    pub utc_s: Option<u32>,
}

/// What the log says about the battery's age.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Health {
    /// Points charged since the log began; a hundred make one full charge.
    pub charged_points: u32,
    /// How long a full charge lasts now, in minutes.
    pub full_minutes: Option<u16>,
    /// That against the best this device has managed, in percent.
    pub percent: Option<u8>,
}

impl Health {
    /// Full charges taken, in tenths.
    pub const fn cycles_tenths(&self) -> u32 {
        self.charged_points / 10
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Log {
    sessions: [Session; KEPT],
    len: u8,
    charged_points: u32,
    best_minutes: u16,
}

impl Log {
    pub const EMPTY: Self = Self {
        sessions: [Session::EMPTY; KEPT],
        len: 0,
        charged_points: 0,
        best_minutes: 0,
    };

    /// The sessions, oldest first; the last is the one under way.
    pub fn sessions(&self) -> &[Session] {
        &self.sessions[..usize::from(self.len)]
    }

    pub fn health(&self) -> Health {
        let full_minutes = self.full_minutes();
        Health {
            charged_points: self.charged_points,
            full_minutes,
            percent: full_minutes.map(|now| {
                let best = u32::from(self.best_minutes.max(now)).max(1);
                (u32::from(now) * 100 / best) as u8
            }),
        }
    }

    /// The middle of the newest [`TELLING`] drains that tell.
    fn full_minutes(&self) -> Option<u16> {
        let mut newest = [0; TELLING];
        let mut found = 0;
        for minutes in (self.sessions().iter().rev()).filter_map(Session::full_minutes) {
            newest[found] = minutes;
            found += 1;
            if found == TELLING {
                newest.sort_unstable();
                return Some(newest[TELLING / 2]);
            }
        }
        None
    }

    fn last(&mut self) -> Option<&mut Session> {
        self.sessions[..usize::from(self.len)].last_mut()
    }

    fn push(&mut self, session: Session) {
        if usize::from(self.len) == KEPT {
            self.sessions.copy_within(1.., 0);
            self.len -= 1;
        }
        self.sessions[usize::from(self.len)] = session;
        self.len += 1;
    }

    fn encode(&self, put: &mut dyn FnMut(&[u8])) {
        put(&MAGIC);
        put(&[VERSION, self.len]);
        put(&self.charged_points.to_le_bytes());
        put(&self.best_minutes.to_le_bytes());
        for session in &self.sessions {
            put(&session.encode());
        }
    }

    fn decode(bytes: &[u8; FILE_BYTES]) -> Option<Self> {
        let (head, rest) = bytes.split_first_chunk::<HEAD_BYTES>()?;
        let &[_, _, _, _, VERSION, len, a, b, c, d, e, f] = head else {
            return None;
        };
        if head[..4] != MAGIC || usize::from(len) > KEPT {
            return None;
        }
        let mut sessions = [Session::EMPTY; KEPT];
        for (session, bytes) in sessions.iter_mut().zip(rest.as_chunks::<SESSION_BYTES>().0) {
            *session = Session::decode(bytes)?;
        }
        Some(Self {
            sessions,
            len,
            charged_points: u32::from_le_bytes([a, b, c, d]),
            best_minutes: u16::from_le_bytes([e, f]),
        })
    }
}

fn name() -> files::Name {
    files::Name::new(FILE).expect("a valid file name")
}

pub fn load(media: &mut impl ReadWrite) -> Result<Option<Log>, StoreError> {
    let mut bytes = [0; FILE_BYTES];
    let Some(length) = file::read(media, &name(), &mut bytes)? else {
        return Ok(None);
    };
    if crate::ride::another_version(&bytes[..length.min(FILE_BYTES)], &MAGIC, VERSION) {
        return Err(StoreError::Foreign);
    }
    if length != FILE_BYTES {
        return Err(StoreError::Damaged);
    }
    Log::decode(&bytes).map(Some).ok_or(StoreError::Damaged)
}

pub fn save(media: &mut impl ReadWrite, log: &Log) -> Result<(), StoreError> {
    file::write(media, &name(), |put| log.encode(put))
}

/// The log as it grows. It takes reports only once the file was read, so
/// this start is told apart from the last one.
#[derive(Clone, Copy, Debug)]
pub struct Watch {
    log: Log,
    /// This start has seen a report, and the last one's time.
    seen_ms: Option<u64>,
    /// Time in the session under way not yet a whole minute.
    part_ms: u64,
    /// The points of the session under way when it was last due a write.
    saved_points: u8,
    /// The session under way began in this start.
    began_here: bool,
    dirty: bool,
    /// The log differs from the file at all.
    changed: bool,
}

impl Default for Watch {
    fn default() -> Self {
        Self::new()
    }
}

impl Watch {
    pub const fn new() -> Self {
        Self {
            log: Log::EMPTY,
            seen_ms: None,
            part_ms: 0,
            saved_points: 0,
            began_here: false,
            dirty: false,
            changed: false,
        }
    }

    pub const fn log(&self) -> &Log {
        &self.log
    }

    /// Go on from the log the last start left.
    pub fn restore(&mut self, log: Log) {
        *self = Self { log, ..Self::new() };
    }

    /// Whether the file is behind by enough to write.
    pub const fn dirty(&self) -> bool {
        self.dirty
    }

    /// Whether the file is behind at all: worth a write before turning off.
    pub const fn changed(&self) -> bool {
        self.changed
    }

    pub fn saved(&mut self) {
        self.dirty = false;
        self.changed = false;
    }

    pub fn observe(&mut self, report: Report, now: u64) {
        let kind = if report.charging {
            Kind::Charge
        } else {
            Kind::Drain
        };
        let Some(seen_ms) = self.seen_ms.replace(now) else {
            self.start(kind, report);
            return;
        };
        match self.log.last() {
            Some(last) if last.kind == kind => {
                self.part_ms += now.saturating_sub(seen_ms);
                let minutes = (self.part_ms / MINUTE_MS) as u16;
                self.part_ms %= MINUTE_MS;
                last.minutes = last.minutes.saturating_add(minutes);
                self.changed |= minutes > 0;
                self.advance(report);
            }
            _ => self.begin(kind, report, report.percent),
        }
    }

    /// The first report since power-on: go on with the last session, or
    /// close it on what happened while Tornante was off.
    fn start(&mut self, kind: Kind, report: Report) {
        let percent = report.percent;
        let Some(last) = self.log.last().copied() else {
            self.begin(kind, report, percent);
            return;
        };
        self.saved_points = last.points;
        match (last.kind, kind) {
            (Kind::Drain, Kind::Drain) if percent > last.to.saturating_add(CHARGED_OFF_POINTS) => {
                // When it was plugged in is not known.
                let undated = Report {
                    utc_s: None,
                    ..report
                };
                self.begin(Kind::Charge, undated, last.to);
                self.advance(undated);
                self.begin(Kind::Drain, report, percent);
            }
            (Kind::Drain, Kind::Drain) => {
                // What was lost while off is no part of the drain.
                if let Some(last) = self.log.last() {
                    last.to = percent;
                    self.changed = true;
                }
            }
            (Kind::Drain, Kind::Charge) => {
                self.begin(kind, report, percent.min(last.to));
                self.advance(report);
            }
            (Kind::Charge, _) => {
                self.advance(report);
                if kind == Kind::Drain {
                    self.begin(kind, report, percent);
                }
            }
        }
    }

    /// Move the session under way to the report's percent. A gauge that
    /// flickers against its direction is left alone.
    fn advance(&mut self, report: Report) {
        let Some(last) = self.log.last() else {
            return;
        };
        last.millivolts = report.millivolts;
        if self.began_here && last.start_s == 0 && last.minutes < TRIVIAL_MINUTES {
            last.start_s = report.utc_s.unwrap_or(0);
        }
        let moved = match last.kind {
            Kind::Drain => last.to.saturating_sub(report.percent),
            Kind::Charge => report.percent.saturating_sub(last.to),
        };
        if moved == 0 {
            return;
        }
        self.changed = true;
        last.to = report.percent;
        last.points = last.points.saturating_add(moved);
        let (kind, points) = (last.kind, last.points);
        if kind == Kind::Charge {
            self.log.charged_points = self.log.charged_points.saturating_add(u32::from(moved));
        }
        if points.saturating_sub(self.saved_points) >= SAVE_POINTS {
            self.saved_points = points;
            self.dirty = true;
        }
    }

    fn begin(&mut self, kind: Kind, report: Report, from: u8) {
        self.part_ms = 0;
        self.dirty = true;
        self.changed = true;
        if let Some(best) = self.log.full_minutes() {
            self.log.best_minutes = self.log.best_minutes.max(best);
        }
        if let Some(last) = self.log.last()
            && last.points == 0
            && last.minutes < TRIVIAL_MINUTES
        {
            self.log.len -= 1;
            if let Some(before) = self.log.last()
                && before.kind == kind
            {
                self.saved_points = before.points;
                self.began_here = false;
                return;
            }
        }
        self.saved_points = 0;
        self.began_here = true;
        self.log.push(Session {
            kind,
            start_s: report.utc_s.unwrap_or(0),
            minutes: 0,
            from,
            to: from,
            points: 0,
            millivolts: report.millivolts,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    const UTC: u32 = 1_800_000_000;

    fn report(percent: u8, charging: bool) -> Report {
        Report {
            percent,
            millivolts: 3_900,
            charging,
            utc_s: Some(UTC),
        }
    }

    /// Runs `watch` from one percent to another, `minutes` a point.
    fn run(watch: &mut Watch, now: &mut u64, from: u8, to: u8, minutes: u64) {
        let charging = to > from;
        let mut percent = from;
        watch.observe(report(percent, charging), *now);
        while percent != to {
            percent = if charging { percent + 1 } else { percent - 1 };
            *now += minutes * MINUTE_MS;
            watch.observe(report(percent, charging), *now);
        }
    }

    fn restarted(watch: &Watch) -> Watch {
        let mut bytes = Vec::new();
        watch
            .log
            .encode(&mut |chunk| bytes.extend_from_slice(chunk));
        let mut next = Watch::new();
        next.restore(Log::decode(&bytes.try_into().unwrap()).unwrap());
        assert_eq!(next.log, watch.log);
        next
    }

    fn shape(log: &Log) -> Vec<(Kind, u8, u8, u8, u16)> {
        (log.sessions().iter())
            .map(|s| (s.kind, s.from, s.to, s.points, s.minutes))
            .collect()
    }

    #[test]
    fn a_ride_and_its_charge_are_two_sessions() {
        let (mut watch, mut now) = (Watch::new(), 0);
        run(&mut watch, &mut now, 90, 60, 6);
        now += 1_000;
        run(&mut watch, &mut now, 60, 100, 2);
        assert_eq!(
            shape(watch.log()),
            [
                (Kind::Drain, 90, 60, 30, 180),
                (Kind::Charge, 60, 100, 40, 80)
            ]
        );
        assert_eq!(watch.log().sessions()[0].start_s, UTC);
        assert_eq!(watch.log().health().cycles_tenths(), 4);
    }

    #[test]
    fn a_flickering_gauge_and_a_loose_plug_change_nothing() {
        let mut watch = Watch::new();
        for (second, percent) in [80, 79, 80, 79, 80, 79].into_iter().enumerate() {
            watch.observe(report(percent, false), second as u64 * 1_000);
        }
        watch.observe(report(79, true), 60_000);
        watch.observe(report(79, false), 61_000);
        watch.observe(report(78, false), 180_000);
        assert_eq!(shape(watch.log()), [(Kind::Drain, 80, 78, 2, 1)]);
    }

    #[test]
    fn a_restart_goes_on_with_the_drain_and_leaves_out_what_was_lost_while_off() {
        let (mut watch, mut now) = (Watch::new(), 0);
        run(&mut watch, &mut now, 90, 80, 6);
        let (mut watch, mut now) = (restarted(&watch), 5_000);
        run(&mut watch, &mut now, 76, 70, 6);
        assert_eq!(shape(watch.log()), [(Kind::Drain, 90, 70, 16, 96)]);
    }

    #[test]
    fn a_charge_taken_while_off_is_logged_at_the_next_start() {
        let (mut watch, mut now) = (Watch::new(), 0);
        run(&mut watch, &mut now, 50, 40, 6);
        let mut watch = restarted(&watch);
        watch.observe(report(95, false), 5_000);
        assert_eq!(
            shape(watch.log()),
            [
                (Kind::Drain, 50, 40, 10, 60),
                (Kind::Charge, 40, 95, 55, 0),
                (Kind::Drain, 95, 95, 0, 0)
            ]
        );
        let starts: Vec<_> = watch.log().sessions().iter().map(|s| s.start_s).collect();
        assert_eq!(starts, [UTC, 0, UTC], "when it was plugged in is not known");
        // Plugged in before the start, and finished while off.
        let mut watch = restarted(&watch);
        watch.observe(report(97, true), 5_000);
        let mut watch = restarted(&watch);
        watch.observe(report(100, false), 5_000);
        let kinds: Vec<_> = watch.log().sessions().iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [Kind::Drain, Kind::Charge, Kind::Drain]);
        assert_eq!(watch.log().charged_points, 60);
    }

    #[test]
    fn health_compares_the_newest_drains_with_the_best() {
        let (mut watch, mut now) = (Watch::new(), 0);
        for _ in 0..2 {
            run(&mut watch, &mut now, 90, 50, 9);
            run(&mut watch, &mut now, 50, 90, 1);
        }
        assert_eq!(watch.log().health().full_minutes, None, "two say little");
        run(&mut watch, &mut now, 90, 50, 9);
        run(&mut watch, &mut now, 50, 90, 1);
        let health = watch.log().health();
        assert_eq!(
            (health.full_minutes, health.percent),
            (Some(900), Some(100))
        );
        // One hard ride moves nothing; three show the battery has aged.
        run(&mut watch, &mut now, 90, 50, 6);
        run(&mut watch, &mut now, 50, 90, 1);
        assert_eq!(watch.log().health().percent, Some(100));
        for _ in 0..2 {
            run(&mut watch, &mut now, 90, 50, 6);
            run(&mut watch, &mut now, 50, 90, 1);
        }
        assert_eq!(watch.log().health().percent, Some(66));
        // A short drain does not tell.
        run(&mut watch, &mut now, 90, 80, 1);
        assert_eq!(watch.log().health().percent, Some(66));
    }

    #[test]
    fn the_file_is_due_at_each_session_and_every_five_points() {
        let mut watch = Watch::new();
        watch.observe(report(90, false), 0);
        assert!(watch.dirty());
        let mut writes = 0;
        for point in 1..=20u8 {
            watch.saved();
            watch.observe(report(90 - point, false), u64::from(point) * MINUTE_MS);
            writes += usize::from(watch.dirty());
        }
        assert_eq!(writes, 4);
    }

    #[test]
    fn the_log_keeps_the_newest_sessions_and_the_charge_of_all() {
        let (mut watch, mut now) = (Watch::new(), 0);
        for _ in 0..KEPT {
            run(&mut watch, &mut now, 90, 80, 6);
            run(&mut watch, &mut now, 80, 90, 1);
        }
        assert_eq!(watch.log().sessions().len(), KEPT);
        assert_eq!(watch.log().charged_points, KEPT as u32 * 10);
        restarted(&watch);
    }

    #[test]
    fn a_file_round_trips_and_a_newer_one_is_foreign() {
        let mut media = crate::testing::formatted();
        assert_eq!(load(&mut media), Ok(None));
        let (mut watch, mut now) = (Watch::new(), 0);
        run(&mut watch, &mut now, 90, 60, 6);
        assert_eq!(save(&mut media, watch.log()), Ok(()));
        assert_eq!(load(&mut media), Ok(Some(*watch.log())));
        file::write(&mut media, &name(), |put| {
            put(&MAGIC);
            put(&[VERSION + 1, 0]);
        })
        .unwrap();
        assert_eq!(load(&mut media), Err(StoreError::Foreign));
        file::write(&mut media, &name(), |put| put(b"VBAT\x01")).unwrap();
        assert_eq!(load(&mut media), Err(StoreError::Damaged));
    }
}
