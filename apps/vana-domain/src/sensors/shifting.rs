//! Gear positions from electronic shifting: the ANT+ shifting profile
//! (device type 34: SRAM AXS / eTap, Magene QED, Shimano in ANT+ mode) and
//! Shimano's own Di2 stream (device type 128, a D-Fly transmitter).
//!
//! Layouts follow the c606-oss hardware notes, which read them out of the
//! stock C606 firmware (<https://github.com/HighwayStar/c606-oss/blob/main/docs/HARDWARE.md>,
//! "Electronic shifting" and "Shimano Di2"). No code is taken from it. The
//! Di2 pages are not yet checked against a 12-speed system's own packets.
//! Batteries of both kinds also arrive on the common page 0x52, which
//! [`super::ant::Battery`] reads.

use super::ant::device_type;
use crate::ride::log::Gears;

/// Di2's private request for its system info; it answers with the gear
/// counts (page 0x11), which it sends on no other occasion. The vendor sends
/// it as an acknowledged message to the Di2 channel.
pub const COUNTS_REQUEST: [u8; 8] = [0x80, 0x08, 0xff, 0x00, 0xff, 0xff, 0xff, 0xff];
/// How often the request repeats until the counts arrive, as the vendor does.
pub const COUNTS_REQUEST_EVERY_MS: u64 = 10_000;

/// ANT+ shifting data page 1, "shift system status".
const SHIFT_SYSTEM_PAGE: u8 = 0x01;
/// Di2 page 0: current gears and the system battery, broadcast.
const DI2_STATUS_PAGE: u8 = 0x00;
/// Di2 page 0x11: how many gears each side has, sent on request.
const DI2_COUNTS_PAGE: u8 = 0x11;

/// The most gears a side can have and still be a real drivetrain.
const MOST_FRONT: u8 = 3;
const MOST_REAR: u8 = 13;

/// What one shifting page said.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Report {
    /// The gears in use, counted from 1 (the smallest chainring and the
    /// largest sprocket on Shimano), and what else the page carried.
    Position {
        front: Option<u8>,
        rear: Option<u8>,
        counts: Option<Counts>,
        battery_percent: Option<u8>,
    },
    /// How many gears each side has.
    Counts(Counts),
}

/// How many chainrings and sprockets a drivetrain has.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(target_os = "none"), derive(Hash))]
pub struct Counts {
    pub front: u8,
    pub rear: u8,
}

impl Counts {
    pub(crate) fn new(front: u8, rear: u8) -> Option<Self> {
        ((1..=MOST_FRONT).contains(&front) && (1..=MOST_REAR).contains(&rear))
            .then_some(Self { front, rear })
    }
}

impl Report {
    /// A shifting page from a sensor of `kind`, or `None` for any other
    /// page or sensor.
    pub fn decode(kind: u8, data: [u8; 8]) -> Option<Self> {
        match (kind, data[0]) {
            (device_type::SHIFTING, SHIFT_SYSTEM_PAGE) => Some(Self::shift_system(data)),
            (device_type::SHIFTING_DI2, DI2_STATUS_PAGE) => Some(Self::Position {
                front: gear(data[2], MOST_FRONT),
                rear: gear(data[3], MOST_REAR),
                counts: None,
                battery_percent: (data[4] <= 100).then_some(data[4]),
            }),
            (device_type::SHIFTING_DI2, DI2_COUNTS_PAGE) => {
                Counts::new(data[2], data[3]).map(Self::Counts)
            }
            _ => None,
        }
    }

    /// Page 1 counts from 0 and marks an unknown gear with all ones; a gear
    /// is known only below its side's total.
    fn shift_system(data: [u8; 8]) -> Self {
        let (rear, front) = (data[3] & 0x1f, data[3] >> 5);
        let (rear_total, front_total) = (data[4] & 0x1f, data[4] >> 5);
        let known = |index: u8, total: u8| (index < total).then_some(index + 1);
        Self::Position {
            front: known(front, front_total),
            rear: known(rear, rear_total),
            counts: Counts::new(front_total, rear_total),
            battery_percent: None,
        }
    }
}

/// A 1-based gear, 0 meaning unknown.
fn gear(raw: u8, most: u8) -> Option<u8> {
    (1..=most).contains(&raw).then_some(raw)
}

/// What the shifting sensor has said so far. Gears follow each position
/// report; the gear counts outlive it, as Di2 sends them only on request.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Shifting {
    pub front: Option<u8>,
    pub rear: Option<u8>,
    pub counts: Option<Counts>,
    pub battery_percent: Option<u8>,
}

impl Shifting {
    pub fn note(&mut self, report: Report) {
        match report {
            Report::Position {
                front,
                rear,
                counts,
                battery_percent,
            } => {
                self.front = front;
                self.rear = rear;
                self.battery_percent = battery_percent;
                self.counts = counts.or(self.counts);
            }
            Report::Counts(counts) => self.counts = Some(counts),
        }
    }

    pub fn gears(&self) -> Gears {
        Gears {
            front: self.front,
            rear: self.rear,
            counts: self.counts,
        }
    }

