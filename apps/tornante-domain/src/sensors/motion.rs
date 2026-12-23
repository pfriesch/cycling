//! Turns the onboard motion sensor's raw counts into motion the ride can
//! use, without knowing how the device is mounted.
//!
//! The C606's sensor reports raw counts: its range and the direction of its
//! axes were never established (`devices/c606/research`). Gravity settles
//! both. Averaged over seconds, the acceleration is gravity alone, so its
//! length is 1 g in counts and its direction is up. A length that fits no
//! sensor range (2 to 32 g over 16 bits) is no gravity, and nothing is felt.
//!
//! Up is the bike's own: on a steady climb it leans with the bike, and in a
//! steady corner the apparent weight still points down through the frame.
//! That is why a corner's lean cannot be read here; `ride::cornering` finds
//! it from speed and turning.
use libm::sqrtf;

pub type Vector = [f32; 3];

pub(crate) fn dot(a: Vector, b: Vector) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn length(a: Vector) -> f32 {
    sqrtf(dot(a, a))
}

pub(crate) fn scaled(a: Vector, by: f32) -> Vector {
    a.map(|axis| axis * by)
}

pub(crate) fn plus(a: Vector, b: Vector) -> Vector {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Averaging time for gravity.
const TAU_S: f32 = 8.0;
/// Evidence before gravity is trusted.
const SETTLED_S: f32 = 4.0;
/// Full-scale ranges a 16-bit accelerometer comes in.
const RANGES_G: [f32; 5] = [2.0, 4.0, 8.0, 16.0, 32.0];
/// How far 1 g may read from its range's nominal counts: a part's own error
/// plus what a moving bike leaves in the average.
const SCALE_ERROR: f32 = 0.12;
/// A longer silence says nothing about the time between two reports.
const MAX_STEP_MS: u64 = 200;
/// Counts to degrees a second, as the vendor firmware scales this stream.
const DPS_PER_COUNT: f32 = 2000.0 / 32767.0;

/// One report, with gravity taken out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Felt {
    pub at_ms: u64,
    /// Up and down, in g.
    pub vertical_g: f32,
    /// The rest, in g along the sensor's own axes.
    pub level_g: Vector,
}

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    gravity: Vector,
    evidence_s: f32,
    last_ms: Option<u64>,
}

state!(Frame = "frame");

impl Default for Frame {
    fn default() -> Self {
        Self::new()
    }
}

impl Frame {
    pub const fn new() -> Self {
        Self {
            gravity: [0.0; 3],
            evidence_s: 0.0,
            last_ms: None,
        }
    }

    /// 1 g in counts and the way up, once gravity is known.
    fn known(&self) -> Option<(f32, Vector)> {
        if self.evidence_s < SETTLED_S {
            return None;
        }
        let counts = length(self.gravity);
        RANGES_G
            .iter()
            .any(|range| (counts * range / 32768.0 - 1.0).abs() <= SCALE_ERROR)
            .then(|| (counts, scaled(self.gravity, 1.0 / counts)))
    }

    /// The way up along the sensor's axes.
    pub fn up(&self) -> Option<Vector> {
        self.known().map(|(_, up)| up)
    }

    /// 1 g in counts, for the terminal.
    pub fn counts_per_g(&self) -> Option<u32> {
        self.known().map(|(counts, _)| counts as u32)
    }

