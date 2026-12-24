//! A course's height profile: the elevations a GPX route or track carried,
//! resampled along the course as kept, beside the course for the firmware
//! to forecast its climbs.
//!
//! While a course uploads, `Heights` follows it as a `Follow`. Every point
//! given advances the track distance in integer millimetres, and every
//! `ele` closes with a height in decimetres. Samples start `STEP_MM` (20 m)
//! apart; whenever the list fills, every other sample is kept and the step
//! doubles, so a route of any length fits `SAMPLES` samples. A height at a
//! point is written to every sample between the last known height and it by
//! linear interpolation, or to unknown when the two are more than 500 m
//! apart or nothing was known before.
//!
//! `finish` resamples in place from distances along the full track to
//! distances along the course as kept, proportionally between kept points
//! either side, and puts the last sample exactly at the course's end. The
//! course is never longer than the track, so the read sample is always at
//! or ahead of the one being written.
//!
//! Persisted, little-endian:
//!
//! | Bytes | Field |
//! | --- | --- |
//! | 0..4 | magic `VHGT` |
//! | 4 | version, 1 |
//! | 5 | header length, 24 |
//! | 6 | sample length, 2 |
//! | 7 | zero |
//! | 8..12 | the course's key (`course::key`) |
//! | 12..16 | step between samples in millimetres |
//! | 16..20 | course length in millimetres |
//! | 20..22 | samples `n`, up to `SAMPLES` |
//! | 22..24 | zero |
//! | 24.. | `n` samples of 2 bytes: decimetres above -500 m, `u16::MAX` unknown |
//! | 24+2n.. | CRC32 of every byte before it |
//!
//! A sample of 0 is -500.0 m and 65534 is 6053.4 m; heights outside are
//! unknown. A file of another version or shape reads as one that does not
//! decode, leaving the profile empty.
use super::{Course, Follow, POINTS, Point, key};
use crate::kept::climbs::{self, Climb};
use crate::ride::climb::{self, Event, STEP_MM};
use crate::ride::geo::{east_per_e7, metres, mm};
use device_api::bulk::SECTOR_SIZE;
use firmware_services::checksum::Crc32;
use firmware_services::le::{get_u16, get_u32, put_u16, put_u32};
use libm::{roundf, sqrtf};

/// Samples a profile keeps.
pub const SAMPLES: usize = 4096;
/// Decimetres added to a height to store it: -500.0 m reads 0.
const OFFSET_DM: i32 = 5_000;
/// The stored value for an unknown height.
const UNKNOWN: u16 = u16::MAX;
/// A gap over this leaves the samples between unknown.
const MAX_GAP_MM: u32 = 500_000;

const MAGIC: &[u8; 4] = b"VHGT";
const VERSION: u8 = 1;
const HEADER: usize = 24;
const SAMPLE: usize = 2;
/// The longest file this version writes.
pub const MAX_FILE: usize = HEADER + SAMPLES * SAMPLE + 4;

const STEP_MM32: u32 = STEP_MM as u32;

/// A course's height profile, empty when all zero bytes or before a course
/// finishes. Heights are decimetres above sea level; `u16::MAX` is unknown.
#[repr(C)]
pub struct Heights {
    samples: [u16; SAMPLES],
    /// During an upload, the samples written so far; after `finish` (and
    /// once decoded), the samples in the profile.
    len: u32,
    step_mm: u32,
    length_mm: u32,
    key: u32,
    /// The upload's frame and distance along its track.
    started: bool,
    last: Point,
    scale: f32,
    track_mm: u32,
    /// The last point with a known height, along the track.
    have_height: bool,
    last_height_mm: u32,
    last_height_dm: i32,
    /// Distance along the full track of each kept point.
    kept_mm: [u32; POINTS],
}

#[cfg(not(target_os = "none"))]
impl firmware_services::why::State for Heights {
    fn fields(&self, out: &mut firmware_services::why::Fields<'_>) {
        out.field("len", &self.len);
        out.field("step", &self.step_mm);
        out.field("key", &self.key);
    }
}

impl Default for Heights {
    fn default() -> Self {
        Self::new()
    }
}

impl Heights {
    /// An empty profile, for a host that builds one in place.
    pub const fn new() -> Self {
        Self {
            samples: [0; SAMPLES],
            len: 0,
            step_mm: STEP_MM32,
            length_mm: 0,
            key: 0,
            started: false,
            last: Point {
                lat_e7: 0,
                lon_e7: 0,
            },
            scale: 0.0,
            track_mm: 0,
            have_height: false,
            last_height_mm: 0,
            last_height_dm: 0,
            kept_mm: [0; POINTS],
        }
    }

