//! Gear positions from electronic shifting: the ANT+ shifting profile
//! (device type 34: SRAM AXS / eTap, Magene QED, Shimano in ANT+ mode) and
//! Shimano's own Di2 stream (device type 128, a D-Fly transmitter).
//!
//! Layouts follow the c606-oss hardware notes, which read them out of the
//! stock C606 firmware (<https://github.com/HighwayStar/c606-oss/blob/main/docs/HARDWARE.md>,
//! "Electronic shifting" and "Shimano Di2"). No code is taken from it. The
//! Di2 pages are not yet checked against a 12-speed system's own packets.
//! Page 0x04 is the D-Fly button page: the archived DiHack ANT pages and a raw
//! ANT capture agree on one last-event byte per logical channel, which the ANT
//! wire sends in CH2, CH1, CH4, CH3 order. Batteries of both kinds also arrive
//! on the common page 0x52, which [`super::ant::Battery`] reads.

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
/// Di2 page 0x04: the last D-Fly button event on each channel, sent when a
/// button changes as an acknowledged message.
const DI2_BUTTONS_PAGE: u8 = 0x04;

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
    /// The last button event on each D-Fly channel.
    Buttons(Buttons),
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

/// Di2 page 0x04: each D-Fly channel's last event byte, `(event << 4) | seq`.
/// Channels are in logical D-Fly order 1 to 4; the reserved bytes are dropped.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Buttons {
    pub channels: [u8; 4],
}

impl Buttons {
    /// The ANT page puts channel 2, channel 1, channel 4 and channel 3 in
    /// bytes 1 to 4 of its payload.
    fn from_page(data: [u8; 8]) -> Self {
        Self {
            channels: [data[2], data[1], data[4], data[3]],
        }
    }
}

/// What one D-Fly event byte says happened on its channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ButtonKind {
    /// Release after a long or held press.
    Release,
    Short,
    /// Start of a long press, sent while the button is still held.
    LongStart,
    /// A held long press; it repeats about once a second.
    Held,
    Double,
}

impl ButtonKind {
    /// The high nibble of an event byte. 0xF is idle and 0x5 to 0xE are
    /// undocumented, so neither yields an event.
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte >> 4 {
            0x0 => Some(Self::Release),
            0x1 => Some(Self::Short),
            0x2 => Some(Self::LongStart),
            0x3 => Some(Self::Held),
            0x4 => Some(Self::Double),
            _ => None,
        }
    }
}

/// One channel event from a D-Fly button page.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ButtonEvent {
    /// D-Fly channel 1 to 4; E-Tube assigns physical buttons to channels.
    pub channel: u8,
    pub kind: ButtonKind,
}

/// The channel events a page produced, at most one per channel.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ButtonEvents {
    events: [Option<ButtonEvent>; 4],
}

impl ButtonEvents {
    pub fn iter(&self) -> impl Iterator<Item = ButtonEvent> + '_ {
        self.events.iter().flatten().copied()
    }

    pub const fn is_empty(&self) -> bool {
        matches!(self.events, [None, None, None, None])
    }
}

/// The last event byte each D-Fly channel sent. The first page of a session
/// seeds the baseline without firing, as a reconnect repeats the last event;
/// thereafter only a changed byte is a new event. Reset it when the ANT
/// session restarts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ButtonWatch {
    last: Option<[u8; 4]>,
}

impl ButtonWatch {
    pub const fn new() -> Self {
        Self { last: None }
    }

    pub fn reset(&mut self) {
        self.last = None;
    }