    /// Take an acceleration report. `steady` is false while the ride brakes
    /// or speeds up, which must not pass for gravity.
    pub fn accelerate(&mut self, axes: [i16; 3], at_ms: u64, steady: bool) -> Option<Felt> {
        let raw = axes.map(f32::from);
        let step_ms = self
            .last_ms
            .map_or(0, |last| at_ms.saturating_sub(last))
            .min(MAX_STEP_MS);
        self.last_ms = Some(at_ms);
        let step_s = step_ms as f32 / 1000.0;
        if self.evidence_s == 0.0 {
            self.gravity = raw;
        }
        if steady || self.evidence_s < SETTLED_S {
            self.evidence_s = (self.evidence_s + step_s).min(TAU_S);
            // A plain mean at first, then a mean that forgets.
            let share = step_s / self.evidence_s.max(step_s).max(0.001);
            let gravity = self.gravity;
            self.gravity = plus(gravity, scaled(plus(raw, scaled(gravity, -1.0)), share));
        }
        let (counts, up) = self.known()?;
        let felt = scaled(plus(raw, scaled(self.gravity, -1.0)), 1.0 / counts);
        let vertical_g = dot(felt, up);
        Some(Felt {
            at_ms,
            vertical_g,
            level_g: plus(felt, scaled(up, -vertical_g)),
        })
    }

    /// The part of a rotation report about the way up, in degrees a second
    /// by the vendor's scale. Its sign and true scale are the caller's to
    /// check: nothing here proves the second stream is a gyroscope.
    pub fn rotate(&self, axes: [i16; 3]) -> Option<f32> {
        let (_, up) = self.known()?;
        Some(dot(axes.map(f32::from), up) * DPS_PER_COUNT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(frame: &mut Frame, axes: [i16; 3], seconds: u64) -> Option<Felt> {
        (0..seconds * 50)
            .map(|tick| frame.accelerate(axes, tick * 20, true))
            .last()
            .flatten()
    }

    #[test]
    fn gravity_gives_the_scale_and_the_way_up_in_any_mounting() {
        // 8 g and 32 g ranges, the two the vendor firmware chooses between.
        for (axes, counts) in [
            ([0, 0, 4096], 4096),
            ([-4096, 0, 0], 4096),
            ([2365, -2365, 2365], 4096),
            ([0, 724, -724], 1023),
        ] {
            let mut frame = Frame::new();
            let rest = settle(&mut frame, axes, 10).expect("gravity is known");
            assert!(rest.vertical_g.abs() < 0.001 && length(rest.level_g) < 0.001);
            assert!(frame.counts_per_g().unwrap().abs_diff(counts) <= 1);
            // Twice the weight is 1 g more, straight up.
            let felt = frame
                .accelerate(axes.map(|axis| axis * 2), 10_020, false)
                .unwrap();
            assert!((felt.vertical_g - 1.0).abs() < 0.01, "{felt:?}");
            assert!(length(felt.level_g) < 0.01);
        }
    }

    #[test]
    fn a_length_that_is_no_sensor_range_is_not_gravity() {
        for axes in [[0, 0, 0], [0, 0, 100], [0, 0, 2900], [0, 0, 32767]] {
            let mut frame = Frame::new();
            assert_eq!(settle(&mut frame, axes, 20), None, "{axes:?}");
            assert_eq!(frame.counts_per_g(), None);
        }
    }

    #[test]
    fn nothing_is_felt_before_gravity_settles() {
        let mut frame = Frame::new();
        assert_eq!(settle(&mut frame, [0, 0, 4096], 3), None);
        assert_eq!(frame.rotate([0, 0, 100]), None);
    }

    #[test]
    fn braking_does_not_tilt_gravity() {
        let mut frame = Frame::new();
        settle(&mut frame, [0, 0, 4096], 10);
        let braking = [-1638, 0, 4096];
        let mut felt = None;
        for tick in 0..200 {
            felt = frame.accelerate(braking, 10_000 + tick * 20, false);
        }
        let felt = felt.unwrap();
        assert!((felt.level_g[0] + 0.4).abs() < 0.01, "{felt:?}");
    }

    #[test]
    fn rotation_counts_only_about_the_way_up() {
        let mut frame = Frame::new();
        settle(&mut frame, [0, -4096, 0], 10);
        let dps = frame.rotate([5000, -328, 5000]).unwrap();
        assert!((dps - 20.0).abs() < 0.1, "{dps}");
    }
}
