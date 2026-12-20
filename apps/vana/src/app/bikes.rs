//! Bike profiles: the saved sensors, wheel size and drivetrain gearing of up
//! to five bikes, kept in `FILES` and selected with `BIKE USE`.
//!
//! The active profile is applied at boot when the file exists. A bike with
//! no saved file keeps the preferences the shell already loaded.

use super::Runtime;
use super::preferences::{Drivetrain, Wheel};
use core::fmt::Write;
use device_api::bulk::{ReadWrite, SECTOR_SIZE};
use firmware_services::checksum::Crc32;
use firmware_services::{files, volume};
use vana_domain::kept::StoreError;
use vana_domain::sensors::saved::{FIELD_CAPACITY, Saved};

pub(super) const MAX: usize = 5;
const VERSION: u8 = 1;
const FILE: &str = "bikes.dat";
const WHEEL_BYTES: usize = 3;
const DRIVETRAIN_BYTES: usize = 16;
const PROFILE_BYTES: usize = 1 + FIELD_CAPACITY + WHEEL_BYTES + DRIVETRAIN_BYTES;
const FILE_BYTES: usize = 3 + MAX * PROFILE_BYTES;
const READ_RETRY_MS: u64 = 5_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BikeProfile {
    pub sensors: Saved,
    pub wheel: Wheel,
    pub drivetrain: Drivetrain,
}

