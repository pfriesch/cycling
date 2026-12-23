//! Electronic shifters' battery drain, kept in `shift.dat`.
//!
//! A Di2 reports whole percent while awake, and a charge lasts weeks, so one
//! power-on sees only a few points fall. The log keeps each groupset's learned
//! drain: awake minutes, points fallen and the number of separate falls. From
//! them it estimates how many hours of riding remain.
//!
//! Time counts only while reports are fresh; a groupset that goes away and
//! comes back starts a new baseline so what was lost unseen adds no points.

use super::{StoreError, file};
use device_api::ant::Identity;
use device_api::bulk::ReadWrite;
use firmware_services::files;

const FILE: &str = "shift.dat";
const MAGIC: [u8; 4] = *b"VSHB";
const VERSION: u8 = 1;
/// The groupsets remembered, least recently seen evicted.
pub const KEPT: usize = 4;
const HEAD_BYTES: usize = 6;
const RECORD_BYTES: usize = 16;
const FILE_BYTES: usize = HEAD_BYTES + KEPT * RECORD_BYTES;
const MINUTE_MS: u64 = 60_000;
const MAX_GAP_MS: u64 = 30_000;
/// A fall larger than this is a jump, not a drain.
const MAX_JUMP: u8 = 20;
/// A rise this far over the low since the baseline is a charge.
const CHARGE_RISE: u8 = 3;
const MIN_POINTS: u16 = 5;
const MIN_FALLS: u8 = 3;
const MIN_MINUTES: u32 = 120;
/// Points at which the learned totals are halved to follow an aging battery.
const HALVE_POINTS: u16 = 60;

/// What the log says about one groupset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Known {
    /// Last reported percent.
    pub percent: u8,
    /// UTC seconds of that report; zero while the clock was not set.
    pub seen_s: u32,
    /// Awake minutes left at the learned rate.
    pub minutes_left: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Record {
    peer: Identity,
    percent: u8,
    seen_s: u32,
    minutes: u32,
    points: u16,
    falls: u8,
}

impl Record {
    const EMPTY: Self = Self {
        peer: Identity {
            device_type: 0,
            device_number: 0,
            transmission_type: 0,
        },
        percent: 0,
        seen_s: 0,
        minutes: 0,
        points: 0,
        falls: 0,
    };

    fn encode(&self) -> [u8; RECORD_BYTES] {
        let [n0, n1] = self.peer.device_number.to_le_bytes();
        let [a, b, c, d] = self.seen_s.to_le_bytes();
        let [e, f, g, h] = self.minutes.to_le_bytes();
        let [i, j] = self.points.to_le_bytes();
        [
            self.peer.device_type,
            n0,
            n1,
            self.peer.transmission_type,
            self.percent,
            a,
            b,
            c,
            d,
            e,
            f,
            g,
            h,
            i,
            j,
            self.falls,
        ]
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let &[
            device_type,
            n0,
            n1,
            transmission_type,
            percent,
            a,
            b,
            c,
            d,
            e,
            f,
            g,
            h,
            i,
            j,
            falls,
        ] = bytes
        else {
            return None;
        };
        (percent <= 100).then_some(Self {
            peer: Identity {
                device_type,
                device_number: u16::from_le_bytes([n0, n1]),
                transmission_type,
            },
            percent,
            seen_s: u32::from_le_bytes([a, b, c, d]),
            minutes: u32::from_le_bytes([e, f, g, h]),
            points: u16::from_le_bytes([i, j]),
            falls,
        })
    }

