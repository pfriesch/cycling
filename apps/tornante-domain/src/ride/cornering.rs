//! How far the bike leans and how hard it brakes.
//!
//! **Lean.** In a steady corner a bike leans until its weight and the
//! cornering force line up with the frame, so an accelerometer on it feels
//! no sideways pull and cannot tell the lean. The lean follows from speed
//! and turning instead: `tan(lean) = speed * turn rate / g`. The turn rate
//! comes from the course between GPS fixes. The companion's second motion
//! stream takes over once it has proved itself a gyroscope: over real
//! corners it must follow the GPS turn rate, which also gives its sign and
//! scale.
//!
//! **Braking.** Forward is not known either. Whenever the speed changes, the
//! level part of what the accelerometer feels points along the road, so
//! `Along` learns the way forward from those moments. Until it has, braking
//! comes from the change in speed, which is slower and misses short grabs.
use crate::ride::geo::{east_per_e7, metres};
use crate::sensors::motion::{Felt, Vector, dot, length, plus, scaled};
use firmware_services::why;
use libm::{atan2f, atanf, sqrtf};

const G_MM_S2: f32 = 9_806.65;
/// Motion readings are averaged over this long, so a bump is not braking.
const BOX_MS: u64 = 250;
/// Motion older than this no longer describes the bike.
const FRESH_MS: u64 = 1_000;
/// Below this speed a lean from turning means nothing: 7.2 km/h.
const LEAN_FROM_MM_S: u32 = 2_000;
/// A course needs this much road between its two fixes.
const COURSE_M: f32 = 3.0;
/// A tighter turn than this at speed is a GPS jump.
const MAX_TURN_DPS: f32 = 90.0;
/// Fixes further apart than this give no turn rate.
const MAX_FIX_GAP_MS: u64 = 3_000;
/// The bike leans no further on a road.
const MAX_LEAN: f32 = 60.0;

/// The change in speed that shows the way forward, in g.
const TELLING_G: f32 = 0.05;
/// Turning that tests the second stream, in degrees a second.
const TELLING_DPS: f32 = 6.0;
/// Each second's evidence outweighs one this many seconds back by e.
const MEMORY_S: f32 = 600.0;
/// How well two readings must agree: the cosine between them.
const AGREES: f32 = 0.7;

/// A corner counts from this lean and ends below half of it.
const CORNER_DEG: i8 = 12;
/// Braking counts as hard from here, and ends below half of it.
const HARD_BRAKE: i8 = -30;

/// One second of riding. Each holds that second's strongest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Handling {
    /// Degrees; right is positive.
    pub lean_deg: Option<i8>,
    /// Hundredths of a g along the road; braking is negative.
    pub accel_cg: Option<i8>,
}

impl Handling {
    pub const NONE: Self = Self {
        lean_deg: None,
        accel_cg: None,
    };
}

/// A ride's corners and braking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Degrees, both positive.
    pub max_left_deg: u8,
    pub max_right_deg: u8,
    /// Hundredths of a g, both positive.
    pub max_brake_cg: u8,
    pub max_push_cg: u8,
    pub corners: u16,
    pub hard_brakes: u16,
    cornering: bool,
    braking: bool,
}

impl Tally {
    pub const fn new() -> Self {
        Self {
            max_left_deg: 0,
            max_right_deg: 0,
            max_brake_cg: 0,
            max_push_cg: 0,
            corners: 0,
            hard_brakes: 0,
            cornering: false,
            braking: false,
        }
    }

    pub fn add(&mut self, second: Handling) {
        if let Some(lean) = second.lean_deg {
            if lean < 0 {
                self.max_left_deg = self.max_left_deg.max(lean.unsigned_abs());
            } else {
                self.max_right_deg = self.max_right_deg.max(lean.unsigned_abs());
            }
            let from = if self.cornering {
                CORNER_DEG / 2
            } else {
                CORNER_DEG
            };
            let cornering = lean.unsigned_abs() >= from.unsigned_abs();
            self.corners += u16::from(cornering && !self.cornering);
            self.cornering = cornering;
        }
        if let Some(accel) = second.accel_cg {
            if accel < 0 {
                self.max_brake_cg = self.max_brake_cg.max(accel.unsigned_abs());
            } else {
                self.max_push_cg = self.max_push_cg.max(accel.unsigned_abs());
            }
            let from = if self.braking {
                HARD_BRAKE / 2
            } else {
                HARD_BRAKE
            };
            let braking = accel <= from;
            self.hard_brakes += u16::from(braking && !self.braking);
            self.braking = braking;
        }
    }
}

