//! A container of several area packs in the TERRAIN volume.
//!
//! The container keeps the packs back to back and names their bounds, so the
//! device can use the one holding the rider's fix (nearest when outside all).
//! Layout (all little-endian):
//!
//! - 512-byte header: magic `VANA-AREAS\0\0\0\0\0\0`, version 1 u8, reserved
//!   u8, area count u16, entries offset u32, total bytes u32, directory CRC32
//!   u32, header CRC32 at byte 508;
//! - `count` 64-byte entries: name 32 bytes, offset u32, length u32, pack
//!   CRC32 u32, south/west/north/east i32 micro-degrees, reserved u32;
//! - the area packs, each sector aligned.
//!
//! Each embedded pack is an ordinary terrain pack (version 3 or 4) at its
//! entry's offset; the reader adds that offset to every read.

use crate::pack::{Error, u16_at, u32_at};
use crate::tile::crc32;

pub const MAGIC: &[u8; 16] = b"VANA-AREAS\0\0\0\0\0\0";
pub const VERSION: u8 = 1;
pub const HEADER_BYTES: usize = 512;
pub const ENTRY_BYTES: usize = 64;
pub const MAX_AREAS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub count: u16,
    pub entries: u32,
    pub total: u32,
    pub directory_crc: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaEntry {
    pub name: [u8; 32],
    pub offset: u32,
    pub length: u32,
    pub crc: u32,
    pub south: i32,
    pub west: i32,
    pub north: i32,
    pub east: i32,
}

impl AreaEntry {
    pub fn parse(bytes: &[u8; ENTRY_BYTES]) -> Result<Self, Error> {
        let mut name = [0u8; 32];
        name.copy_from_slice(&bytes[..32]);
        if bytes[60..64] != [0; 4] {
            return Err(Error::Corrupt);
        }
        let entry = Self {
            name,
            offset: u32_at(bytes, 32),
            length: u32_at(bytes, 36),
            crc: u32_at(bytes, 40),
            south: u32_at(bytes, 44) as i32,
            west: u32_at(bytes, 48) as i32,
            north: u32_at(bytes, 52) as i32,
            east: u32_at(bytes, 56) as i32,
        };
        if entry.south > entry.north || entry.west > entry.east {
            return Err(Error::Corrupt);
        }
        Ok(entry)
    }

    pub fn contains(&self, lat: i32, lon: i32) -> bool {
        self.south <= lat && lat <= self.north && self.west <= lon && lon <= self.east
    }

    pub fn centre(&self) -> (i32, i32) {
        (
            self.south / 2 + self.north / 2,
            self.west / 2 + self.east / 2,
        )
    }

    /// Squared distance from the entry's centre, in micro-degrees squared.
    fn distance(&self, lat: i32, lon: i32) -> i128 {
        let (cy, cx) = self.centre();
        let dy = i128::from(lat) - i128::from(cy);
        let dx = i128::from(lon) - i128::from(cx);
        dy * dy + dx * dx
    }

    /// The name without its trailing zero padding.
    pub fn name(&self) -> &[u8] {
        let end = self.name.iter().position(|&b| b == 0).unwrap_or(32);
        &self.name[..end]
    }
}

impl Header {
    pub fn parse(sector: &[u8; HEADER_BYTES]) -> Result<Self, Error> {
        if crc32(&sector[..HEADER_BYTES - 4]) != u32_at(sector, HEADER_BYTES - 4) {
            return Err(Error::Corrupt);
        }
        if &sector[..16] != MAGIC || sector[16] != VERSION || sector[17] != 0 {
            return Err(Error::Unsupported);
        }
        let header = Self {
            count: u16_at(sector, 18),
            entries: u32_at(sector, 20),
            total: u32_at(sector, 24),
            directory_crc: u32_at(sector, 28),
        };
        if header.entries != HEADER_BYTES as u32
            || header.count as usize > MAX_AREAS
            || u64::from(header.entries) + u64::from(header.count) * ENTRY_BYTES as u64
                > u64::from(header.total)
        {
            return Err(Error::Corrupt);
        }
        Ok(header)
    }
}

/// Whether `entry` should replace `best` for a rider at `fix`.
pub fn prefer(
    best: Option<AreaEntry>,
    entry: AreaEntry,
    fix: Option<(i32, i32)>,
) -> Option<AreaEntry> {
    let Some((lat, lon)) = fix else {
        return best.or(Some(entry));
    };
    match best {
        None => Some(entry),
        Some(current) => {
            let (a, b) = (current.contains(lat, lon), entry.contains(lat, lon));
            let better =
                (b && !a) || (a == b && entry.distance(lat, lon) < current.distance(lat, lon));
            Some(if better { entry } else { current })
        }
    }
}