    pub fn note(&mut self, buttons: Buttons) -> ButtonEvents {
        let mut events = ButtonEvents::default();
        let Some(previous) = self.last.replace(buttons.channels) else {
            return events;
        };
        for (index, (was, now)) in previous.iter().zip(buttons.channels).enumerate() {
            if *was == now {
                continue;
            }
            if let Some(kind) = ButtonKind::from_byte(now) {
                events.events[index] = Some(ButtonEvent {
                    channel: index as u8 + 1,
                    kind,
                });
            }
        }
        events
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
            (device_type::SHIFTING_DI2, DI2_BUTTONS_PAGE) => {
                Some(Self::Buttons(Buttons::from_page(data)))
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
            Report::Buttons(_) => {}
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
    use std::vec::Vec;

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
                let wanted = matches!(
                    (kind, page),
                    (ANT, 0x01) | (DI2, 0x00) | (DI2, 0x11) | (DI2, 0x04)
                );
                assert_eq!(
                    Report::decode(kind, data).is_some(),
                    wanted,
                    "{kind} {page:#x}"
                );
            }
        }
    }

    fn note_page(watch: &mut ButtonWatch, data: [u8; 8]) -> Vec<(u8, ButtonKind)> {
        let Some(Report::Buttons(buttons)) = Report::decode(DI2, data) else {
            panic!("not a button page: {data:?}");
        };
        watch
            .note(buttons)
            .iter()
            .map(|event| (event.channel, event.kind))
            .collect()
    }

    #[test]
    fn di2_page_0x04_puts_the_ant_channel_order_into_logical_order() {
        // ANT wire: page, CH2, CH1, CH4, CH3, three reserved bytes.
        let data = [0x04, 0x12, 0x23, 0x34, 0x45, 0xff, 0xff, 0xff];
        assert_eq!(
            Report::decode(DI2, data),
            Some(Report::Buttons(Buttons {
                channels: [0x23, 0x12, 0x45, 0x34],
            }))
        );
    }

    #[test]
    fn dfly_event_nibbles_name_known_events_and_ignore_the_rest() {
        assert_eq!(ButtonKind::from_byte(0x0f), Some(ButtonKind::Release));
        assert_eq!(ButtonKind::from_byte(0x10), Some(ButtonKind::Short));
        assert_eq!(ButtonKind::from_byte(0x2a), Some(ButtonKind::LongStart));
        assert_eq!(ButtonKind::from_byte(0x3b), Some(ButtonKind::Held));
        assert_eq!(ButtonKind::from_byte(0x4c), Some(ButtonKind::Double));
        for byte in [0x50, 0x5f, 0xe7, 0xf0, 0xff] {
            assert_eq!(ButtonKind::from_byte(byte), None, "{byte:#x}");
        }
    }

    #[test]
    fn a_dfly_long_press_starts_holds_and_releases() {
        let mut watch = ButtonWatch::new();
        assert!(note_page(&mut watch, [0x04, 0xf0, 0xf0, 0xf0, 0xf0, 0xff, 0xff, 0xff]).is_empty());
        assert_eq!(
            note_page(&mut watch, [0x04, 0xf0, 0x22, 0xf0, 0xf0, 0xff, 0xff, 0xff]),
            [(1, ButtonKind::LongStart)]
        );
        assert_eq!(
            note_page(&mut watch, [0x04, 0xf0, 0x33, 0xf0, 0xf0, 0xff, 0xff, 0xff]),
            [(1, ButtonKind::Held)]
        );
        assert_eq!(
            note_page(&mut watch, [0x04, 0xf0, 0x04, 0xf0, 0xf0, 0xff, 0xff, 0xff]),
            [(1, ButtonKind::Release)]
        );
    }

    #[test]
    fn the_recorded_dfly_block_reports_left_right_short_long_and_double() {
        let mut watch = ButtonWatch::new();
        // Raw acknowledged frames from the 2019 capture, 528.547 to 548.563 s.
        let pages = [
            ([0x04, 0x07, 0x19, 0xf0, 0xf0, 0xff, 0xff, 0xff], None),
            (
                [0x04, 0x18, 0x19, 0xf0, 0xf0, 0xff, 0xff, 0xff],
                Some((2, ButtonKind::Short)),
            ),
            (
                [0x04, 0x18, 0x2a, 0xf0, 0xf0, 0xff, 0xff, 0xff],
                Some((1, ButtonKind::LongStart)),
            ),
            (
                [0x04, 0x18, 0x0b, 0xf0, 0xf0, 0xff, 0xff, 0xff],
                Some((1, ButtonKind::Release)),
            ),
            (
                [0x04, 0x29, 0x0b, 0xf0, 0xf0, 0xff, 0xff, 0xff],
                Some((2, ButtonKind::LongStart)),
            ),
            (
                [0x04, 0x0a, 0x0b, 0xf0, 0xf0, 0xff, 0xff, 0xff],
                Some((2, ButtonKind::Release)),
            ),
            (
                [0x04, 0x0a, 0x4c, 0xf0, 0xf0, 0xff, 0xff, 0xff],
                Some((1, ButtonKind::Double)),
            ),
            (
                [0x04, 0x4b, 0x4c, 0xf0, 0xf0, 0xff, 0xff, 0xff],
                Some((2, ButtonKind::Double)),
            ),
        ];
        for (index, (data, wanted)) in pages.into_iter().enumerate() {
            let got = note_page(&mut watch, data);
            assert_eq!(got, wanted.into_iter().collect::<Vec<_>>(), "page {index}");
        }
    }

    #[test]
    fn unchanged_dfly_bytes_do_not_fire_and_idle_is_quiet() {
        let mut watch = ButtonWatch::new();
        let idle = [0x04, 0xf0, 0xf0, 0xf0, 0xf0, 0xff, 0xff, 0xff];
        assert!(note_page(&mut watch, idle).is_empty());
        let left = [0x04, 0xf0, 0x11, 0xf0, 0xf0, 0xff, 0xff, 0xff];
        assert_eq!(note_page(&mut watch, left), [(1, ButtonKind::Short)]);
        assert!(
            note_page(&mut watch, left).is_empty(),
            "a retry repeats the byte"
        );
        // An undocumented type advances the baseline without an event.
        let unknown = [0x04, 0xf0, 0x5a, 0xf0, 0xf0, 0xff, 0xff, 0xff];
        assert!(note_page(&mut watch, unknown).is_empty());
        assert!(note_page(&mut watch, unknown).is_empty());
        // Idle is not an event either.
        assert!(note_page(&mut watch, idle).is_empty());
        assert!(note_page(&mut watch, idle).is_empty());
        assert_eq!(note_page(&mut watch, left), [(1, ButtonKind::Short)]);
    }

    #[test]
    fn dfly_channels_three_and_four_follow_the_ant_order_and_fire_together() {
        let mut watch = ButtonWatch::new();
        let idle = [0x04, 0xf0, 0xf0, 0xf0, 0xf0, 0xff, 0xff, 0xff];
        assert!(note_page(&mut watch, idle).is_empty());
        // Byte 3 is CH4 and byte 4 is CH3 in ANT's payload order.
        assert_eq!(
            note_page(&mut watch, [0x04, 0xf0, 0xf0, 0x11, 0x2a, 0xff, 0xff, 0xff]),
            [(3, ButtonKind::LongStart), (4, ButtonKind::Short)]
        );
    }

    #[test]
    fn dfly_counters_wrap_at_the_nibble_and_two_channels_can_change_together() {
        let mut watch = ButtonWatch::new();
        let seed = [0x04, 0x3e, 0x4e, 0xf0, 0xf0, 0xff, 0xff, 0xff];
        assert!(note_page(&mut watch, seed).is_empty());
        assert_eq!(
            note_page(&mut watch, [0x04, 0x3f, 0x4f, 0xf0, 0xf0, 0xff, 0xff, 0xff]),
            [(1, ButtonKind::Double), (2, ButtonKind::Held)]
        );
        // 0x4F -> 0x20 and 0x3F -> 0x00 wrap both the event and the sequence.
        assert_eq!(
            note_page(&mut watch, [0x04, 0x00, 0x20, 0xf0, 0xf0, 0xff, 0xff, 0xff]),
            [(1, ButtonKind::LongStart), (2, ButtonKind::Release)]
        );
    }

    #[test]
    fn a_reconnect_seeds_the_dfly_channels_without_firing() {
        let mut watch = ButtonWatch::new();
        let seed = [0x04, 0x0a, 0xf0, 0xf0, 0xf0, 0xff, 0xff, 0xff];
        assert!(note_page(&mut watch, seed).is_empty());
        let page = [0x04, 0x0a, 0x4c, 0xf0, 0xf0, 0xff, 0xff, 0xff];
        assert_eq!(note_page(&mut watch, page), [(1, ButtonKind::Double)]);
        watch.reset();
        assert!(
            note_page(&mut watch, page).is_empty(),
            "the repeated event seeds"
        );
        assert!(note_page(&mut watch, page).is_empty());
        assert_eq!(
            note_page(&mut watch, [0x04, 0x1b, 0x4c, 0xf0, 0xf0, 0xff, 0xff, 0xff]),
            [(2, ButtonKind::Short)]
        );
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
