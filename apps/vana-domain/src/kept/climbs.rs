//! Climb planning files kept in FILES: named climbs with category, gain and
//! length, uploaded by the companion for route-wide ClimbPro planning.
use super::StoreError;
use device_api::bulk::{ReadWrite, SECTOR_SIZE};
use firmware_services::checksum::Crc32;
use firmware_services::{files, volume};

const FILE: &str = "climbs.dat";
const MAGIC: &[u8; 8] = b"VANACLM1";
pub const CAPACITY: usize = 8;
pub const NAME_LEN: usize = 24;
const ENTRY: usize = NAME_LEN + 4 + 4 + 2 + 2 + 1;
const FILE_LEN: usize = MAGIC.len() + 1 + CAPACITY * ENTRY;
pub const CATEGORIES: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Climb {
    name: [u8; NAME_LEN],
    pub lat_e7: i32,
    pub lon_e7: i32,
    pub length_m: u16,
    pub gain_m: u16,
    /// 0 uncategorised, 1 Cat 4, 2 Cat 3, 3 Cat 2, 4 Cat 1, 5 HC.
    pub category: u8,
}

impl Climb {
    pub fn new(
        name: &str,
        lat_e7: i32,
        lon_e7: i32,
        length_m: u16,
        gain_m: u16,
        category: u8,
    ) -> Option<Self> {
        let bytes = name.as_bytes();
        if bytes.is_empty()
            || bytes.len() > NAME_LEN
            || bytes
                .iter()
                .any(|&byte| byte < 0x20 || byte == b'"' || byte == b'\\')
            || category >= CATEGORIES
        {
            return None;
        }
        crate::ride::course::Point::new(lat_e7, lon_e7)?;
        let mut stored = [0; NAME_LEN];
        stored[..bytes.len()].copy_from_slice(bytes);
        Some(Self {
            name: stored,
            lat_e7,
            lon_e7,
            length_m,
            gain_m,
            category,
        })
    }

