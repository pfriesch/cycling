//! The segments the rider races, each in a file of its own on FILES, in the
//! bytes the phone sends it in:
//!
//! | Bytes | Field |
//! | --- | --- |
//! | 0..4 | magic `VSEG` |
//! | 4 | version, 1 |
//! | 5 | flags: 1, the points hold the best ride's splits; other bits zero |
//! | 6 | points `n`, 2 to 128 |
//! | 7 | name length, 1 to 32 |
//! | 8..40 | the name in UTF-8, zero padded |
//! | 40..48 | Strava's segment id |
//! | 48..56 | the first point: latitude, then longitude, in 1e-6 degrees (i32 each) |
//! | 56..60 | the rider's best time in seconds, 0 for none |
//! | 60..64 | zero |
//! | 64.. | `n` points of 8 bytes |
//! | 64+8n.. | CRC32 of every byte before it |
//!
//! A point is how far it is from the one before in latitude and longitude,
//! in 1e-6 degrees (i16 each, zero for the first), its altitude in decimetres
//! (i16) and the seconds into the best ride as it passed (u16). Little-endian.
//! The name is kept as the device shows it, folded as a course's is.
//!
//! The files are `segment-00.dat` to `segment-11.dat` with no gap between:
//! a removed segment gives its place to the last one. A file that does not
//! decode ends the list, and the next segment added replaces it.
use super::StoreError;
use super::file;
use crate::ride::another_version;
use crate::ride::geo::{Frame, distance};
use crate::ride::segment::{POINTS, Point, SEGMENTS, Segment, Segments};
use device_api::bulk::{ReadWrite, SECTOR_SIZE};
use firmware_services::checksum::{Crc32, crc32};
use firmware_services::files;
use firmware_services::le::{get_u16, get_u32, put_u16, put_u32};

const MAGIC: &[u8; 4] = b"VSEG";
pub const VERSION: u8 = 1;
const HEAD: usize = 64;
const POINT: usize = 8;
const SPLITS: u8 = 1;
/// Bytes the record has for the name.
const NAME: usize = 32;
/// The longest record.
pub const MAX_BYTES: usize = HEAD + POINTS * POINT + 4;
/// A segment shorter than this cannot be told from standing still.
const SHORTEST_MM: u32 = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Another version of the record.
    Version,
    /// Not a record, or cut short or damaged.
    Damaged,
    /// A record of a segment that cannot be ridden.
    Invalid,
    Full,
    Store(StoreError),
}

fn decode(bytes: &[u8], out: &mut Segment) -> Result<(), Refusal> {
    if bytes.len() < HEAD || &bytes[..4] != MAGIC {
        return Err(Refusal::Damaged);
    }
    if bytes[4] != VERSION {
        return Err(Refusal::Version);
    }
    let count = usize::from(bytes[6]);
    let end = HEAD + count * POINT;
    if bytes.len() != end + 4 || crc32(&bytes[..end]) != get_u32(bytes, end) {
        return Err(Refusal::Damaged);
    }
    let name_len = usize::from(bytes[7]);
    let named =
        (1..=NAME).contains(&name_len) && core::str::from_utf8(&bytes[8..8 + name_len]).is_ok();
    if !named || !(2..=POINTS).contains(&count) || bytes[5] & !SPLITS != 0 {
        return Err(Refusal::Invalid);
    }
    *out = Segment::BLANK;
    out.set_name(&bytes[8..8 + name_len]);
    out.len = count as u8;
    out.id = u64::from(get_u32(bytes, 40)) | u64::from(get_u32(bytes, 44)) << 32;
    out.best_s = get_u32(bytes, 56);
    out.splits = bytes[5] & SPLITS != 0;
    let mut lat = i64::from(get_u32(bytes, 48) as i32);
    let mut lon = i64::from(get_u32(bytes, 52) as i32);
    let mut along = 0.0f64;
    let mut before: Option<Point> = None;
    for (raw, point) in bytes[HEAD..end]
        .as_chunks::<POINT>()
        .0
        .iter()
        .zip(&mut out.points)
    {
        lat += i64::from(get_u16(raw, 0) as i16);
        lon += i64::from(get_u16(raw, 2) as i16);
        if lat.abs() > 90_000_000 || lon.abs() > 180_000_000 {
            return Err(Refusal::Invalid);
        }
        *point = Point {
            lat_e7: lat as i32 * 10,
            lon_e7: lon as i32 * 10,
            along_mm: 0,
            altitude_dm: get_u16(raw, 4) as i16,
            best_s: get_u16(raw, 6),
        };
        if let Some(before) = before {
            let frame = Frame::at((before.lat_e7, before.lon_e7));
            let here = frame.place(point.lat_e7, point.lon_e7);
            along += f64::from(distance((0.0, 0.0), here)) * 1000.0;
            if out.splits && point.best_s < before.best_s {
                return Err(Refusal::Invalid);
            }
        }
        point.along_mm = along as u32;
        before = Some(*point);
    }
    if out.splits && out.points[0].best_s != 0 {
        return Err(Refusal::Invalid);
    }
    let last = before.map_or(0, |point| point.best_s);
    let timed = !out.splits || (out.best_s > 0 && u32::from(last) <= out.best_s);
    if out.id == 0 || out.length_mm() < SHORTEST_MM || !timed {
        return Err(Refusal::Invalid);
    }
    Ok(())
}