    /// Empty the profile.
    pub fn clear(&mut self) {
        self.len = 0;
        self.step_mm = STEP_MM32;
        self.length_mm = 0;
        self.key = 0;
        self.started = false;
        self.have_height = false;
        self.track_mm = 0;
    }

    /// No profile samples.
    pub fn is_empty(&self) -> bool {
        self.len < 2
    }

    /// The course length the profile is measured along, in millimetres.
    pub fn length_mm(&self) -> u32 {
        self.length_mm
    }

    /// The course key the profile belongs to.
    pub fn key(&self) -> u32 {
        self.key
    }

    /// The step between samples, in millimetres.
    fn step(&self) -> u32 {
        match self.step_mm {
            0 => STEP_MM32,
            step => step,
        }
    }

    fn write_sample(&mut self, value: u16) {
        if self.len as usize >= SAMPLES {
            self.halve();
        }
        self.samples[self.len as usize] = value;
        self.len += 1;
    }

    /// Keep every other sample and double the step.
    fn halve(&mut self) {
        let len = self.len as usize;
        let kept = len.div_ceil(2);
        for k in 0..kept {
            self.samples[k] = self.samples[k * 2];
        }
        self.len = kept as u32;
        self.step_mm = self.step_mm.saturating_mul(2);
    }

    fn height_point(&mut self, dm: i32) {
        if !self.started {
            return;
        }
        let Some(value) = encode_height(dm) else {
            return;
        };
        let d = u64::from(self.track_mm);
        let step = u64::from(self.step());
        if self.have_height && d < u64::from(self.last_height_mm) {
            return;
        }
        if self.have_height && d == u64::from(self.last_height_mm) {
            self.last_height_dm = dm;
            let pos = d;
            if pos % step == 0 {
                let index = (pos / step) as usize;
                if index < self.len as usize {
                    self.samples[index] = value;
                }
            }
            return;
        }
        let previous = self
            .have_height
            .then_some((u64::from(self.last_height_mm), self.last_height_dm));
        let interpolate = previous.is_some_and(|(at, _)| d - at <= u64::from(MAX_GAP_MM));
        loop {
            let step = u64::from(self.step());
            let pos = u64::from(self.len) * step;
            if pos > d {
                break;
            }
            let sample = match previous {
                Some((at, dm_prev)) if interpolate && d > at => {
                    let span = d - at;
                    let into = pos.saturating_sub(at);
                    let rise = i64::from(dm - dm_prev) * into as i64;
                    let value = dm_prev + (rise / span as i64) as i32;
                    encode_height(value).unwrap_or(UNKNOWN)
                }
                _ => match pos == d {
                    true => value,
                    false => UNKNOWN,
                },
            };
            self.write_sample(sample);
        }
        self.have_height = true;
        self.last_height_mm = d as u32;
        self.last_height_dm = dm;
    }

    /// The height at `along_mm` along the course, in decimetres above sea
    /// level, interpolated between samples; `None` if unknown, empty or past
    /// the end.
    pub fn dm(&self, along_mm: u64) -> Option<i32> {
        if self.is_empty() || self.length_mm == 0 {
            return None;
        }
        let length = u64::from(self.length_mm);
        if along_mm > length {
            return None;
        }
        let last = self.len as usize - 1;
        if along_mm == length {
            return decode_height(self.samples[last]);
        }
        let step = u64::from(self.step());
        let q = (along_mm / step) as usize;
        if q >= last {
            return None;
        }
        let pos_q = q as u64 * step;
        if along_mm == pos_q {
            return decode_height(self.samples[q]);
        }
        let (next, pos_next) = if q + 1 == last {
            (last, length)
        } else {
            (q + 1, (q + 1) as u64 * step)
        };
        let from = decode_height(self.samples[q])?;
        let to = decode_height(self.samples[next])?;
        let span = pos_next - pos_q;
        let into = along_mm - pos_q;
        Some(from + ((i64::from(to - from) * into as i64 / span as i64) as i32))
    }