impl Default for BikeProfile {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl BikeProfile {
    pub(super) const DEFAULT: Self = Self {
        sensors: Saved::new(),
        wheel: Wheel::new(),
        drivetrain: Drivetrain::new(),
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Bikes {
    active: u8,
    profiles: [BikeProfile; MAX],
}

impl Default for Bikes {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Bikes {
    pub(super) const EMPTY: Self = Self {
        active: 0,
        profiles: [BikeProfile::DEFAULT; MAX],
    };

    pub(super) fn active(&self) -> u8 {
        self.active
    }

    pub(super) fn active_profile(&self) -> BikeProfile {
        self.profiles[usize::from(self.active)]
    }

    pub(super) fn profile(&self, index: u8) -> Option<BikeProfile> {
        self.profiles.get(usize::from(index)).copied()
    }

    pub(super) fn set_active(&mut self, index: u8) -> bool {
        if index < MAX as u8 {
            self.active = index;
            true
        } else {
            false
        }
    }

    pub(super) fn store(&mut self, profile: BikeProfile) {
        self.profiles[usize::from(self.active)] = profile;
    }

    fn encode(&self, put: &mut dyn FnMut(&[u8])) {
        put(&[VERSION, self.active, MAX as u8]);
        for profile in &self.profiles {
            let mut chunk = [0u8; PROFILE_BYTES];
            let saved = profile.sensors.encode();
            chunk[0] = saved.len() as u8;
            chunk[1..1 + saved.len()].copy_from_slice(&saved);
            let wheel = profile.wheel.encode();
            chunk[1 + FIELD_CAPACITY..1 + FIELD_CAPACITY + WHEEL_BYTES].copy_from_slice(&wheel);
            let drivetrain = profile.drivetrain.encode();
            chunk[1 + FIELD_CAPACITY + WHEEL_BYTES..].copy_from_slice(&drivetrain);
            put(&chunk);
        }
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let [version, active, count, rest @ ..] = bytes else {
            return None;
        };
        if *version != VERSION || *count != MAX as u8 || usize::from(*active) >= MAX {
            return None;
        }
        if rest.len() != MAX * PROFILE_BYTES {
            return None;
        }
        let mut profiles = [BikeProfile::default(); MAX];
        for (index, profile) in profiles.iter_mut().enumerate() {
            let chunk = &rest[index * PROFILE_BYTES..][..PROFILE_BYTES];
            let saved_len = usize::from(chunk[0]);
            if saved_len > FIELD_CAPACITY {
                return None;
            }
            let (sensors, tail) = Saved::decode(&chunk[1..1 + saved_len]).ok()?;
            if !tail.is_empty() {
                return None;
            }
            let wheel = chunk[1 + FIELD_CAPACITY..1 + FIELD_CAPACITY + WHEEL_BYTES]
                .try_into()
                .ok()
                .and_then(Wheel::decode)?;
            let drivetrain = chunk[1 + FIELD_CAPACITY + WHEEL_BYTES..]
                .try_into()
                .ok()
                .and_then(Drivetrain::decode)?;
            *profile = BikeProfile {
                sensors,
                wheel,
                drivetrain,
            };
        }
        Some(Self {
            active: *active,
            profiles,
        })
    }
}

fn name() -> files::Name {
    files::Name::new(FILE).expect("a valid file name")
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

fn load(media: &mut impl ReadWrite) -> Result<Option<Bikes>, StoreError> {
    let mut sector = [0; SECTOR_SIZE];
    let mut store = open(media, &mut sector)?;
    let dir = files::mount(&mut store, &mut sector).map_err(error)?;
    let Some(entry) = dir.find(&mut store, &name(), &mut sector).map_err(error)? else {
        return Ok(None);
    };
    if entry.length != FILE_BYTES as u32 {
        return Err(StoreError::Damaged);
    }
    let mut bytes = [0u8; FILE_BYTES];
    let mut read = 0usize;
    while read < bytes.len() {
        let offset = u32::try_from(read).map_err(|_| StoreError::Damaged)?;
        let n = dir
            .read(&mut store, &entry, offset, &mut bytes[read..], &mut sector)
            .map_err(error)?;
        if n == 0 {
            return Err(StoreError::Damaged);
        }
        read += n;
    }
    Bikes::decode(&bytes).map(Some).ok_or(StoreError::Damaged)
}

fn save(media: &mut impl ReadWrite, bikes: &Bikes) -> Result<(), StoreError> {
    let mut length = 0u32;
    let mut crc = Crc32::new();
    bikes.encode(&mut |bytes| {
        length += bytes.len() as u32;
        crc = crc.update(bytes);
    });
    let mut sector = [0; SECTOR_SIZE];
    let mut store = open(media, &mut sector)?;
    let dir = files::mount(&mut store, &mut sector).map_err(error)?;
    let mut writer = dir
        .begin(&mut store, &name(), length, &mut sector)
        .map_err(error)?;
    let mut held = [0u8; SECTOR_SIZE];
    let mut filled = 0;
    let mut failed = None;
    bikes.encode(&mut |bytes| {
        let mut rest = bytes;
        while !rest.is_empty() && failed.is_none() {
            let n = rest.len().min(SECTOR_SIZE - filled);
            held[filled..filled + n].copy_from_slice(&rest[..n]);
            filled += n;
            rest = &rest[n..];
            if filled == SECTOR_SIZE {
                failed = writer.write(&mut store, &held).err();
                filled = 0;
            }
        }
    });
    if let Some(failed) = failed {
        return Err(error(failed));
    }
    writer.write(&mut store, &held[..filled]).map_err(error)?;
    writer
        .commit(&mut store, crc.finish(), core::slice::from_mut(&mut sector))
        .map_err(error)?;
    Ok(())
}

impl Runtime {
    /// Read the bike profiles after boot, once the card is ready, and apply
    /// the active one. A failed read is retried later.
    pub(super) fn service_bikes(&mut self, media: &mut impl ReadWrite, now: u64) {
        if self.bikes_dirty {
            if save(media, &self.bikes).is_ok() {
                self.bikes_dirty = false;
            }
            return;
        }
        if self.bikes_read || now < self.bikes_retry_at || self.recorder_busy() {
            return;
        }
        match load(media) {
            Ok(Some(bikes)) => {
                self.bikes = bikes;
                self.apply_bike(now);
                self.bikes_read = true;
            }
            Ok(None) => self.bikes_read = true,
            Err(_) => self.bikes_retry_at = now + READ_RETRY_MS,
        }
    }

    fn snapshot_bike(&self) -> BikeProfile {
        BikeProfile {
            sensors: self.preferences.sensors,
            wheel: self.preferences.options.wheel,
            drivetrain: self.preferences.options.drivetrain,
        }
    }

    fn apply_bike(&mut self, now: u64) {
        let profile = self.bikes.active_profile();
        self.preferences.set_sensors(profile.sensors, now);
        let mut options = self.preferences.options;
        options.wheel = profile.wheel;
        options.drivetrain = profile.drivetrain;
        self.preferences.set_options(options, now);
        self.display.redraw();
    }

    /// Switch to the next bike profile, storing what the current profile
    /// looks like now. The file is written on the next service pass.
    pub(super) fn next_bike(&mut self, now: u64) {
        let current = self.snapshot_bike();
        self.bikes.store(current);
        let next = (self.bikes.active() + 1) % MAX as u8;
        self.bikes.set_active(next);
        self.apply_bike(now);
        self.bikes_dirty = true;
        self.display.redraw();
    }

    pub(super) fn bike_command(
        &mut self,
        operation: Option<&str>,
        argument: Option<&str>,
        media: &mut impl ReadWrite,
        now: u64,
        output: &mut impl Write,
    ) -> &'static str {
        if !self.bikes_read {
            self.service_bikes(media, now);
        }
        match (operation, argument) {
            (None | Some("STATUS"), None) => {}
            (Some("USE"), Some(index)) => {
                let Ok(index) = index.parse::<u8>() else {
                    return "INVALID";
                };
                if !(1..=MAX as u8).contains(&index) {
                    return "INVALID";
                }
                let current = self.snapshot_bike();
                self.bikes.store(current);
                if !self.bikes.set_active(index - 1) {
                    return "INVALID";
                }
                self.apply_bike(now);
                if save(media, &self.bikes).is_err() {
                    return "STATE";
                }
            }
            (Some("SAVE"), None) => {
                let current = self.snapshot_bike();
                self.bikes.store(current);
                if save(media, &self.bikes).is_err() {
                    return "STATE";
                }
            }
            _ => return "INVALID",
        }
        if writeln!(
            output,
            "active={} profiles={} stored={}",
            self.bikes.active() + 1,
            MAX,
            self.bikes_read
        )
        .is_err()
        {
            return "OUTPUT";
        }
        "OK"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use device_api::ant::Identity;

    #[test]
    fn profiles_round_trip_and_damaged_files_are_refused() {
        let mut bikes = Bikes::default();
        let mut profile = BikeProfile::default();
        assert_eq!(
            profile.sensors.add(Identity {
                device_type: 120,
                device_number: 7,
                transmission_type: 5,
            }),
            Some(0)
        );
        profile.wheel = Wheel {
            mm: Some(2100),
            manual: true,
        };
        assert!(profile.drivetrain.set_front(&[50, 34]));
        assert!(profile.drivetrain.set_rear(&[34, 30]));
        bikes.profiles[2] = profile;
        assert!(bikes.set_active(2));
        let mut bytes = std::vec::Vec::new();
        bikes.encode(&mut |chunk| bytes.extend_from_slice(chunk));
        assert_eq!(bytes.len(), FILE_BYTES);
        assert_eq!(Bikes::decode(&bytes), Some(bikes));
        let mut damaged = bytes.clone();
        damaged[0] = 2;
        assert_eq!(Bikes::decode(&damaged), None);
        damaged = bytes.clone();
        damaged[2] = 3;
        assert_eq!(Bikes::decode(&damaged), None);
        damaged = bytes;
        damaged[3] = 255;
        assert_eq!(Bikes::decode(&damaged), None);
    }
}