/// The record of `segment`, in pieces, so it needs little stack.
fn encode(segment: &Segment, put: &mut dyn FnMut(&[u8])) {
    let points = segment.points();
    let mut crc = Crc32::new();
    let mut put_summed = |bytes: &[u8]| {
        crc = crc.update(bytes);
        put(bytes);
    };
    let mut head = [0; HEAD];
    head[..4].copy_from_slice(MAGIC);
    head[4] = VERSION;
    head[5] = if segment.splits { SPLITS } else { 0 };
    head[6] = segment.len;
    head[7] = segment.name_len;
    head[8..8 + segment.name.len()].copy_from_slice(&segment.name);
    put_u32(&mut head, 40, segment.id as u32);
    put_u32(&mut head, 44, (segment.id >> 32) as u32);
    put_u32(&mut head, 56, segment.best_s);
    if let Some(first) = points.first() {
        put_u32(&mut head, 48, (first.lat_e7 / 10) as u32);
        put_u32(&mut head, 52, (first.lon_e7 / 10) as u32);
    }
    put_summed(&head);
    let mut before = points.first();
    for point in points {
        let mut raw = [0; POINT];
        if let Some(before) = before {
            put_u16(&mut raw, 0, ((point.lat_e7 - before.lat_e7) / 10) as u16);
            put_u16(&mut raw, 2, ((point.lon_e7 - before.lon_e7) / 10) as u16);
        }
        put_u16(&mut raw, 4, point.altitude_dm as u16);
        put_u16(&mut raw, 6, point.best_s);
        put_summed(&raw);
        before = Some(point);
    }
    put(&crc.finish().to_le_bytes());
}

fn name(index: usize) -> files::Name {
    let digit = |n: usize| b'0' + (n % 10) as u8;
    let mut name = *b"segment-00.dat";
    name[8] = digit(index / 10);
    name[9] = digit(index);
    core::str::from_utf8(&name)
        .ok()
        .and_then(|name| files::Name::new(name).ok())
        .expect("a valid file name")
}

fn write(media: &mut impl ReadWrite, index: usize, segment: &Segment) -> Result<(), StoreError> {
    file::write(media, &name(index), |put| encode(segment, put))
}

fn delete(media: &mut impl ReadWrite, index: usize) -> Result<(), StoreError> {
    let mut sector = [0; SECTOR_SIZE];
    let mut store = file::open(media, &mut sector)?;
    match files::delete(&mut store, &name(index), &mut sector) {
        Ok(()) | Err(files::Error::NotFound) => Ok(()),
        Err(error) => Err(file::error(error)),
    }
}