    /// Resample the track profile onto `course` as kept, in place; false and
    /// empty when fewer than two samples are known.
    pub fn finish(&mut self, course: &Course) -> bool {
        let points = course.points();
        if points.len() < 2 || !self.have_height || self.len == 0 {
            self.clear();
            return false;
        }
        let scale = east_per_e7(points[0].lat_e7);
        let segment = |a: Point, b: Point| -> f32 {
            let (east, north) = metres(a.into(), b.into(), scale);
            sqrtf(east * east + north * north)
        };
        let mut total_m = 0.0f32;
        for pair in points.windows(2) {
            total_m += segment(pair[0], pair[1]);
        }
        let length_mm = mm(total_m);
        if length_mm == 0 {
            self.clear();
            return false;
        }
        let mut step = self.step();
        while expected_count(length_mm, step) > SAMPLES as u32 {
            let before = self.step_mm;
            self.halve();
            if self.step_mm == before || self.len == 0 {
                self.clear();
                return false;
            }
            step = self.step_mm;
        }
        let count = expected_count(length_mm, step) as usize;
        if !(2..=SAMPLES).contains(&count) {
            self.clear();
            return false;
        }
        let grid_len = self.len as usize;
        if grid_len == 0 {
            self.clear();
            return false;
        }
        let grid_step = step;
        let last_grid = self.samples[grid_len - 1];
        let last_pos = u64::from(self.last_height_mm);
        let last_value = encode_height(self.last_height_dm).unwrap_or(UNKNOWN);
        let kept_mm = &self.kept_mm[..points.len()];
        let endpoint = track_value(
            &self.samples[..grid_len],
            grid_step,
            grid_len,
            last_grid,
            last_pos,
            last_value,
            u64::from(kept_mm[points.len() - 1]),
        );
        let mut known = usize::from(endpoint != UNKNOWN);
        let mut seg_k = 0usize;
        let mut along_m = 0.0f32;
        let mut seg_m = segment(points[0], points[1]);
        for out in 0..count {
            let value = if out + 1 == count {
                endpoint
            } else {
                let x = out as u64 * u64::from(step);
                let target = x as f32 / 1000.0;
                while seg_k + 2 < points.len() && along_m + seg_m <= target {
                    along_m += seg_m;
                    seg_k += 1;
                    seg_m = segment(points[seg_k], points[seg_k + 1]);
                }
                let t = match seg_m > 0.0 {
                    true => ((target - along_m) / seg_m).clamp(0.0, 1.0),
                    false => 0.0,
                };
                let from = u64::from(kept_mm[seg_k]);
                let to = u64::from(kept_mm[seg_k + 1]);
                let track = from as f64 + f64::from(t) * (to.saturating_sub(from)) as f64;
                let track = (track as u64).max(x);
                track_value(
                    &self.samples[..grid_len],
                    grid_step,
                    grid_len,
                    last_grid,
                    last_pos,
                    last_value,
                    track,
                )
            };
            known += usize::from(value != UNKNOWN);
            self.samples[out] = value;
        }
        if known < 2 {
            self.clear();
            return false;
        }
        self.len = count as u32;
        self.step_mm = step;
        self.length_mm = length_mm;
        self.key = key(course);
        self.started = false;
        self.have_height = false;
        self.track_mm = 0;
        true
    }

    /// The climbs of the whole profile, at most eight with the most gain, in
    /// route order.
    pub fn climbs(&self, course: &Course) -> climbs::Climbs {
        let mut out = climbs::Climbs::new();
        if self.is_empty() || self.length_mm == 0 {
            return out;
        }
        let length = u64::from(self.length_mm);
        let mut detector = climb::Climbs::default();
        let mut best = [climb::Summary::default(); climbs::CAPACITY];
        let mut found = 0usize;
        let mut consider = |summary: climb::Summary| {
            if found < climbs::CAPACITY {
                best[found] = summary;
                found += 1;
                return;
            }
            let mut least = 0usize;
            for index in 1..found {
                if best[index].gain_dm < best[least].gain_dm {
                    least = index;
                }
            }
            if summary.gain_dm > best[least].gain_dm {
                best[least] = summary;
            }
        };
        let mut distance = 0u64;
        let mut previous = 0u64;
        loop {
            let delta = distance - previous;
            let altitude = self.dm(distance);
            if let Some(Event::Finished(summary)) = detector.add(0, delta, altitude) {
                consider(summary);
            }
            previous = distance;
            if distance == length {
                break;
            }
            let next = distance.saturating_add(STEP_MM).min(length);
            if next == distance {
                break;
            }
            distance = next;
        }
        if let Some(open) = detector.climbing() {
            consider(open);
        }
        // Order the chosen climbs along the route.
        for i in 1..found {
            let mut j = i;
            while j > 0 && best[j - 1].start_mm > best[j].start_mm {
                best.swap(j - 1, j);
                j -= 1;
            }
        }
        for (index, summary) in best[..found].iter().enumerate() {
            let foot = course_point(course, summary.start_mm);
            let mut name = heapless::String::<16>::new();
            use core::fmt::Write;
            let _ = write!(name, "CLIMB {}", index + 1);
            // climb::Category is ordered as kept::climbs numbers them:
            // 0 uncategorised, 1 Cat 4, 2 Cat 3, 3 Cat 2, 4 Cat 1, 5 HC.
            let category = summary.category() as u8;
            let length_m = (summary.length_mm / 1000).min(u64::from(u16::MAX)) as u16;
            let gain_m = (u64::from(summary.gain_dm) / 10).min(u64::from(u16::MAX)) as u16;
            if let Some(climb) =
                Climb::new(&name, foot.lat_e7, foot.lon_e7, length_m, gain_m, category)
            {
                out.add(climb);
            }
        }
        out
    }
}

