//! A partner to ride against: an even speed the rider sets, or the ghost of
//! an earlier ride. Both say when they would have reached the distance the
//! rider has come to, and the gap is the difference.
//!
//! A ghost is the `Trail` of the last ride: when it had covered each step of
//! distance. It knows distance and not the road, so it is a fair partner on
//! the same route only. The trail halves itself as the ride grows, as the
//! elevation trace does, so it stays `POINTS` long.
//!
//! The lead changes hands once the gap passes `LEAD_S` on the other side.
//! Nothing is compared in the first `FIRST_M`.

pub const POINTS: usize = 128;
const FIRST_STEP_M: u32 = 100;
/// A shorter ride leaves no ghost.
pub const GHOST_MIN_M: u32 = 1_000;
const FIRST_M: u32 = 200;
/// A gap this large, in seconds, makes a lead.
pub const LEAD_S: i32 = 10;
/// The speeds a partner rides, in tenths of a km/h.
pub const SPEEDS: core::ops::RangeInclusive<u16> = 50..=800;
pub const TRAIL_BYTES: usize = 6 + 2 * POINTS;

/// Who the rider rides against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Partner {
    #[default]
    Off,
    /// An even speed, in tenths of a km/h.
    Speed(u16),
    LastRide,
}

impl Partner {
    pub fn valid(self) -> bool {
        match self {
            Self::Speed(tenths) => SPEEDS.contains(&tenths),
            Self::Off | Self::LastRide => true,
        }
    }
}

/// Seconds at every `step_m` of a ride, from the first step on.
#[derive(Clone, PartialEq, Eq)]
pub struct Trail {
    seconds: [u16; POINTS],
    len: u16,
    step_m: u32,
}

/// Its reach and last time: whole, it is longer than a line of state may be.
impl core::fmt::Debug for Trail {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let last = usize::from(self.len).checked_sub(1);
        out.debug_struct("Trail")
            .field("reach_m", &self.reach_m())
            .field("step_m", &self.step_m)
            .field("last_s", &last.map(|last| self.seconds[last]))
            .finish()
    }
}

impl Default for Trail {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Trail {
    pub const EMPTY: Self = Self {
        seconds: [0; POINTS],
        len: 0,
        step_m: FIRST_STEP_M,
    };

    pub fn reach_m(&self) -> u32 {
        u32::from(self.len) * self.step_m
    }

    /// The ride has come `metres` in `seconds` of recorded time.
    fn add(&mut self, metres: u32, seconds: u32) {
        while metres >= self.reach_m() + self.step_m {
            if usize::from(self.len) == POINTS {
                for index in 0..POINTS / 2 {
                    self.seconds[index] = self.seconds[index * 2 + 1];
                }
                self.seconds[POINTS / 2..].fill(0);
                self.len /= 2;
                self.step_m *= 2;
                continue;
            }
            self.seconds[usize::from(self.len)] = u16::try_from(seconds).unwrap_or(u16::MAX);
            self.len += 1;
        }
    }

    /// Milliseconds at `mm`; none past its end.
    fn ms_at(&self, mm: u64) -> Option<u64> {
        let step = u64::from(self.step_m) * 1_000;
        let index = usize::try_from(mm / step).ok()?;
        let at = |index: usize| match index {
            0 => Some(0),
            _ => {
                (index <= usize::from(self.len)).then(|| u64::from(self.seconds[index - 1]) * 1_000)
            }
        };
        let from = at(index)?;
        let into = mm % step;
        if into == 0 {
            return Some(from);
        }
        Some(from + (at(index + 1)? - from) * into / step)
    }

    /// Millimetres after `ms`, held at its end.
    fn mm_at(&self, ms: u64) -> u64 {
        let step = u64::from(self.step_m) * 1_000;
        let known = &self.seconds[..usize::from(self.len)];
        let index = known.partition_point(|&seconds| u64::from(seconds) * 1_000 <= ms);
        let Some(&next) = known.get(index) else {
            return index as u64 * step;
        };
        let from = index
            .checked_sub(1)
            .map_or(0, |last| u64::from(known[last]) * 1_000);
        let span = u64::from(next) * 1_000 - from;
        index as u64 * step + (ms - from) * step / span
    }

    pub fn encode(&self) -> [u8; TRAIL_BYTES] {
        let mut bytes = [0; TRAIL_BYTES];
        bytes[..2].copy_from_slice(&self.len.to_le_bytes());
        bytes[2..6].copy_from_slice(&self.step_m.to_le_bytes());
        for (out, seconds) in bytes[6..].as_chunks_mut().0.iter_mut().zip(self.seconds) {
            *out = seconds.to_le_bytes();
        }
        bytes
    }

