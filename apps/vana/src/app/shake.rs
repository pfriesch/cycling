//! Whether the device is being moved, from its accelerometer.
//!
//! The scale and the axes of the companion's motion reports are not
//! verified, so this looks only at how far a report turns away from the one
//! before in proportion to its own size, which at rest is gravity's. A device
//! lying still repeats itself; one on a moving bike, in a hand or in a bag
//! does not.
use device_api::observation::Observation;
use device_api::sensors::Motion;

/// A report differs from the last by this part of its size to be a jolt.
const JOLT_PART: u32 = 8;
/// Jolts this far apart count, so one knock on the table is one.
const APART_MS: u64 = 1_000;
/// This many jolts, each within `WITHIN_MS` of the one before, are movement.
const JOLTS: u8 = 3;
const WITHIN_MS: u64 = 10_000;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Shake {
    last: Option<([i16; 3], u64)>,
    jolts: u8,
    jolt_ms: u64,
}

impl Shake {
    pub(super) const fn new() -> Self {
        Self {
            last: None,
            jolts: 0,
            jolt_ms: 0,
        }
    }

    /// Take the accelerometer's report; true while it says the device moves.
    pub(super) fn observe(&mut self, motion: Observation<Motion>, now: u64) -> bool {
        let Observation::Fresh { value, received_ms } = motion else {
            *self = Self::new();
            return false;
        };
        let before = self.last.replace((value.axes, received_ms));
        if self.jolts > 0 && now.saturating_sub(self.jolt_ms) > WITHIN_MS {
            self.jolts = 0;
        }
        if let Some((axes, at)) = before
            && at != received_ms
            && jolted(axes, value.axes)
            && (self.jolts == 0 || now.saturating_sub(self.jolt_ms) >= APART_MS)
        {
            self.jolts = self.jolts.saturating_add(1);
            self.jolt_ms = now;
        }
        self.jolts >= JOLTS
    }
}

fn jolted(before: [i16; 3], after: [i16; 3]) -> bool {
    let size: u32 = after
        .iter()
        .map(|axis| u32::from(axis.unsigned_abs()))
        .sum();
    let turned: u32 = (before.iter().zip(after))
        .map(|(before, after)| i32::from(*before).abs_diff(i32::from(after)))
        .sum();
    size > 0 && turned > size / JOLT_PART
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(shake: &mut Shake, axes: [i16; 3], now: u64) -> bool {
        let motion = Observation::Fresh {
            value: Motion { axes },
            received_ms: now,
        };
        shake.observe(motion, now)
    }

    #[test]
    fn a_device_at_rest_and_one_knock_are_not_movement() {
        for size in [512, 4_096] {
            let mut shake = Shake::new();
            for step in 0..600u64 {
                let noise = (step % 3) as i16;
                assert!(!feed(&mut shake, [noise, -noise, size + noise], step * 100));
            }
            feed(&mut shake, [size / 2, 0, size], 60_100);
            assert!(!feed(&mut shake, [0, 0, size], 60_200));
        }
    }

    #[test]
    fn jolts_that_go_on_are_movement_until_they_stop() {
        let mut shake = Shake::new();
        let mut moving = false;
        for step in 0..40u64 {
            let tilt = if step % 2 == 0 { 900 } else { -900 };
            moving = feed(&mut shake, [tilt, 0, 4_096], step * 100);
        }
        assert!(moving);
        assert!(!feed(
            &mut shake,
            [900, 0, 4_096],
            4_000 + WITHIN_MS + 1_000
        ));
    }

    #[test]
    fn a_silent_or_stale_sensor_says_nothing() {
        let mut shake = Shake::new();
        assert!(!shake.observe(Observation::Unavailable, 0));
        assert!(!feed(&mut shake, [0; 3], 1_000));
        assert!(!feed(&mut shake, [0; 3], 3_000));
    }
}