/// Read the segment kept at place `index`, the next one after those already
/// read; whether there may be more.
pub fn load_next(media: &mut impl ReadWrite, segments: &mut Segments) -> Result<bool, StoreError> {
    let index = usize::from(segments.read);
    if index >= SEGMENTS {
        return Ok(false);
    }
    if let Some(length) = file::read(media, &name(index), &mut segments.bytes)? {
        let head = &segments.bytes[..length.min(MAX_BYTES)];
        if another_version(head, MAGIC, VERSION) {
            return Err(StoreError::Foreign);
        }
        let whole = segments.bytes.get(..length).unwrap_or(&[]);
        // The list ends at a missing or damaged one; the places after it are
        // read only for another version's.
        if index == usize::from(segments.len) && decode(whole, &mut segments.items[index]).is_ok() {
            segments.len += 1;
        }
    }
    segments.read += 1;
    Ok(usize::from(segments.read) < SEGMENTS)
}

/// Keep the segment `bytes` hold, in place of the one with its id.
pub fn put(
    media: &mut impl ReadWrite,
    segments: &mut Segments,
    bytes: &[u8],
) -> Result<(), Refusal> {
    decode(bytes, &mut segments.spare)?;
    let index = segments
        .position(segments.spare.id)
        .unwrap_or(usize::from(segments.len));
    if index >= SEGMENTS {
        return Err(Refusal::Full);
    }
    write(media, index, &segments.spare).map_err(Refusal::Store)?;
    segments.items[index] = segments.spare;
    segments.len = segments.len.max(index as u8 + 1);
    Ok(())
}

/// Remove the segment `id`; false when it is not kept.
pub fn remove(
    media: &mut impl ReadWrite,
    segments: &mut Segments,
    id: u64,
) -> Result<bool, StoreError> {
    let Some(index) = segments.position(id) else {
        return Ok(false);
    };
    let last = usize::from(segments.len) - 1;
    if index != last {
        write(media, index, &segments.items[last])?;
        segments.items[index] = segments.items[last];
    }
    delete(media, last)?;
    segments.len = last as u8;
    Ok(true)
}

/// Remove every segment, the last first, so a cut leaves a shorter list; also
/// those a damaged file kept from the list.
pub fn clear(media: &mut impl ReadWrite, segments: &mut Segments) -> Result<(), StoreError> {
    for index in (0..SEGMENTS).rev() {
        delete(media, index)?;
        segments.len = segments.len.min(index as u8);
    }
    Ok(())
}

#[cfg(any(test, feature = "testing"))]
pub mod testing {
    //! The record as the phone builds it, for tests.
    use super::*;
    use std::{vec, vec::Vec};

    /// The segments of `records`, as read from FILES.
    pub fn list(records: &[Vec<u8>]) -> std::boxed::Box<Segments> {
        let mut segments = std::boxed::Box::new(Segments::new());
        for (record, segment) in records.iter().zip(&mut segments.items) {
            decode(record, segment).expect("a segment's record");
        }
        segments.len = records.len() as u8;
        segments
    }

    /// A point as tests give it: 1e-6 degrees, decimetres, and seconds.
    pub type Given = ((i32, i32), i16, u16);

    pub fn record(id: u64, name: &str, best_s: u32, splits: bool, points: &[Given]) -> Vec<u8> {
        let mut bytes = vec![0; HEAD];
        bytes[..4].copy_from_slice(MAGIC);
        bytes[4] = VERSION;
        bytes[5] = u8::from(splits);
        bytes[6] = points.len() as u8;
        bytes[7] = name.len() as u8;
        bytes[8..8 + name.len()].copy_from_slice(name.as_bytes());
        bytes[40..48].copy_from_slice(&id.to_le_bytes());
        bytes[48..52].copy_from_slice(&points[0].0.0.to_le_bytes());
        bytes[52..56].copy_from_slice(&points[0].0.1.to_le_bytes());
        bytes[56..60].copy_from_slice(&best_s.to_le_bytes());
        let mut before = points[0].0;
        for &((lat, lon), altitude, s) in points {
            for value in [(lat - before.0) as u16, (lon - before.1) as u16] {
                bytes.extend(value.to_le_bytes());
            }
            bytes.extend(altitude.to_le_bytes());
            bytes.extend(s.to_le_bytes());
            before = (lat, lon);
        }
        let crc = crc32(&bytes);
        bytes.extend(crc.to_le_bytes());
        bytes
    }
}

#[cfg(test)]
mod tests;
