//! The last rides the journal keeps, formatted for the history page.
//!
//! The catalog keeps the newest few completed rides, each with its start
//! time, moving time and distance. The page lists them newest first; a ride
//! without a date or distance shows `--` in that place.

use crate::clock::{Day, Zone};
use core::fmt::Write;
use tornante_domain::ride::log::Summary;
use tornante_draw::text::Text;

/// The rows the page shows, matching the catalog's history capacity.
pub const ROWS: usize = 4;
/// One row's text width: "Wed 30 Dec 999.9km 99:59".
pub const ROW_WIDTH: usize = 24;

#[derive(Clone, Default)]
pub struct History {
    rows: [Text<ROW_WIDTH>; ROWS],
    entries: [Option<Summary>; ROWS],
    detail: Text<ROW_WIDTH>,
    count: usize,
    selected: usize,
}

impl History {
    pub const EMPTY: Self = Self {
        rows: [const { Text::new() }; ROWS],
        entries: [None; ROWS],
        detail: Text::new(),
        count: 0,
        selected: 0,
    };

    /// Rebuild the page from the newest summaries. `summaries` holds the
    /// catalog's history oldest first.
    pub fn update(&mut self, summaries: &[Option<Summary>], zone: Zone) {
        self.rows = core::array::from_fn(|_| Text::new());
        self.entries = [None; ROWS];
        self.count = 0;
        for summary in summaries.iter().flatten().rev().take(ROWS) {
            self.entries[self.count] = Some(*summary);
            let row = &mut self.rows[self.count];
            if let Some(start) = summary.first_utc_ms {
                let local = zone.local(start / 1000);
                let day = local.day();
                let weekday = Day::WEEKDAYS[usize::from(day.weekday)];
                let month = Day::MONTHS[usize::from(day.month - 1)];
                let _ = write!(row, "{weekday} {} {month} ", day.date);
            } else {
                let _ = row.push_str("-- ");
            }
            match summary.distance_mm {
                Some(mm) => {
                    let tenths = (mm + 50_000) / 100_000;
                    let _ = write!(row, "{}.{}km ", tenths / 10, tenths % 10);
                }
                None => {
                    let _ = row.push_str("--km ");
                }
            }
            let secs = (summary.active_ms / 1000).min(99 * 3600 + 59 * 60);
            let _ = write!(row, "{}:{:02}", secs / 3600, secs / 60 % 60);
            self.count += 1;
        }
        if self.count == 0 {
            self.selected = 0;
            self.detail = Text::new();
        } else {
            self.selected = self.selected.min(self.count - 1);
            self.write_detail();
        }
    }

    /// Move the selection to the next ride, wrapping at the end.
    pub fn step(&mut self) -> bool {
        if self.count == 0 {
            return false;
        }
        self.selected = (self.selected + 1) % self.count;
        self.write_detail();
        true
    }

    fn write_detail(&mut self) {
        self.detail = Text::new();
        let Some(summary) = self.entries[self.selected] else {
            return;
        };
        let mut hr = Text::<4>::new();
        match summary.heart_average {
            Some(bpm) => {
                let _ = write!(hr, "{bpm}");
            }
            None => {
                let _ = hr.push_str("--");
            }
        }
        let mut cadence = Text::<4>::new();
        match summary.cadence_average_tenths {
            Some(tenths) => {
                let _ = write!(cadence, "{}", tenths.saturating_add(5) / 10);
            }
            None => {
                let _ = cadence.push_str("--");
            }
        }
        let _ = write!(
            self.detail,
            "Ride {} HR {} CAD {}",
            summary.ride_id,
            hr.as_str(),
            cadence.as_str()
        );
    }

    pub fn detail(&self) -> &str {
        self.detail.as_str()
    }

    /// The text of row `index`, or none past the newest rides. The first
    /// row says there are none when the history is empty.
    pub fn row(&self, index: usize) -> Option<&str> {
        if self.count == 0 {
            return (index == 0).then_some("No rides yet");
        }
        (index < self.count).then(|| self.rows[index].as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(
        ride_id: u32,
        start: Option<u64>,
        distance_mm: Option<u64>,
        active_ms: u64,
    ) -> Summary {
        let mut summary = Summary::started(ride_id);
        summary.first_utc_ms = start;
        summary.distance_mm = distance_mm;
        summary.active_ms = active_ms;
        summary
    }

    #[test]
    fn the_newest_rides_come_first_and_fit_the_row() {
        let summaries = [
            Some(summary(1, None, None, 59_000)),
            Some(summary(
                2,
                Some(20_781 * 86_400_000),
                Some(42_100_000),
                3_720_000,
            )),
            None,
            None,
        ];
        let mut history = History::default();
        history.update(&summaries, Zone::utc(0));
        assert_eq!(history.row(0), Some("Tue 24 Nov 42.1km 1:02"));
        assert_eq!(history.row(1), Some("-- --km 0:00"));
        assert_eq!(history.row(2), None);
        assert_eq!(history.row(9), None);
    }

    #[test]
    fn an_empty_history_says_so_on_its_first_row() {
        let mut history = History::default();
        history.update(&[None, None, None, None], Zone::utc(0));
        assert_eq!(history.row(0), Some("No rides yet"));
        assert_eq!(history.row(1), None);
    }

    #[test]
    fn the_zone_sets_the_day_the_row_file_under() {
        // 2024-12-20 23:30 UTC is already the 21st in UTC+1.
        let start = 1_734_737_400_000;
        let mut history = History::default();
        history.update(
            &[Some(summary(1, Some(start), Some(0), 0)), None, None, None],
            Zone::utc(1),
        );
        assert!(
            history.row(0).unwrap().starts_with("Sat 21 Dec "),
            "{}",
            history.row(0).unwrap()
        );
    }

    #[test]
    fn move_cycles_the_selected_ride_and_its_detail() {
        let mut older = summary(4, None, None, 0);
        older.heart_average = Some(142);
        older.cadence_average_tenths = Some(879);
        let mut newer = summary(5, None, None, 0);
        newer.heart_average = Some(150);
        let mut history = History::default();
        history.update(&[Some(older), Some(newer), None, None], Zone::utc(0));
        assert_eq!(history.detail(), "Ride 5 HR 150 CAD --");
        assert!(history.step());
        assert_eq!(history.detail(), "Ride 4 HR 142 CAD 88");
        assert!(history.step(), "wraps");
        assert_eq!(history.detail(), "Ride 5 HR 150 CAD --");
        let mut empty = History::default();
        empty.update(&[None; 4], Zone::utc(0));
        assert!(!empty.step());
        assert_eq!(empty.detail(), "");
    }
}
