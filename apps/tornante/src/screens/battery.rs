//! The battery's age and its log, formatted for the battery page.

use crate::clock::{Day, Zone};
use core::fmt::Write;
use tornante_domain::kept::battery_log::{Kind, Log};
use tornante_draw::text::Text;

pub const ROWS: usize = 6;
pub const ROW_WIDTH: usize = 24;
/// The widest text a row holds, for its layout.
pub const WIDEST: &[u8] = b"Now 100%, 999:59 h left";

#[derive(Clone, Default)]
pub struct Battery {
    rows: [Text<ROW_WIDTH>; ROWS],
    /// Sessions back from the newest that the last two rows show.
    back: usize,
}

impl Battery {
    pub const EMPTY: Self = Self {
        rows: [const { Text::new() }; ROWS],
        back: 0,
    };

    /// Show the newest session again, as the page opens.
    pub fn rewind(&mut self) {
        self.back = 0;
    }

    /// Show the session before, wrapping to the newest.
    pub fn step(&mut self, log: &Log) {
        self.back = (self.back + 1) % log.sessions().len().max(1);
    }

    pub fn update(&mut self, log: &Log, percent: Option<u8>, left: Option<u16>, zone: Zone) {
        self.rows = core::array::from_fn(|_| Text::new());
        let [now, full, health, cycles, session, detail] = &mut self.rows;
        let _ = match (percent, left) {
            (Some(percent), Some(left)) => write!(now, "Now {percent}%, {} left", Hours(left)),
            (Some(percent), None) => write!(now, "Now {percent}%"),
            (None, _) => write!(now, "Now --"),
        };
        let age = log.health();
        let _ = match age.full_minutes {
            Some(minutes) => write!(full, "Lasts {} when full", Hours(minutes)),
            None => write!(full, "Lasts -- when full"),
        };
        let _ = match age.percent {
            Some(percent) => write!(health, "Health: about {percent}%"),
            None => write!(health, "Health: after 3 rides"),
        };
        let tenths = age.cycles_tenths().min(99_999);
        let _ = write!(cycles, "Full charges: {}.{}", tenths / 10, tenths % 10);
        let sessions = log.sessions();
        self.back = self.back.min(sessions.len().saturating_sub(1));
        let Some(shown) = sessions.iter().rev().nth(self.back) else {
            return;
        };
        if shown.start_s != 0 {
            let day = zone.local(u64::from(shown.start_s)).day();
            let month = Day::MONTHS[usize::from(day.month - 1)];
            let _ = write!(session, "{} {month} ", day.date);
        }
        let kind = match shown.kind {
            Kind::Charge => "charge",
            Kind::Drain => "use",
        };
        let _ = write!(session, "{kind} {}-{}%", shown.from, shown.to);
        let _ = match (shown.kind, shown.minutes) {
            (Kind::Charge, 0) => write!(detail, "While off"),
            (_, minutes) => {
                let rate = (u32::from(shown.points) * 60).checked_div(u32::from(minutes));
                match rate.filter(|_| minutes >= 10) {
                    Some(rate) => write!(detail, "{}, {rate}% an hour", Hours(minutes)),
                    None => write!(detail, "{}", Hours(minutes)),
                }
            }
        };
    }

    pub fn row(&self, index: usize) -> Option<&str> {
        self.rows.get(index).map(|row| row.as_str())
    }
}

/// Minutes as hours and minutes, `9:05 h`.
struct Hours(u16);

impl core::fmt::Display for Hours {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}:{:02} h", self.0 / 60, self.0 % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;
    use tornante_domain::kept::battery_log::{Report, Watch};

    fn rows(battery: &Battery) -> Vec<&str> {
        (0..ROWS).filter_map(|row| battery.row(row)).collect()
    }

    #[test]
    fn the_page_shows_the_age_then_one_session_at_a_time() {
        let mut watch = Watch::new();
        let mut battery = Battery::default();
        battery.update(watch.log(), None, None, Zone::utc(0));
        assert_eq!(
            rows(&battery),
            [
                "Now --",
                "Lasts -- when full",
                "Health: after 3 rides",
                "Full charges: 0.0",
                "",
                ""
            ]
        );
        let mut now = 0;
        let mut go = |from: u8, to: u8, minutes: u64| {
            for step in 0..=from.abs_diff(to) {
                let charging = to > from;
                watch.observe(
                    Report {
                        percent: if charging { from + step } else { from - step },
                        millivolts: 3_900,
                        charging,
                        utc_s: Some(20_778 * 86_400),
                    },
                    now,
                );
                now += minutes * 60_000;
            }
        };
        for _ in 0..3 {
            go(90, 50, 9);
            go(50, 90, 2);
        }
        battery.update(watch.log(), Some(84), Some(605), Zone::utc(0));
        assert_eq!(
            rows(&battery)[..4],
            [
                "Now 84%, 10:05 h left",
                "Lasts 15:00 h when full",
                "Health: about 100%",
                "Full charges: 1.2"
            ]
        );
        assert_eq!(rows(&battery)[4], "21 Nov charge 50-90%");
        battery.step(watch.log());
        battery.update(watch.log(), Some(84), None, Zone::utc(0));
        assert_eq!(rows(&battery)[4], "21 Nov use 90-50%");
        for _ in 0..5 {
            battery.step(watch.log());
        }
        battery.update(watch.log(), Some(84), None, Zone::utc(0));
        assert_eq!(rows(&battery)[4], "21 Nov charge 50-90%", "wraps");
        assert!(rows(&battery).iter().all(|row| row.len() <= ROW_WIDTH));
    }
}