    /// Whether to ask a Di2 for its gear counts at `now`, having last asked
    /// at `asked_ms`: until they arrive, every [`COUNTS_REQUEST_EVERY_MS`].
    pub fn wants_counts(&self, asked_ms: Option<u64>, now: u64) -> bool {
        self.counts.is_none()
            && asked_ms.is_none_or(|at| now.saturating_sub(at) >= COUNTS_REQUEST_EVERY_MS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DI2: u8 = device_type::SHIFTING_DI2;
    const ANT: u8 = device_type::SHIFTING;

    fn position(
        front: Option<u8>,
        rear: Option<u8>,
        counts: Option<Counts>,
        battery: Option<u8>,
    ) -> Report {
        Report::Position {
            front,
            rear,
            counts,
            battery_percent: battery,
        }
    }

    #[test]
    fn di2_page_0_names_the_gears_from_one_and_the_battery() {
        let data = [0x00, 0xff, 2, 7, 85, 0xff, 0xff, 0xff];
        assert_eq!(
            Report::decode(DI2, data),
            Some(position(Some(2), Some(7), None, Some(85)))
        );
    }

    #[test]
    fn di2_gear_zero_or_past_a_real_drivetrain_is_unknown() {
        for (front, rear) in [(0, 0), (4, 14), (0xff, 0xff)] {
            let data = [0x00, 0, front, rear, 101, 0, 0, 0];
            assert_eq!(
                Report::decode(DI2, data),
                Some(position(None, None, None, None)),
                "{front} {rear}"
            );
        }
        let data = [0x00, 0, 3, 13, 100, 0, 0, 0];
        assert_eq!(
            Report::decode(DI2, data),
            Some(position(Some(3), Some(13), None, Some(100)))
        );
    }

    #[test]
    fn di2_page_0x11_counts_the_gears() {
        let data = [0x11, 0xff, 2, 12, 0xff, 0xff, 0xff, 0xff];
        assert_eq!(
            Report::decode(DI2, data),
            Some(Report::Counts(Counts { front: 2, rear: 12 }))
        );
        assert_eq!(Report::decode(DI2, [0x11, 0, 0, 12, 0, 0, 0, 0]), None);
        assert_eq!(Report::decode(DI2, [0x11, 0, 2, 14, 0, 0, 0, 0]), None);
    }

    #[test]
    fn ant_page_1_counts_from_zero_below_the_totals() {
        // Front 1 of 2 and rear 7 of 12, both 0-based on the wire.
        let data = [0x01, 9, 0xff, 1 << 5 | 7, 2 << 5 | 12, 0, 0, 0];
        assert_eq!(
            Report::decode(ANT, data),
            Some(position(
                Some(2),
                Some(8),
                Some(Counts { front: 2, rear: 12 }),
                None
            ))
        );
    }

    #[test]
    fn ant_page_1_marks_all_ones_and_out_of_range_gears_unknown() {
        let invalid = [0x01, 0, 0, 0xff, 2 << 5 | 12, 0, 0, 0];
        assert_eq!(
            Report::decode(ANT, invalid),
            Some(position(
                None,
                None,
                Some(Counts { front: 2, rear: 12 }),
                None
            ))
        );
        // A gear at or past its total, and no totals at all.
        let past = [0x01, 0, 0, 2 << 5 | 12, 2 << 5 | 12, 0, 0, 0];
        assert_eq!(
            Report::decode(ANT, past),
            Some(position(
                None,
                None,
                Some(Counts { front: 2, rear: 12 }),
                None
            ))
        );
        let untold = [0x01, 0, 0, 1 << 5 | 3, 0, 0, 0, 0];
        assert_eq!(
            Report::decode(ANT, untold),
            Some(position(None, None, None, None))
        );
    }

    #[test]
    fn only_shifting_pages_of_shifting_sensors_are_reports() {
        for page in 0..=255u8 {
            let data = [page, 0, 1, 1, 1 << 5 | 1, 0, 0, 0];
            for kind in [ANT, DI2, device_type::POWER, device_type::HEART_RATE] {
                let wanted = matches!((kind, page), (ANT, 0x01) | (DI2, 0x00) | (DI2, 0x11));
                assert_eq!(
                    Report::decode(kind, data).is_some(),
                    wanted,
                    "{kind} {page:#x}"
                );
            }
        }
    }

    #[test]
    fn counts_outlive_position_reports_without_them() {
        let mut shifting = Shifting::default();
        shifting.note(Report::Counts(Counts { front: 2, rear: 12 }));
        shifting.note(position(Some(1), Some(5), None, Some(60)));
        assert_eq!(
            shifting,
            Shifting {
                front: Some(1),
                rear: Some(5),
                counts: Some(Counts { front: 2, rear: 12 }),
                battery_percent: Some(60),
            }
        );
        shifting.note(position(None, None, None, None));
        assert_eq!((shifting.front, shifting.rear), (None, None));
        assert_eq!(shifting.counts, Some(Counts { front: 2, rear: 12 }));
    }

    #[test]
    fn counts_are_asked_for_every_ten_seconds_until_they_arrive() {
        let mut shifting = Shifting::default();
        assert!(shifting.wants_counts(None, 0));
        assert!(!shifting.wants_counts(Some(1_000), 10_999));
        assert!(shifting.wants_counts(Some(1_000), 11_000));
        shifting.note(Report::Counts(Counts::new(2, 12).unwrap()));
        assert!(!shifting.wants_counts(None, 60_000));
    }
}