/// How well a motion reading follows a reference, over the seconds that
/// tell.
#[derive(Clone, Copy, Debug)]
struct Agreement {
    product: Vector,
    reference: f32,
    reading: f32,
}

impl Agreement {
    const NONE: Self = Self {
        product: [0.0; 3],
        reference: 0.0,
        reading: 0.0,
    };

    fn add(&mut self, reading: Vector, reference: f32) {
        let keep = 1.0 - 1.0 / MEMORY_S;
        self.product = plus(scaled(self.product, keep), scaled(reading, reference));
        self.reference = self.reference * keep + reference * reference;
        self.reading = self.reading * keep + dot(reading, reading);
    }

    /// The cosine between the two, and the reading for each unit of the
    /// reference.
    fn fit(&self) -> (f32, f32) {
        let product = length(self.product);
        let both = sqrtf(self.reference * self.reading);
        if both <= 0.0 {
            return (0.0, 0.0);
        }
        (product / both, product / self.reference)
    }
}

/// The mean of a stream over one box, and the strongest box since the last
/// second.
#[derive(Clone, Copy, Debug)]
struct Boxed {
    sum: Vector,
    count: u16,
    since_ms: u64,
    /// The boxes finished in this second.
    boxes: [Vector; 8],
    filled: u8,
    last_ms: Option<u64>,
}

impl Boxed {
    const EMPTY: Self = Self {
        sum: [0.0; 3],
        count: 0,
        since_ms: 0,
        boxes: [[0.0; 3]; 8],
        filled: 0,
        last_ms: None,
    };

    fn add(&mut self, value: Vector, at_ms: u64) {
        if self.count > 0 && at_ms.saturating_sub(self.since_ms) >= BOX_MS {
            self.close();
        }
        if self.count == 0 {
            self.since_ms = at_ms;
            self.sum = [0.0; 3];
        }
        self.sum = plus(self.sum, value);
        self.count = self.count.saturating_add(1);
        self.last_ms = Some(at_ms);
    }

    fn close(&mut self) {
        if self.count > 0 && usize::from(self.filled) < self.boxes.len() {
            self.boxes[usize::from(self.filled)] = scaled(self.sum, 1.0 / f32::from(self.count));
            self.filled += 1;
        }
        self.count = 0;
    }

    fn mean(&self) -> Option<Vector> {
        let boxes = &self.boxes[..usize::from(self.filled)];
        (!boxes.is_empty()).then(|| {
            let sum = boxes.iter().fold([0.0; 3], |sum, value| plus(sum, *value));
            scaled(sum, 1.0 / boxes.len() as f32)
        })
    }

    fn strongest(&self, along: impl Fn(Vector) -> f32) -> Option<f32> {
        self.boxes[..usize::from(self.filled)]
            .iter()
            .map(|value| along(*value))
            .max_by(|a, b| a.abs().total_cmp(&b.abs()))
    }

    fn fresh(&self, now: u64) -> bool {
        self.last_ms
            .is_some_and(|last| now.saturating_sub(last) <= FRESH_MS)
    }
}

#[derive(Clone, Copy, Debug)]
struct Fix {
    at_ms: u64,
    location_e7: (i32, i32),
}

/// The turn rate from GPS fixes.
#[derive(Clone, Copy, Debug)]
struct Course {
    from: Option<Fix>,
    /// Degrees clockwise from north, and when.
    heading: Option<(f32, u64)>,
    turn_dps: Option<(f32, u64)>,
    /// The turn rate held since the fix before, so readings that lag or
    /// average differently still describe the same turn.
    held: bool,
}

impl Course {
    const UNKNOWN: Self = Self {
        from: None,
        heading: None,
        turn_dps: None,
        held: false,
    };

