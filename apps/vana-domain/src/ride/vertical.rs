//! Vertical speed from the smoothed barometric altitude, and the descents it
//! finds. Climbs are `climb`'s, which grades them over distance; a descent
//! is about time, so it is found from how fast the altitude falls.
//!
//! The caller feeds the recorded seconds `Totals` counts, after it. Vertical
//! speed is the change over the last `WINDOW_MS`. A descent starts at the
//! highest point of the window once the altitude falls at `START_M_H`, is
//! confirmed once it has lost `CONFIRM_DM`, and ends when the altitude rises
//! `RISE_DM` above its lowest point or stops falling at `END_M_H`. It is
//! measured from its highest to its lowest point.

/// Vertical speed looks back this far.
pub const WINDOW_MS: u64 = 30_000;
/// It needs at least this much time in the window.
const WINDOW_MIN_MS: u64 = 15_000;
/// Falling this fast, in metres an hour, starts a descent.
pub const START_M_H: i32 = -400;
/// Falling no faster than this ends it.
pub const END_M_H: i32 = -100;
/// The loss that confirms a descent (20 m).
pub const CONFIRM_DM: i32 = 200;
/// A rise above the lowest point that ends a descent (5 m).
pub const RISE_DM: i32 = 50;
const POINTS: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Point {
    altitude_dm: i32,
    distance_mm: u64,
    time_ms: u64,
}

/// A finished descent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Descent {
    pub loss_dm: u32,
    pub length_mm: u64,
    pub time_ms: u64,
}

impl Descent {
    /// Metres lost in an hour, on average.
    pub fn rate_m_h(&self) -> Option<u32> {
        (self.time_ms != 0).then(|| (u64::from(self.loss_dm) * 360_000 / self.time_ms) as u32)
    }
}

#[derive(Clone, Copy, Debug)]
struct Falling {
    top: Point,
    low: Point,
}

impl Falling {
    fn loss_dm(&self) -> i32 {
        self.top.altitude_dm - self.low.altitude_dm
    }
}

#[derive(Clone, Default)]
pub struct Vertical {
    distance_mm: u64,
    time_ms: u64,
    points: heapless::Deque<Point, POINTS>,
    falling: Option<Falling>,
    descents: u16,
}

/// The window by its ends: whole, it is longer than a line of state may be.
impl core::fmt::Debug for Vertical {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        out.debug_struct("Vertical")
            .field("distance_mm", &self.distance_mm)
            .field("time_ms", &self.time_ms)
            .field("points", &self.points.len())
            .field("oldest", &self.points.front())
            .field("newest", &self.points.back())
            .field("falling", &self.falling)
            .field("descents", &self.descents)
            .finish()
    }
}

impl Vertical {
    pub const fn new() -> Self {
        Self {
            distance_mm: 0,
            time_ms: 0,
            points: heapless::Deque::new(),
            falling: None,
            descents: 0,
        }
    }

    /// Account one recorded step that ended at the smoothed `altitude_dm`;
    /// returns the descent it ended. A step without a fresh altitude drops
    /// the window: speed across a gap is not known.
    pub fn add(
        &mut self,
        elapsed_ms: u64,
        distance_mm: u64,
        altitude_dm: Option<i32>,
    ) -> Option<Descent> {
        self.distance_mm = self.distance_mm.saturating_add(distance_mm);
        self.time_ms = self.time_ms.saturating_add(elapsed_ms);
        let Some(altitude_dm) = altitude_dm else {
            self.points.clear();
            return None;
        };
        let now = Point {
            altitude_dm,
            distance_mm: self.distance_mm,
            time_ms: self.time_ms,
        };
        while self.points.is_full()
            || self
                .points
                .front()
                .is_some_and(|oldest| now.time_ms - oldest.time_ms > WINDOW_MS)
        {
            self.points.pop_front();
        }
        let _ = self.points.push_back(now);
        let speed = self.speed_m_h();
        let Some(falling) = &mut self.falling else {
            if speed.is_some_and(|speed| speed <= START_M_H) {
                let top = self.points.iter().copied();
                let top = top
                    .max_by_key(|point| (point.altitude_dm, point.time_ms))
                    .unwrap_or(now);
                self.falling = Some(Falling { top, low: now });
            }
            return None;
        };
        if altitude_dm < falling.low.altitude_dm {
            falling.low = now;
        }
        let over = altitude_dm >= falling.low.altitude_dm + RISE_DM
            || speed.is_some_and(|speed| speed > END_M_H);
        if !over {
            return None;
        }
        let ended = *falling;
        self.falling = None;
        if ended.loss_dm() < CONFIRM_DM {
            return None;
        }
        self.descents = self.descents.saturating_add(1);
        Some(Descent {
            loss_dm: ended.loss_dm() as u32,
            length_mm: ended.low.distance_mm - ended.top.distance_mm,
            time_ms: ended.low.time_ms - ended.top.time_ms,
        })
    }