    fn minutes_left(&self) -> Option<u32> {
        let learnt =
            self.points >= MIN_POINTS && self.falls >= MIN_FALLS && self.minutes >= MIN_MINUTES;
        if !learnt || self.percent == 0 {
            return None;
        }
        let minutes = u64::from(self.percent) * u64::from(self.minutes) / u64::from(self.points);
        Some(minutes.min(u64::from(u32::MAX)) as u32)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Log {
    records: [Record; KEPT],
    len: u8,
}

impl Log {
    pub const EMPTY: Self = Self {
        records: [Record::EMPTY; KEPT],
        len: 0,
    };

    fn records(&self) -> &[Record] {
        &self.records[..usize::from(self.len)]
    }

    fn encode(&self, put: &mut dyn FnMut(&[u8])) {
        put(&MAGIC);
        put(&[VERSION, self.len]);
        for record in &self.records {
            put(&record.encode());
        }
    }

    fn decode(bytes: &[u8; FILE_BYTES]) -> Option<Self> {
        let (head, rest) = bytes.split_first_chunk::<HEAD_BYTES>()?;
        let &[_, _, _, _, VERSION, len] = head else {
            return None;
        };
        if head[..4] != MAGIC || usize::from(len) > KEPT {
            return None;
        }
        let mut records = [Record::EMPTY; KEPT];
        for (record, bytes) in records.iter_mut().zip(rest.as_chunks::<RECORD_BYTES>().0) {
            *record = Record::decode(bytes)?;
        }
        Some(Self { records, len })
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

/// The peer whose reports are being followed without a break.
#[derive(Clone, Copy, Debug)]
struct Active {
    peer: Identity,
    last_ms: u64,
    /// Lowest percent since the baseline a fall is measured from.
    low: u8,
    /// Time since the last whole minute.
    part_ms: u64,
}

/// The log as it grows. It takes reports only once the file was read, so
/// this start is told apart from the last one.
#[derive(Clone, Copy, Debug)]
pub struct Watch {
    log: Log,
    active: Option<Active>,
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
            active: None,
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

    pub fn observe(&mut self, peer: Identity, percent: u8, utc_s: Option<u32>, now_ms: u64) {
        if percent > 100 {
            return;
        }
        let seen_s = utc_s.unwrap_or(0);
        let Some(index) = self.index_of(peer) else {
            self.start_record(peer, percent, seen_s, now_ms);
            return;
        };
        let active = match self.active {
            Some(active)
                if active.peer == peer
                    && now_ms
                        .checked_sub(active.last_ms)
                        .is_some_and(|gap| gap <= MAX_GAP_MS) =>
            {
                active
            }
            _ => {
                self.rebaseline(index, peer, percent, seen_s, now_ms);
                return;
            }
        };
        self.continue_report(index, active, percent, seen_s, now_ms);
    }

    pub fn known(&self, peer: Identity) -> Option<Known> {
        let index = self.index_of(peer)?;
        let record = self.log.records[index];
        Some(Known {
            percent: record.percent,
            seen_s: record.seen_s,
            minutes_left: record.minutes_left(),
        })
    }

    /// Drop a groupset's record.
    pub fn forget(&mut self, peer: Identity) {
        let Some(index) = self.index_of(peer) else {
            return;
        };
        let len = usize::from(self.log.len);
        if index + 1 < len {
            self.log.records.copy_within(index + 1..len, index);
        }
        self.log.len -= 1;
        self.log.records[len - 1] = Record::EMPTY;
        if self.active.is_some_and(|active| active.peer == peer) {
            self.active = None;
        }
        self.dirty = true;
        self.changed = true;
    }

    fn index_of(&self, peer: Identity) -> Option<usize> {
        self.log
            .records()
            .iter()
            .position(|record| record.peer == peer)
    }

    fn start_record(&mut self, peer: Identity, percent: u8, seen_s: u32, now_ms: u64) {
        let index = if usize::from(self.log.len) < KEPT {
            let index = usize::from(self.log.len);
            self.log.len += 1;
            index
        } else {
            self.evict()
        };
        self.log.records[index] = Record {
            peer,
            percent,
            seen_s,
            minutes: 0,
            points: 0,
            falls: 0,
        };
        self.active = Some(Active {
            peer,
            last_ms: now_ms,
            low: percent,
            part_ms: 0,
        });
        self.dirty = true;
        self.changed = true;
    }

    /// The slot of the least recently seen groupset.
    fn evict(&self) -> usize {
        let mut oldest = 0;
        for index in 1..KEPT {
            if self.log.records[index].seen_s < self.log.records[oldest].seen_s {
                oldest = index;
            }
        }
        oldest
    }

    fn rebaseline(&mut self, index: usize, peer: Identity, percent: u8, seen_s: u32, now_ms: u64) {
        let record = &mut self.log.records[index];
        let moved = record.percent != percent || record.seen_s != seen_s;
        record.percent = percent;
        record.seen_s = seen_s;
        if moved {
            self.changed = true;
        }
        self.active = Some(Active {
            peer,
            last_ms: now_ms,
            low: percent,
            part_ms: 0,
        });
    }

    fn continue_report(
        &mut self,
        index: usize,
        mut active: Active,
        percent: u8,
        seen_s: u32,
        now_ms: u64,
    ) {
        let elapsed = now_ms - active.last_ms;
        active.last_ms = now_ms;
        active.part_ms += elapsed;
        let minutes = (active.part_ms / MINUTE_MS).min(u64::from(u32::MAX)) as u32;
        active.part_ms %= MINUTE_MS;

        let record = &mut self.log.records[index];
        if record.seen_s != seen_s {
            record.seen_s = seen_s;
            self.changed = true;
        }
        if minutes > 0 {
            record.minutes = record.minutes.saturating_add(minutes);
            self.changed = true;
        }
        if percent < active.low {
            let drop = active.low - percent;
            active.low = percent;
            record.percent = percent;
            self.changed = true;
            if drop <= MAX_JUMP {
                record.points = record.points.saturating_add(u16::from(drop));
                record.falls = record.falls.saturating_add(1);
                self.dirty = true;
                if record.points >= HALVE_POINTS {
                    halve(record);
                }
            }
        } else if percent - active.low >= CHARGE_RISE {
            active.low = percent;
            record.percent = percent;
            self.dirty = true;
            self.changed = true;
        } else if record.percent != percent {
            record.percent = percent;
            self.changed = true;
        }
        self.active = Some(active);
    }
}

fn halve(record: &mut Record) {
    record.minutes /= 2;
    record.points /= 2;
    record.falls = (record.falls / 2).max(MIN_FALLS);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    const UTC: u32 = 1_800_000_000;
    const TICK_MS: u64 = 15_000;

    fn peer(device_number: u16) -> Identity {
        Identity {
            device_type: 12,
            device_number,
            transmission_type: 1,
        }
    }

    /// Keeps reporting `percent` for `minutes`, at most 15 s apart.
    fn ride(watch: &mut Watch, peer: Identity, percent: u8, now: &mut u64, minutes: u64) {
        let end = *now + minutes * MINUTE_MS;
        while *now < end {
            *now += TICK_MS;
            watch.observe(peer, percent, Some(UTC), *now);
        }
    }

    /// Falls `points` points, one at a time, `minutes` of riding a point.
    fn descend(
        watch: &mut Watch,
        peer: Identity,
        percent: &mut u8,
        now: &mut u64,
        points: u8,
        minutes: u64,
    ) {
        for _ in 0..points {
            ride(watch, peer, *percent, now, minutes);
            *percent -= 1;
            watch.observe(peer, *percent, Some(UTC), *now);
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

    fn record(watch: &Watch, peer: Identity) -> Record {
        (watch.log.records().iter())
            .find(|record| record.peer == peer)
            .copied()
            .unwrap()
    }

    #[test]
    fn learning_over_several_restarts_gives_the_right_estimate() {
        let (mut watch, mut now) = (Watch::new(), 0);
        let p = peer(1);
        let mut percent = 90;
        watch.observe(p, percent, Some(UTC), now);
        descend(&mut watch, p, &mut percent, &mut now, 2, 20);

        let mut watch = restarted(&watch);
        now += 60_000;
        watch.observe(p, percent, Some(UTC), now);
        descend(&mut watch, p, &mut percent, &mut now, 2, 25);
        assert_eq!(watch.known(p).unwrap().minutes_left, None);

        let mut watch = restarted(&watch);
        now += 60_000;
        watch.observe(p, percent, Some(UTC), now);
        descend(&mut watch, p, &mut percent, &mut now, 2, 20);

        assert_eq!(percent, 84);
        assert_eq!(
            (record(&watch, p).minutes, record(&watch, p).points),
            (130, 6)
        );
        let known = watch.known(p).unwrap();
        assert_eq!(known.percent, 84);
        assert_eq!(known.seen_s, UTC);
        assert_eq!(known.minutes_left, Some(84 * 130 / 6));
    }

    #[test]
    fn nothing_is_estimated_before_every_threshold() {
        // Four points, enough minutes and falls.
        let (mut watch, mut now) = (Watch::new(), 0);
        let p = peer(1);
        let mut percent = 80;
        watch.observe(p, percent, Some(UTC), now);
        descend(&mut watch, p, &mut percent, &mut now, 4, 30);
        assert_eq!(watch.known(p).unwrap().minutes_left, None);
        descend(&mut watch, p, &mut percent, &mut now, 1, 0);
        assert_eq!(watch.known(p).unwrap().minutes_left, Some(75 * 120 / 5));

        // Two falls over five points and enough minutes.
        let (mut watch, mut now) = (Watch::new(), 0);
        let mut percent = 90;
        watch.observe(p, percent, Some(UTC), now);
        ride(&mut watch, p, percent, &mut now, 40);
        percent -= 3;
        watch.observe(p, percent, Some(UTC), now);
        ride(&mut watch, p, percent, &mut now, 40);
        percent -= 2;
        watch.observe(p, percent, Some(UTC), now);
        ride(&mut watch, p, percent, &mut now, 40);
        assert_eq!(watch.known(p).unwrap().minutes_left, None);
        percent -= 1;
        watch.observe(p, percent, Some(UTC), now);
        assert_eq!(watch.known(p).unwrap().minutes_left, Some(84 * 120 / 6));

        // Enough points and falls, too few minutes.
        let (mut watch, mut now) = (Watch::new(), 0);
        let mut percent = 70;
        watch.observe(p, percent, Some(UTC), now);
        descend(&mut watch, p, &mut percent, &mut now, 5, 10);
        assert_eq!(watch.known(p).unwrap().minutes_left, None);
        ride(&mut watch, p, percent, &mut now, 70);
        assert_eq!(watch.known(p).unwrap().minutes_left, Some(65 * 120 / 5));
    }

    #[test]
    fn what_was_lost_while_off_adds_nothing() {
        let (mut watch, mut now) = (Watch::new(), 0);
        let p = peer(1);
        watch.observe(p, 90, Some(UTC), now);
        now += 10 * MINUTE_MS;
        watch.observe(p, 75, Some(UTC), now);
        let rec = record(&watch, p);
        assert_eq!(
            (rec.percent, rec.minutes, rec.points, rec.falls),
            (75, 0, 0, 0)
        );

        let mut watch = restarted(&watch);
        now += 60_000;
        watch.observe(p, 70, Some(UTC), now);
        let rec = record(&watch, p);
        assert_eq!(
            (rec.percent, rec.minutes, rec.points, rec.falls),
            (70, 0, 0, 0)
        );
    }

    #[test]
    fn a_flickering_gauge_counts_one_fall() {
        let (mut watch, mut now) = (Watch::new(), 0);
        let p = peer(1);
        watch.observe(p, 80, Some(UTC), now);
        for percent in [79, 80, 79, 80, 79] {
            now += 1_000;
            watch.observe(p, percent, Some(UTC), now);
        }
        let rec = record(&watch, p);
        assert_eq!((rec.percent, rec.points, rec.falls), (79, 1, 1));
    }

    #[test]
    fn a_jump_rebases_and_counts_nothing() {
        let (mut watch, mut now) = (Watch::new(), 0);
        let p = peer(1);
        watch.observe(p, 90, Some(UTC), now);
        watch.saved();
        now += 1_000;
        watch.observe(p, 69, Some(UTC), now);
        let rec = record(&watch, p);
        assert_eq!((rec.percent, rec.points, rec.falls), (69, 0, 0));
        assert!(!watch.dirty());
        assert!(watch.changed());

        now += 1_000;
        watch.observe(p, 49, Some(UTC), now);
        let rec = record(&watch, p);
        assert_eq!((rec.percent, rec.points, rec.falls), (49, 20, 1));
        assert!(watch.dirty());
    }

    #[test]
    fn a_charge_keeps_the_learned_rate() {
        let (mut watch, mut now) = (Watch::new(), 0);
        let p = peer(1);
        let mut percent = 90;
        watch.observe(p, percent, Some(UTC), now);
        descend(&mut watch, p, &mut percent, &mut now, 10, 20);
        assert_eq!(watch.known(p).unwrap().minutes_left, Some(80 * 200 / 10));

        watch.saved();
        now += 1_000;
        watch.observe(p, 95, Some(UTC), now);
        let rec = record(&watch, p);
        assert_eq!(
            (rec.percent, rec.minutes, rec.points, rec.falls),
            (95, 200, 10, 10)
        );
        assert_eq!(watch.known(p).unwrap().minutes_left, Some(95 * 200 / 10));
        assert!(watch.dirty());

        percent = 95;
        descend(&mut watch, p, &mut percent, &mut now, 5, 20);
        let rec = record(&watch, p);
        assert_eq!((rec.minutes, rec.points), (300, 15));
        assert_eq!(watch.known(p).unwrap().minutes_left, Some(90 * 300 / 15));

        // A small rise only moves the shown percent.
        watch.saved();
        now += 1_000;
        watch.observe(p, 92, Some(UTC), now);
        let rec = record(&watch, p);
        assert_eq!((rec.percent, rec.points, rec.falls), (92, 15, 15));
        assert!(!watch.dirty());
    }

    #[test]
    fn two_groupsets_are_kept_apart() {
        let (mut watch, mut now) = (Watch::new(), 0);
        let (a, b) = (peer(1), peer(2));
        let mut percent_a = 90;
        watch.observe(a, percent_a, Some(UTC), now);
        descend(&mut watch, a, &mut percent_a, &mut now, 5, 24);
        assert_eq!(watch.known(a).unwrap().minutes_left, Some(85 * 120 / 5));

        let mut percent_b = 60;
        watch.observe(b, percent_b, Some(UTC), now);
        descend(&mut watch, b, &mut percent_b, &mut now, 5, 24);
        assert_eq!(watch.known(b).unwrap().minutes_left, Some(55 * 120 / 5));

        // Coming back only resets the level the next fall is measured from.
        watch.observe(a, percent_a, Some(UTC), now);
        let rec = record(&watch, a);
        assert_eq!((rec.minutes, rec.points, rec.falls), (120, 5, 5));
        descend(&mut watch, a, &mut percent_a, &mut now, 1, 24);
        assert_eq!(watch.known(a).unwrap().minutes_left, Some(84 * 144 / 6));

        let rec = record(&watch, b);
        assert_eq!(
            (rec.percent, rec.minutes, rec.points, rec.falls),
            (55, 120, 5, 5)
        );
        assert_eq!(watch.known(b).unwrap().minutes_left, Some(55 * 120 / 5));

        watch.forget(a);
        assert_eq!(watch.known(a), None);
        assert_eq!(watch.known(b).unwrap().minutes_left, Some(55 * 120 / 5));
        assert!(watch.dirty());
    }

    #[test]
    fn the_least_recently_seen_groupset_is_evicted() {
        let mut watch = Watch::new();
        let mut now = 0;
        for number in 1..=KEPT as u16 {
            now += 1_000;
            watch.observe(peer(number), 80, Some(UTC + u32::from(number)), now);
        }
        now += 1_000;
        watch.observe(peer(1), 80, Some(UTC + 10), now);
        now += 1_000;
        watch.observe(peer(5), 70, Some(UTC + 11), now);

        assert_eq!(watch.known(peer(2)), None);
        for number in [1, 3, 4, 5] {
            assert!(watch.known(peer(number)).is_some(), "peer {number}");
        }
        assert_eq!(watch.known(peer(5)).unwrap().percent, 70);
    }

    #[test]
    fn a_file_round_trips_and_a_newer_one_is_foreign() {
        let mut media = crate::testing::formatted();
        assert_eq!(load(&mut media), Ok(None));
        let (mut watch, mut now) = (Watch::new(), 0);
        let p = peer(1);
        let mut percent = 90;
        watch.observe(p, percent, Some(UTC), now);
        descend(&mut watch, p, &mut percent, &mut now, 5, 24);
        assert_eq!(save(&mut media, watch.log()), Ok(()));
        assert_eq!(load(&mut media), Ok(Some(*watch.log())));
        file::write(&mut media, &name(), |put| {
            put(&MAGIC);
            put(&[VERSION + 1, 0]);
        })
        .unwrap();
        assert_eq!(load(&mut media), Err(StoreError::Foreign));
        file::write(&mut media, &name(), |put| put(b"VSHB\x01")).unwrap();
        assert_eq!(load(&mut media), Err(StoreError::Damaged));
    }

    #[test]
    fn halving_keeps_the_estimate_stable() {
        let (mut watch, mut now) = (Watch::new(), 0);
        let p = peer(1);
        let mut percent = 100;
        watch.observe(p, percent, Some(UTC), now);
        descend(&mut watch, p, &mut percent, &mut now, 59, 20);
        assert_eq!(watch.known(p).unwrap().minutes_left, Some(41 * 1180 / 59));

        descend(&mut watch, p, &mut percent, &mut now, 1, 20);
        let rec = record(&watch, p);
        assert_eq!((rec.minutes, rec.points, rec.falls), (600, 30, 30));
        assert_eq!(watch.known(p).unwrap().minutes_left, Some(40 * 600 / 30));

        // Three big falls reach sixty points; the fall count stays at least three.
        let (mut watch, mut now) = (Watch::new(), 0);
        let mut percent = 100;
        watch.observe(p, percent, Some(UTC), now);
        for _ in 0..3 {
            ride(&mut watch, p, percent, &mut now, 80);
            percent -= 20;
            watch.observe(p, percent, Some(UTC), now);
        }
        let rec = record(&watch, p);
        assert_eq!((rec.minutes, rec.points, rec.falls), (120, 30, 3));
        assert_eq!(watch.known(p).unwrap().minutes_left, Some(40 * 120 / 30));
    }
}