    pub fn decode(bytes: &[u8; TRAIL_BYTES]) -> Option<Self> {
        let len = u16::from_le_bytes([bytes[0], bytes[1]]);
        let step_m = u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]);
        let mut seconds = [0; POINTS];
        for (seconds, raw) in seconds.iter_mut().zip(bytes[6..].as_chunks().0) {
            *seconds = u16::from_le_bytes(*raw);
        }
        let known = seconds.get(..usize::from(len))?;
        let step = step_m / FIRST_STEP_M;
        (step.is_power_of_two()
            && step_m.is_multiple_of(FIRST_STEP_M)
            && step <= 1 << 16
            && known.is_sorted()
            && seconds[usize::from(len)..].iter().all(|&rest| rest == 0))
        .then_some(Self {
            seconds,
            len,
            step_m,
        })
    }
}

/// Where the rider is against the partner: positive is ahead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gap {
    pub seconds: i32,
    pub metres: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lead {
    Ahead,
    Behind,
}

#[derive(Clone, Debug, Default)]
pub struct Pacer {
    pub partner: Partner,
    /// The last ride's trail, which `Partner::LastRide` rides.
    ghost: Trail,
    /// This ride's, the next ghost.
    trail: Trail,
    gap: Option<Gap>,
    lead: Option<Lead>,
}

impl Pacer {
    pub const fn new() -> Self {
        Self {
            partner: Partner::Off,
            ghost: Trail::EMPTY,
            trail: Trail::EMPTY,
            gap: None,
            lead: None,
        }
    }

    pub fn ghost(&self) -> &Trail {
        &self.ghost
    }

    pub fn set_ghost(&mut self, ghost: Trail) {
        self.ghost = ghost;
    }

    /// Ride against `partner` from now on, compared from the ride's start.
    pub fn set_partner(&mut self, partner: Partner) {
        self.partner = partner;
        self.gap = None;
        self.lead = None;
    }

    /// A new ride began.
    pub fn start(&mut self) {
        self.trail = Trail::EMPTY;
        self.gap = None;
        self.lead = None;
    }

    /// The ride ended; its trail is the next ghost if it is long enough.
    pub fn finish(&mut self) -> bool {
        let kept = self.trail.reach_m() >= GHOST_MIN_M;
        if kept {
            self.ghost = core::mem::take(&mut self.trail);
        }
        self.start();
        kept
    }

    /// The ride has come `distance_mm` in `active_ms`. Returns the lead when
    /// it changes hands.
    pub fn ride(&mut self, distance_mm: u64, active_ms: u64) -> Option<Lead> {
        let metres = u32::try_from(distance_mm / 1_000).unwrap_or(u32::MAX);
        let seconds = u32::try_from(active_ms / 1_000).unwrap_or(u32::MAX);
        self.trail.add(metres, seconds);
        self.gap = self.gap_at(distance_mm, active_ms);
        let gap = self.gap.filter(|_| metres >= FIRST_M)?;
        let lead = match gap.seconds {
            ahead if ahead >= LEAD_S => Lead::Ahead,
            behind if behind <= -LEAD_S => Lead::Behind,
            _ => return None,
        };
        let before = self.lead.replace(lead);
        // The first lead is no change of hands.
        (before.is_some_and(|before| before != lead)).then_some(lead)
    }

    fn gap_at(&self, distance_mm: u64, active_ms: u64) -> Option<Gap> {
        let (partner_ms, partner_mm) = match self.partner {
            Partner::Off => return None,
            Partner::Speed(tenths) => {
                let tenths = u64::from(tenths);
                // A tenth of a km/h is 1/36 of a metre a second.
                (distance_mm * 36 / tenths, active_ms * tenths / 36)
            }
            Partner::LastRide => (self.ghost.ms_at(distance_mm)?, self.ghost.mm_at(active_ms)),
        };
        let clamp = |value: i64| value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        Some(Gap {
            seconds: clamp((partner_ms as i64 - active_ms as i64) / 1_000),
            metres: clamp((distance_mm as i64 - partner_mm as i64) / 1_000),
        })
    }

