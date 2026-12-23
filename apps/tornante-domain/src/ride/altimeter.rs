//! The altimeter setting: what the barometer would read at sea level now.
//! The standard atmosphere's 1013.25 hPa puts a rider tens of metres off on
//! most days; a known elevation, the receiver's altitude or a sea-level
//! pressure from the phone sets it right. Weather moves it, so it is worth
//! setting on the day.
use crate::ride::totals::{altitude_dm, pressure_centi_pa};
use crate::ride::weather::sea_level_centi_pa;

/// The lowest and highest sea-level pressure taken, in hundredths of a
/// pascal: just past the records.
pub const SEA_LEVEL_CENTI_PA: core::ops::RangeInclusive<u32> = 8_700_000..=10_900_000;
/// Elevations a rider can set, in metres.
pub const ELEVATION_M: core::ops::RangeInclusive<i32> = -430..=6_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Altimeter {
    sea_level_centi_pa: Option<u32>,
}

impl Altimeter {
    pub const STANDARD: Self = Self {
        sea_level_centi_pa: None,
    };

    pub fn at_sea_level(centi_pa: u32) -> Option<Self> {
        SEA_LEVEL_CENTI_PA.contains(&centi_pa).then_some(Self {
            sea_level_centi_pa: Some(centi_pa),
        })
    }

    /// Set so that `centi_pa` reads as `altitude_dm`; none where that asks
    /// for a pressure no weather has.
    pub fn at_elevation(centi_pa: u32, altitude_dm: i32) -> Option<Self> {
        (ELEVATION_M.start() * 10..=ELEVATION_M.end() * 10)
            .contains(&altitude_dm)
            .then(|| sea_level_centi_pa(centi_pa, altitude_dm))
            .and_then(Self::at_sea_level)
    }

    /// The setting in use; none for the standard atmosphere's.
    pub fn sea_level_centi_pa(self) -> Option<u32> {
        self.sea_level_centi_pa
    }

    /// What it adds to the standard atmosphere's altitude.
    pub fn correction_dm(self) -> i32 {
        self.sea_level_centi_pa
            .map_or(0, |centi_pa| -altitude_dm(centi_pa))
    }

    pub fn altitude_dm(self, centi_pa: u32) -> i32 {
        altitude_dm(centi_pa) + self.correction_dm()
    }
}

/// The setting the receiver's altitude asks for, averaged as the rider
/// waits or rides: what it differs by from the barometer does not depend on
/// the height.
#[derive(Clone, Copy, Debug, Default)]
pub struct Receiver {
    /// The mean difference times `WEIGHT`, in decimetres.
    summed: i32,
    fixes: u8,
    epoch_ms: Option<u32>,
}

/// Fixes the average reaches back over, about.
const WEIGHT: i32 = 64;
/// Fixes needed before the average is a setting: half a minute.
const ENOUGH: u8 = 30;

impl Receiver {
    pub const fn new() -> Self {
        Self {
            summed: 0,
            fixes: 0,
            epoch_ms: None,
        }
    }

    /// Take a good fix's altitude, once for each `epoch_ms`, with the
    /// pressure read beside it.
    pub fn observe(&mut self, epoch_ms: u32, centi_pa: u32, fix_dm: i32) {
        if self.epoch_ms.replace(epoch_ms) == Some(epoch_ms) {
            return;
        }
        let off = fix_dm - altitude_dm(centi_pa);
        self.fixes = self.fixes.saturating_add(1).min(WEIGHT as u8);
        // A plain mean at first, then one that forgets.
        let mean = self.summed / WEIGHT;
        self.summed += (off - mean) * WEIGHT / i32::from(self.fixes);
    }

    pub fn setting(&self) -> Option<Altimeter> {
        if self.fixes < ENOUGH {
            return None;
        }
        Altimeter::at_sea_level(pressure_centi_pa(-(self.summed / WEIGHT)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_known_elevation_reads_back_and_holds_up_the_road() {
        // 545 m on a day of high pressure: the standard reads low.
        let here = pressure_centi_pa(4_300);
        let set = Altimeter::at_elevation(here, 5_450).unwrap();
        assert!((set.altitude_dm(here) - 5_450).abs() <= 2);
        let up = pressure_centi_pa(6_300);
        assert!((set.altitude_dm(up) - 7_450).abs() <= 20);
        let sea = set.sea_level_centi_pa().unwrap();
        assert!((10_250_000..10_290_000).contains(&sea), "{sea}");
    }

    #[test]
    fn a_sea_level_pressure_is_the_same_setting() {
        let set = Altimeter::at_sea_level(10_270_000).unwrap();
        assert!((1_120..1_180).contains(&set.correction_dm()));
        assert_eq!(Altimeter::STANDARD.correction_dm(), 0);
    }

    #[test]
    fn the_receiver_sets_it_from_half_a_minute_of_wandering_fixes() {
        let mut receiver = Receiver::new();
        for second in 0..90u32 {
            assert_eq!(receiver.setting().is_some(), second >= 30);
            // Climbing a metre a second, the barometer 110 m low.
            let height = 5_000 + second as i32 * 10;
            let error = [40, -60, 10, -20, 30][second as usize % 5];
            let pressure = pressure_centi_pa(height - 1_100);
            receiver.observe(second * 1_000, pressure, height + error);
            // The same epoch again is not a second fix.
            receiver.observe(second * 1_000, pressure, 0);
        }
        let off = receiver.setting().unwrap().correction_dm() - 1_100;
        assert!(off.abs() <= 25, "{off}");
    }

    #[test]
    fn impossible_settings_are_refused() {
        assert_eq!(Altimeter::at_sea_level(5_000_000), None);
        assert_eq!(Altimeter::at_sea_level(11_000_000), None);
        let here = pressure_centi_pa(5_000);
        assert_eq!(Altimeter::at_elevation(here, 30_000), None);
        assert_eq!(Altimeter::at_elevation(here, 70_000), None);
    }
}