impl Follow for Heights {
    fn start(&mut self) {
        self.clear();
    }

    fn given(&mut self, point: Point) {
        if !self.started {
            self.started = true;
            self.last = point;
            self.scale = east_per_e7(point.lat_e7);
            self.track_mm = 0;
            return;
        }
        let (east, north) = metres(self.last.into(), point.into(), self.scale);
        self.last = point;
        let step = sqrtf(east * east + north * north);
        let add = roundf(step * 1000.0) as u32;
        self.track_mm = self.track_mm.saturating_add(add);
    }

    fn height(&mut self, dm: i32) {
        self.height_point(dm);
    }

    fn kept(&mut self, index: usize) {
        if let Some(slot) = self.kept_mm.get_mut(index) {
            *slot = self.track_mm;
        }
    }

    fn moved(&mut self, to: usize, from: usize) {
        if to < POINTS && from < POINTS {
            self.kept_mm[to] = self.kept_mm[from];
        }
    }
}

/// Every byte of `heights`'s file, in order, in a few pieces.
pub fn encode(heights: &Heights, put: impl FnMut(&[u8])) {
    encode_keyed(heights.key, heights, put);
}

/// As `encode`, naming the course `key` the profile belongs to.
pub(crate) fn encode_keyed(key: u32, heights: &Heights, mut put: impl FnMut(&[u8])) {
    let count = match heights.is_empty() || heights.length_mm == 0 {
        true => 0,
        false => heights.len as usize,
    };
    let step = heights.step();
    let length_mm = match count {
        0 => 0,
        _ => heights.length_mm,
    };
    let mut crc = Crc32::new();
    let mut header = [0u8; HEADER];
    header[..4].copy_from_slice(MAGIC);
    header[4] = VERSION;
    header[5] = HEADER as u8;
    header[6] = SAMPLE as u8;
    put_u32(&mut header, 8, key);
    put_u32(&mut header, 12, step);
    put_u32(&mut header, 16, length_mm);
    put_u16(&mut header, 20, count as u16);
    crc = crc.update(&header);
    put(&header);
    let mut chunk = [0u8; 128];
    let mut at = 0usize;
    for &value in &heights.samples[..count] {
        put_u16(&mut chunk, at, value);
        at += SAMPLE;
        if at == chunk.len() {
            crc = crc.update(&chunk);
            put(&chunk);
            at = 0;
        }
    }
    if at > 0 {
        crc = crc.update(&chunk[..at]);
        put(&chunk[..at]);
    }
    let sum = crc.finish();
    put(&sum.to_le_bytes());
}