    pub fn gap(&self) -> Option<Gap> {
        self.gap
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    /// Seconds `from..to` at `mm_s`, from `at`; the lead changes.
    fn ride(pacer: &mut Pacer, at: &mut (u64, u64), seconds: u64, mm_s: u64) -> Vec<Lead> {
        (0..seconds)
            .filter_map(|_| {
                at.0 += mm_s;
                at.1 += 1_000;
                pacer.ride(at.0, at.1)
            })
            .collect()
    }

    #[test]
    fn an_even_partner_is_met_at_its_speed() {
        let mut pacer = Pacer::new();
        pacer.set_partner(Partner::Speed(360));
        let mut at = (0, 0);
        assert!(ride(&mut pacer, &mut at, 100, 10_000).is_empty());
        assert_eq!(pacer.gap(), Some(Gap::default()));
        ride(&mut pacer, &mut at, 100, 12_000);
        assert_eq!(
            pacer.gap(),
            Some(Gap {
                seconds: 20,
                metres: 200
            })
        );
    }

    #[test]
    fn the_lead_changes_hands_once_past_the_band() {
        let mut pacer = Pacer::new();
        pacer.set_partner(Partner::Speed(360));
        let mut at = (0, 0);
        assert!(ride(&mut pacer, &mut at, 100, 12_000).is_empty());
        let lost = ride(&mut pacer, &mut at, 100, 5_000);
        assert_eq!(lost, [Lead::Behind]);
        let won = ride(&mut pacer, &mut at, 200, 15_000);
        assert_eq!(won, [Lead::Ahead]);
    }

    #[test]
    fn a_ghost_rides_as_the_last_ride_did_however_long() {
        for minutes in [10, 60, 600] {
            let mut pacer = Pacer::new();
            pacer.start();
            let mut at = (0, 0);
            ride(&mut pacer, &mut at, minutes * 30, 5_000);
            ride(&mut pacer, &mut at, minutes * 30, 10_000);
            let whole = at;
            assert!(pacer.finish());
            pacer.set_partner(Partner::LastRide);
            let mut at = (0, 0);
            ride(&mut pacer, &mut at, minutes * 30, 5_000);
            let gap = pacer.gap().unwrap();
            // Within the bend a trail step rounds off.
            let step = pacer.ghost().step_m as i32;
            assert!(gap.seconds.abs() <= 2 + step / 5, "{minutes} {gap:?}");
            ride(&mut pacer, &mut at, minutes * 20, 10_000);
            let gap = pacer.gap().unwrap();
            assert!(gap.seconds.abs() <= 2 && gap.metres.abs() <= 20, "{gap:?}");
            ride(&mut pacer, &mut at, minutes * 30, 10_000);
            assert!(at.0 > whole.0);
            assert_eq!(pacer.gap(), None, "past the ghost's end");
        }
    }

    #[test]
    fn a_short_ride_keeps_the_ghost_before_it() {
        let mut pacer = Pacer::new();
        ride(&mut pacer, &mut (0, 0), 600, 5_000);
        assert!(pacer.finish());
        let ghost = pacer.ghost().clone();
        ride(&mut pacer, &mut (0, 0), 60, 5_000);
        assert!(!pacer.finish());
        assert_eq!(*pacer.ghost(), ghost);
    }

    #[test]
    fn a_stop_shows_in_the_ghost_and_never_divides_by_zero() {
        let mut pacer = Pacer::new();
        let mut at = (0, 0);
        ride(&mut pacer, &mut at, 200, 5_000);
        // A jump of a kilometre in one second fills steps with one time.
        at.0 += 1_000_000;
        ride(&mut pacer, &mut at, 200, 5_000);
        assert!(pacer.finish());
        pacer.set_partner(Partner::LastRide);
        ride(&mut pacer, &mut (0, 0), 400, 5_000);
        assert!(pacer.gap().is_some());
    }

    #[test]
    fn trails_round_trip_and_damage_is_refused() {
        let mut pacer = Pacer::new();
        ride(&mut pacer, &mut (0, 0), 5_000, 8_000);
        assert!(pacer.finish());
        let bytes = pacer.ghost().encode();
        assert_eq!(Trail::decode(&bytes).as_ref(), Some(pacer.ghost()));
        assert_eq!(Trail::decode(&Trail::EMPTY.encode()), Some(Trail::EMPTY));
        for (at, value) in [(0, 200), (2, 99), (6, 255), (7, 255), (TRAIL_BYTES - 1, 1)] {
            let mut damaged = bytes;
            damaged[at] = value;
            assert_eq!(Trail::decode(&damaged), None, "{at}");
        }
    }
}