    fn fix(&mut self, fix: Fix) {
        let Some(from) = self.from else {
            self.from = Some(fix);
            return;
        };
        let gap_ms = fix.at_ms.saturating_sub(from.at_ms);
        if gap_ms == 0 {
            return;
        }
        if gap_ms > MAX_FIX_GAP_MS {
            *self = Self {
                from: Some(fix),
                ..Self::UNKNOWN
            };
            return;
        }
        let step = metres(
            from.location_e7,
            fix.location_e7,
            east_per_e7(from.location_e7.0),
        );
        if sqrtf(step.0 * step.0 + step.1 * step.1) < COURSE_M {
            return;
        }
        // A chord points the way the bike went halfway along it.
        let at_ms = from.at_ms + gap_ms / 2;
        let heading = atan2f(step.0, step.1).to_degrees();
        if let Some((before, then_ms)) = self.heading {
            let turned = (heading - before + 540.0) % 360.0 - 180.0;
            let seconds = at_ms.saturating_sub(then_ms) as f32 / 1000.0;
            let rate = turned / seconds.max(0.1);
            self.held = self
                .turn_dps
                .is_some_and(|(last, _)| (rate - last).abs() <= 0.25 * rate.abs());
            self.turn_dps = (rate.abs() <= MAX_TURN_DPS).then_some((rate, fix.at_ms));
        }
        self.heading = Some((heading, at_ms));
        self.from = Some(fix);
    }

    fn turn(&self, now: u64) -> Option<f32> {
        self.turn_dps
            .filter(|(_, at)| now.saturating_sub(*at) <= MAX_FIX_GAP_MS)
            .map(|(rate, _)| rate)
    }
}

/// Seconds of each reading kept, so the slower speed and GPS readings meet
/// the motion of the same moment.
const PAST: usize = 3;

#[derive(Clone, Copy, Debug)]
pub struct Cornering {
    level: Boxed,
    turning: Boxed,
    /// The last seconds' mean level motion and turning, newest first.
    level_past: [Option<Vector>; PAST],
    turning_past: [Option<f32>; PAST],
    along: Agreement,
    gyro: Agreement,
    /// What the second stream reads while the bike stands.
    gyro_rest: Option<f32>,
    speeds: [Option<u32>; PAST],
    course: Course,
    pub now: Handling,
    pub tally: Tally,
}

state!(Cornering {
    now,
    tally,
    along,
    gyro,
    course
});

impl Default for Cornering {
    fn default() -> Self {
        Self::new()
    }
}

/// What the bike did in the last second.
#[derive(Clone, Copy, Debug)]
pub struct Second {
    pub now: u64,
    pub speed_mm_s: Option<u32>,
    /// The latest fix and when it came.
    pub fix: Option<(u64, (i32, i32))>,
    /// The ride records, so this second counts.
    pub counts: bool,
}

impl Cornering {
    pub const fn new() -> Self {
        Self {
            level: Boxed::EMPTY,
            turning: Boxed::EMPTY,
            level_past: [None; PAST],
            turning_past: [None; PAST],
            along: Agreement::NONE,
            gyro: Agreement::NONE,
            gyro_rest: None,
            speeds: [None; PAST],
            course: Course::UNKNOWN,
            now: Handling::NONE,
            tally: Tally::new(),
        }
    }

    pub fn felt(&mut self, felt: &Felt) {
        self.level.add(felt.level_g, felt.at_ms);
    }

    pub fn turned(&mut self, dps: f32, at_ms: u64) {
        self.turning.add([dps, 0.0, 0.0], at_ms);
    }

    /// The speed holds: what the motion sensor feels on average is gravity.
    pub fn steady(&self) -> bool {
        self.along_road().is_none_or(|g| g.abs() < TELLING_G)
    }

    /// The way forward along the sensor's axes.
    pub fn forward(&self) -> Option<Vector> {
        let (cosine, gain) = self.along.fit();
        // The reading and the reference are both g, so they must agree.
        let known = self.along.reference >= 0.05 && cosine >= AGREES && (0.5..=2.0).contains(&gain);
        known.then(|| scaled(self.along.product, 1.0 / length(self.along.product)))
    }