/// Read a file of `length` bytes into `heights` through `read`, which fills
/// a buffer from an offset. A file that does not decode reads as `None`,
/// and `heights` is empty.
pub fn decode<E>(
    length: u32,
    mut read: impl FnMut(u32, &mut [u8]) -> Result<(), E>,
    heights: &mut Heights,
) -> Result<Option<()>, E> {
    heights.clear();
    if (length as usize) < HEADER + 4 {
        return Ok(None);
    }
    let mut head = [0u8; HEADER];
    read(0, &mut head)?;
    let count = usize::from(get_u16(&head, 20));
    let step = get_u32(&head, 12);
    let length_mm = get_u32(&head, 16);
    let factor = step / STEP_MM32;
    if &head[..4] != MAGIC
        || head[4] != VERSION
        || usize::from(head[5]) != HEADER
        || usize::from(head[6]) != SAMPLE
        || head[7] != 0
        || head[22] != 0
        || head[23] != 0
        || !step.is_multiple_of(STEP_MM32)
        || !factor.is_power_of_two()
        || !(2..=SAMPLES).contains(&count)
        || HEADER + count * SAMPLE + 4 != length as usize
        || count != expected_count(length_mm, step) as usize
    {
        return Ok(None);
    }
    let mut crc = Crc32::new().update(&head);
    let mut chunk = [0u8; SECTOR_SIZE];
    let per = SECTOR_SIZE / SAMPLE;
    let mut index = 0usize;
    while index < count {
        let n = per.min(count - index);
        let bytes = &mut chunk[..n * SAMPLE];
        read((HEADER + index * SAMPLE) as u32, bytes)?;
        crc = crc.update(bytes);
        for (k, pair) in bytes.as_chunks::<SAMPLE>().0.iter().enumerate() {
            heights.samples[index + k] = get_u16(pair, 0);
        }
        index += n;
    }
    let mut sum = [0u8; 4];
    read(length - 4, &mut sum)?;
    if crc.finish().to_le_bytes() != sum {
        heights.clear();
        return Ok(None);
    }
    heights.len = count as u32;
    heights.step_mm = step;
    heights.length_mm = length_mm;
    heights.key = get_u32(&head, 8);
    heights.started = false;
    heights.have_height = false;
    heights.track_mm = 0;
    Ok(Some(()))
}

fn encode_height(dm: i32) -> Option<u16> {
    let value = i64::from(dm) + i64::from(OFFSET_DM);
    (0..i64::from(UNKNOWN))
        .contains(&value)
        .then_some(value as u16)
}

fn decode_height(value: u16) -> Option<i32> {
    (value != UNKNOWN).then(|| i32::from(value) - OFFSET_DM)
}

fn expected_count(length_mm: u32, step_mm: u32) -> u32 {
    if length_mm == 0 {
        return 0;
    }
    let step = u64::from(step_mm.max(1));
    let steps = u64::from(length_mm).div_ceil(step);
    steps.saturating_add(1).min(u64::from(u32::MAX)) as u32
}

fn lerp_u16(a: u16, b: u16, into: u64, span: u64) -> u16 {
    if span == 0 {
        return a;
    }
    if a == UNKNOWN || b == UNKNOWN {
        return UNKNOWN;
    }
    let (a, b) = (i64::from(a), i64::from(b));
    let value = a + (b - a) * into as i64 / span as i64;
    value.clamp(0, i64::from(UNKNOWN) - 1) as u16
}

fn track_value(
    samples: &[u16],
    step: u32,
    grid_len: usize,
    last_grid: u16,
    last_height_mm: u64,
    last_value: u16,
    at: u64,
) -> u16 {
    if grid_len == 0 {
        return UNKNOWN;
    }
    let grid_step = u64::from(step.max(1));
    let grid_last = (grid_len as u64 - 1) * grid_step;
    if at <= grid_last {
        let q = (at / grid_step) as usize;
        if q >= grid_len - 1 {
            return match at == grid_last {
                true => last_grid,
                false => UNKNOWN,
            };
        }
        let rem = at % grid_step;
        if rem == 0 {
            return samples[q];
        }
        return lerp_u16(samples[q], samples[q + 1], rem, grid_step);
    }
    if at > last_height_mm {
        return UNKNOWN;
    }
    if at == last_height_mm {
        return last_value;
    }
    let span = last_height_mm - grid_last;
    let into = at - grid_last;
    lerp_u16(last_grid, last_value, into, span)
}

/// The course's position at `along_mm` along it, linearly between the
/// points either side.
fn course_point(course: &Course, along_mm: u64) -> Point {
    let points = course.points();
    let Some(&first) = points.first() else {
        return Point::default();
    };
    if points.len() < 2 {
        return first;
    }
    let scale = east_per_e7(first.lat_e7);
    let target = along_mm as f32 / 1000.0;
    let mut along = 0.0f32;
    let mut previous = first;
    for &next in &points[1..] {
        let (east, north) = metres(previous.into(), next.into(), scale);
        let segment = sqrtf(east * east + north * north);
        if target <= along + segment && segment > 0.0 {
            let t = ((target - along) / segment).clamp(0.0, 1.0);
            let lat = i64::from(previous.lat_e7)
                + roundf((i64::from(next.lat_e7) - i64::from(previous.lat_e7)) as f32 * t) as i64;
            let lon = i64::from(previous.lon_e7)
                + roundf((i64::from(next.lon_e7) - i64::from(previous.lon_e7)) as f32 * t) as i64;
            return Point::new(lat as i32, lon as i32).unwrap_or(previous);
        }
        along += segment;
        previous = next;
    }
    previous
}

#[cfg(test)]
pub(crate) mod tests;