    /// Metres an hour, up positive; none before `WINDOW_MIN_MS` of altitude.
    pub fn speed_m_h(&self) -> Option<i32> {
        let (from, to) = (self.points.front()?, self.points.back()?);
        let span = to.time_ms - from.time_ms;
        (span >= WINDOW_MIN_MS)
            .then(|| (i64::from(to.altitude_dm - from.altitude_dm) * 360_000 / span as i64) as i32)
    }

    /// A descent that has lost enough to count is under way.
    pub fn descending(&self) -> bool {
        self.falling
            .is_some_and(|falling| falling.loss_dm() >= CONFIRM_DM)
    }

    /// Descents finished this ride.
    pub fn descents(&self) -> u16 {
        self.descents
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    /// One-second steps of 10 m, `dm` of height each, for `seconds`.
    fn ride(vertical: &mut Vertical, at: &mut i32, seconds: u32, dm: i32) -> Vec<Descent> {
        (0..seconds)
            .filter_map(|_| {
                *at += dm;
                vertical.add(1_000, 10_000, Some(*at))
            })
            .collect()
    }

    #[test]
    fn vertical_speed_is_signed_and_needs_half_a_window() {
        let (mut vertical, mut at) = (Vertical::new(), 5_000);
        ride(&mut vertical, &mut at, 15, 2);
        assert_eq!(vertical.speed_m_h(), None);
        ride(&mut vertical, &mut at, 30, 2);
        // 0.2 m/s is 720 m/h.
        assert_eq!(vertical.speed_m_h(), Some(720));
        ride(&mut vertical, &mut at, 40, -5);
        assert_eq!(vertical.speed_m_h(), Some(-1_800));
    }

    #[test]
    fn a_descent_is_measured_from_its_top_to_its_foot() {
        let (mut vertical, mut at) = (Vertical::new(), 5_000);
        assert!(ride(&mut vertical, &mut at, 60, 0).is_empty());
        assert!(ride(&mut vertical, &mut at, 200, -5).is_empty());
        assert!(vertical.descending());
        let ended = ride(&mut vertical, &mut at, 60, 0);
        assert_eq!(
            ended,
            [Descent {
                loss_dm: 1_000,
                length_mm: 2_000_000,
                time_ms: 200_000,
            }]
        );
        assert_eq!(ended[0].rate_m_h(), Some(1_800));
        assert!(!vertical.descending());
        assert_eq!(vertical.descents(), 1);
    }

    #[test]
    fn a_climb_right_after_the_foot_ends_the_descent_at_the_foot() {
        let (mut vertical, mut at) = (Vertical::new(), 5_000);
        ride(&mut vertical, &mut at, 100, -5);
        let ended = ride(&mut vertical, &mut at, 60, 5);
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].loss_dm, 495);
    }

    #[test]
    fn a_dip_and_noise_are_no_descents() {
        let (mut vertical, mut at) = (Vertical::new(), 5_000);
        assert!(ride(&mut vertical, &mut at, 30, -5).is_empty());
        assert!(ride(&mut vertical, &mut at, 60, 0).is_empty());
        for second in 0..600 {
            let noise = [0, 3, -2, 4, -4][second % 5];
            assert_eq!(vertical.add(1_000, 8_000, Some(at + noise)), None);
        }
        assert_eq!(vertical.descents(), 0);
    }

    #[test]
    fn a_gap_forgets_the_window_but_not_the_descent() {
        let (mut vertical, mut at) = (Vertical::new(), 5_000);
        ride(&mut vertical, &mut at, 60, -5);
        assert_eq!(vertical.add(1_000, 10_000, None), None);
        assert_eq!(vertical.speed_m_h(), None);
        assert!(vertical.descending());
        ride(&mut vertical, &mut at, 60, -5);
        let ended = ride(&mut vertical, &mut at, 60, 0);
        assert_eq!(ended[0].loss_dm, 595);
    }
}