    /// Degrees a second to the right for each one the second stream reads.
    pub fn gyro_scale(&self) -> Option<f32> {
        let (cosine, gain) = self.gyro.fit();
        let known =
            self.gyro.reference >= 3_000.0 && cosine >= AGREES && (0.05..=20.0).contains(&gain);
        known.then(|| self.gyro.product[0].signum() / gain)
    }

    /// The change in speed over the last two seconds, in g.
    fn along_road(&self) -> Option<f32> {
        let [Some(now), _, Some(before)] = self.speeds else {
            return None;
        };
        Some((now as f32 - before as f32) / 2.0 / G_MM_S2)
    }

    pub fn second(&mut self, second: Second) -> Handling {
        self.level.close();
        self.turning.close();
        self.speeds.rotate_right(1);
        self.speeds[0] = second.speed_mm_s;
        self.level_past.rotate_right(1);
        self.level_past[0] = self.level.mean();
        self.turning_past.rotate_right(1);
        self.turning_past[0] = self.turning.mean().map(|[dps, ..]| dps);
        if let Some((at_ms, location_e7)) = second.fix {
            self.course.fix(Fix { at_ms, location_e7 });
        } else {
            self.course = Course::UNKNOWN;
        }
        self.learn(second);
        let handling = Handling {
            lean_deg: self.lean(second),
            accel_cg: self.accel(second.now),
        };
        self.level.filled = 0;
        self.turning.filled = 0;
        self.now = handling;
        if second.counts {
            self.tally.add(handling);
        }
        handling
    }

    fn learn(&mut self, second: Second) {
        if second.speed_mm_s == Some(0)
            && self.speeds.iter().all(|speed| *speed == Some(0))
            && let Some(rest) = self.turning_past[0]
        {
            let known = self.gyro_rest.unwrap_or(rest);
            self.gyro_rest = Some(known + (rest - known) / 8.0);
        }
        // The speed's change spans the last two seconds, and the sensors
        // report it late, so it meets the mean of all the seconds kept.
        let forward_before = self.forward().is_some();
        if let Some(g) = self.along_road()
            && g.abs() >= TELLING_G
            && let [Some(a), Some(b), Some(c)] = self.level_past
        {
            self.along.add(scaled(plus(plus(a, b), c), 1.0 / 3.0), g);
        }
        if !forward_before && let Some(forward) = self.forward() {
            why!("cornering.forward_learned", forward);
        }
        let gyro_before = self.gyro_scale().is_some();
        if let Some(turn) = self.course.turn(second.now)
            && turn.abs() >= TELLING_DPS
            && self.course.held
            && second.speed_mm_s.is_some_and(|v| v >= LEAN_FROM_MM_S)
            && let Some(rest) = self.gyro_rest
            && let [Some(a), Some(b), Some(c)] = self.turning_past
        {
            self.gyro.add([(a + b + c) / 3.0 - rest, 0.0, 0.0], turn);
        }
        if !gyro_before && let Some(scale) = self.gyro_scale() {
            why!("cornering.gyro_trusted", scale);
        }
    }

    fn lean(&self, second: Second) -> Option<i8> {
        let speed = second.speed_mm_s?;
        if speed < LEAN_FROM_MM_S {
            return Some(0);
        }
        let turn = self
            .gyro_scale()
            .zip(self.gyro_rest)
            .filter(|_| self.turning.fresh(second.now))
            .and_then(|(scale, rest)| self.turning.strongest(|[dps, ..]| (dps - rest) * scale))
            .or_else(|| self.course.turn(second.now))?;
        let lean = atanf(speed as f32 * turn.to_radians() / G_MM_S2).to_degrees();
        Some(libm::roundf(lean.clamp(-MAX_LEAN, MAX_LEAN)) as i8)
    }

    fn accel(&self, now: u64) -> Option<i8> {
        let g = self
            .forward()
            .filter(|_| self.level.fresh(now))
            .and_then(|forward| self.level.strongest(|level| dot(level, forward)))
            .or_else(|| self.along_road())?;
        Some(libm::roundf(g * 100.0).clamp(-126.0, 126.0) as i8)
    }
}

#[cfg(test)]
mod tests;
