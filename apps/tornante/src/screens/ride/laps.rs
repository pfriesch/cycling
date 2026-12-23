//! The laps the Lap page shows: the one under way and the last few
//! finished, as the numbers the page writes.
use tornante_domain::ride::laps::{Lap, Laps};

/// Finished laps the page lists.
pub const LISTED: usize = 3;

/// One lap's numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LapRow {
    pub number: u16,
    pub secs: u32,
    pub metres: u32,
    pub watts: Option<u16>,
    pub bpm: Option<u16>,
}

impl LapRow {
    const NONE: Self = Self {
        number: 0,
        secs: 0,
        metres: 0,
        watts: None,
        bpm: None,
    };
}

impl From<&Lap> for LapRow {
    fn from(lap: &Lap) -> Self {
        let small = |value: u64| u32::try_from(value / 1000).unwrap_or(u32::MAX);
        Self {
            number: lap.number,
            secs: small(lap.time_ms),
            metres: small(lap.distance_mm),
            watts: lap.avg_power(),
            bpm: lap.avg_heart_bpm(),
        }
    }
}

/// The lap under way and the finished ones, newest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LapSheet {
    pub now: LapRow,
    done: [LapRow; LISTED],
    listed: u8,
}

impl Default for LapSheet {
    fn default() -> Self {
        Self::NONE
    }
}

impl LapSheet {
    pub const NONE: Self = Self {
        now: LapRow::NONE,
        done: [LapRow::NONE; LISTED],
        listed: 0,
    };

    pub fn of(laps: &Laps) -> Self {
        let mut sheet = Self {
            now: LapRow::from(&laps.current()),
            ..Self::NONE
        };
        for (back, slot) in sheet.done.iter_mut().enumerate() {
            let Some(lap) = laps.finished(back) else {
                break;
            };
            *slot = LapRow::from(&lap);
            sheet.listed += 1;
        }
        sheet
    }

    /// The finished laps kept, newest first.
    pub fn done(&self) -> &[LapRow] {
        &self.done[..usize::from(self.listed)]
    }

    /// The watts this lap averages over the one before it.
    pub fn delta(&self) -> Option<i32> {
        let last = self.done().first()?.watts?;
        Some(i32::from(self.now.watts?) - i32::from(last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tornante_domain::ride::log::Sample;

    fn ride(laps: &mut Laps, watts: u16, secs: u64) {
        let sample = Sample {
            power_watts: Some(watts),
            heart_bpm: Some(150),
            ..Sample::default()
        };
        laps.add_every(secs * 1000, secs * 10_000, &sample, 0, None);
    }

    #[test]
    fn the_sheet_lists_the_last_laps_newest_first_and_compares_with_the_last() {
        let mut laps = Laps::new();
        assert_eq!(LapSheet::of(&laps).delta(), None, "nothing to compare with");
        for (at, watts) in [205, 222, 231, 240].into_iter().enumerate() {
            ride(&mut laps, watts, 600);
            laps.lap(10_000 * (at as u64 + 1));
        }
        ride(&mut laps, 236, 372);
        let sheet = LapSheet::of(&laps);
        assert_eq!((sheet.now.number, sheet.now.secs), (5, 372));
        assert_eq!(sheet.now.metres, 3_720);
        let done: std::vec::Vec<_> = sheet.done().iter().map(|l| (l.number, l.watts)).collect();
        assert_eq!(done, [(4, Some(240)), (3, Some(231)), (2, Some(222))]);
        assert_eq!(sheet.delta(), Some(-4));
        assert_eq!(sheet.done()[0].bpm, Some(150));
    }
}