    pub fn name(&self) -> &str {
        let end = self.name.iter().position(|&b| b == 0).unwrap_or(NAME_LEN);
        core::str::from_utf8(&self.name[..end]).unwrap_or("")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Climbs {
    items: [Option<Climb>; CAPACITY],
}

impl Climbs {
    pub const fn new() -> Self {
        Self {
            items: [const { None }; CAPACITY],
        }
    }

    pub fn len(&self) -> usize {
        self.items.iter().filter(|item| item.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, index: usize) -> Option<Climb> {
        self.items.get(index).copied().flatten()
    }

    pub fn add(&mut self, climb: Climb) -> Option<usize> {
        let index = self.items.iter().position(|item| item.is_none())?;
        self.items[index] = Some(climb);
        Some(index)
    }

    pub fn remove(&mut self, index: usize) -> Option<Climb> {
        self.items.get_mut(index)?.take()
    }

    pub fn set(&mut self, index: usize, climb: Climb) -> bool {
        let Some(slot) = self.items.get_mut(index) else {
            return false;
        };
        *slot = Some(climb);
        true
    }

    pub fn clear(&mut self) {
        self.items = [const { None }; CAPACITY];
    }

    fn encode(&self) -> [u8; FILE_LEN] {
        let mut out = [0; FILE_LEN];
        out[..MAGIC.len()].copy_from_slice(MAGIC);
        let mut at = MAGIC.len() + 1;
        let mut count = 0u8;
        for climb in self.items.iter().flatten() {
            out[at..at + NAME_LEN].copy_from_slice(&climb.name);
            at += NAME_LEN;
            out[at..at + 4].copy_from_slice(&climb.lat_e7.to_le_bytes());
            at += 4;
            out[at..at + 4].copy_from_slice(&climb.lon_e7.to_le_bytes());
            at += 4;
            out[at..at + 2].copy_from_slice(&climb.length_m.to_le_bytes());
            at += 2;
            out[at..at + 2].copy_from_slice(&climb.gain_m.to_le_bytes());
            at += 2;
            out[at] = climb.category;
            at += 1;
            count += 1;
        }
        out[MAGIC.len()] = count;
        out
    }

    fn decode(bytes: &[u8; FILE_LEN]) -> Option<Self> {
        if &bytes[..MAGIC.len()] != MAGIC || usize::from(bytes[MAGIC.len()]) > CAPACITY {
            return None;
        }
        let count = bytes[MAGIC.len()];
        let mut climbs = Self::new();
        let mut at = MAGIC.len() + 1;
        for _ in 0..count {
            let mut name = [0; NAME_LEN];
            name.copy_from_slice(&bytes[at..at + NAME_LEN]);
            at += NAME_LEN;
            let lat = i32::from_le_bytes(bytes[at..at + 4].try_into().ok()?);
            at += 4;
            let lon = i32::from_le_bytes(bytes[at..at + 4].try_into().ok()?);
            at += 4;
            let length = u16::from_le_bytes(bytes[at..at + 2].try_into().ok()?);
            at += 2;
            let gain = u16::from_le_bytes(bytes[at..at + 2].try_into().ok()?);
            at += 2;
            let category = bytes[at];
            at += 1;
            let end = name.iter().position(|&b| b == 0).unwrap_or(NAME_LEN);
            if end == 0 || name[end..].iter().any(|&b| b != 0) {
                return None;
            }
            let text = core::str::from_utf8(&name[..end]).ok()?;
            climbs.add(Climb::new(text, lat, lon, length, gain, category)?)?;
        }
        Some(climbs)
    }
}

fn error(error: files::Error) -> StoreError {
    use device_api::bulk::Error as Media;
    match error {
        files::Error::Media(Media::Failed) | files::Error::Stale => StoreError::Media,
        files::Error::Full | files::Error::TooLarge => StoreError::Full,
        files::Error::Mismatch => StoreError::Damaged,
        _ => StoreError::Unavailable,
    }
}

fn open<'a, M: ReadWrite>(
    media: &'a mut M,
    sector: &mut files::Sector,
) -> Result<volume::Volume<'a, M>, StoreError> {
    volume::open(media, &volume::FILES, sector).map_err(|error| match error {
        volume::Error::Media(device_api::bulk::Error::Failed) => StoreError::Media,
        _ => StoreError::Unavailable,
    })
}

fn name() -> files::Name {
    files::Name::new(FILE).expect("a valid file name")
}

pub fn load(media: &mut impl ReadWrite, climbs: &mut Climbs) -> Result<(), StoreError> {
    *climbs = Climbs::new();
    let mut sector = [0; SECTOR_SIZE];
    let mut store = open(media, &mut sector)?;
    let dir = files::mount(&mut store, &mut sector).map_err(error)?;
    let Some(entry) = dir.find(&mut store, &name(), &mut sector).map_err(error)? else {
        return Ok(());
    };
    if entry.length as usize != FILE_LEN {
        return Err(StoreError::Damaged);
    }
    let mut bytes = [0; FILE_LEN];
    let n = dir
        .read(&mut store, &entry, 0, &mut bytes, &mut sector)
        .map_err(error)?;
    if n != FILE_LEN {
        return Err(StoreError::Damaged);
    }
    *climbs = Climbs::decode(&bytes).ok_or(StoreError::Damaged)?;
    Ok(())
}

pub fn save(media: &mut impl ReadWrite, climbs: &Climbs) -> Result<(), StoreError> {
    let bytes = climbs.encode();
    let mut sector = [0; SECTOR_SIZE];
    let mut store = open(media, &mut sector)?;
    let dir = files::mount(&mut store, &mut sector).map_err(error)?;
    let mut writer = dir
        .begin(&mut store, &name(), FILE_LEN as u32, &mut sector)
        .map_err(error)?;
    writer.write(&mut store, &bytes).map_err(error)?;
    let mut crc = Crc32::new();
    crc = crc.update(&bytes);
    writer
        .commit(&mut store, crc.finish(), core::slice::from_mut(&mut sector))
        .map_err(error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn climbs_round_trip_with_category_and_measurements() {
        let mut climbs = Climbs::new();
        let climb = Climb::new("Summit", 400_000_000, -30_000_000, 4200, 640, 5).unwrap();
        climbs.add(climb).unwrap();
        let decoded = Climbs::decode(&climbs.encode()).unwrap();
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded.get(0), Some(climb));
    }

    #[test]
    fn invalid_climb_categories_and_names_are_refused() {
        assert!(Climb::new("", 0, 0, 1, 1, 0).is_none());
        assert!(Climb::new("x", 0, 0, 1, 1, CATEGORIES).is_none());
    }
}
