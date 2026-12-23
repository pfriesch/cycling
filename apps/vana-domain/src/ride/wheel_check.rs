//! Checks a wheel spun by hand with the bike on a stand.
//!
//! The rider lifts the wheel that carries the speed sensor, spins it and
//! lets it run down. Two things show:
//!
//! - **Drag.** How fast the wheel slows. A brake that rubs or a tight
//!   bearing stops it early.
//! - **Shake.** How much the bike shakes once a wheel turn. The speed
//!   sensor's event times say where in its turn the wheel was at each motion
//!   report, so shaking that keeps step with the wheel adds up and every
//!   other shaking cancels out. A heavy or bent wheel shakes the bike this
//!   way. The same sum at a pace that is not the wheel's says how much of it
//!   is chance.
//!
//! This finds a wheel worth a look. It does not measure how far a rim is out
//! of true: no sensor here sees the rim, and a buckle that touches nothing
//! and weighs nothing shakes little.
//!
//! `Spin` holds the measurement and moves `Waiting`, `Running`, then `Done`
//! or `Failed`. It reads no clock and does no IO.
use crate::sensors::motion::{Felt, Vector, plus, scaled};
use libm::{cosf, sinf, sqrtf};

/// Time to spin the wheel.
const WAIT_MS: u64 = 60_000;
/// The longest run-down worth waiting for.
const RUN_MS: u64 = 120_000;
/// The wheel spins from here: about 11 km/h.
const SPUN_HZ: f32 = 1.5;
/// The measurement ends once the wheel is this slow, a third of it or less.
const SLOW_HZ: f32 = 0.7;
/// Turns needed to judge the wheel.
const MIN_TURNS: f32 = 12.0;
/// Motion reports needed for each wheel turn.
const REPORTS_PER_TURN: f32 = 4.0;
/// No count from the sensor for this long: it lost the radio or the wheel
/// stopped at once.
const SILENT_MS: u64 = 4_000;
/// A free wheel loses less than this many turns a second each second.
const DRAG_HZ_S: f32 = 0.12;
/// A shake the rider should look at, in g, and how far above chance.
const SHAKE_G: f32 = 0.02;
const ABOVE_CHANCE: f32 = 3.0;
/// The pace of the chance sum against the wheel's.
const OFF_PACE: f32 = 1.37;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The rider never spun the wheel.
    NotSpun,
    /// The sensor stopped counting while the wheel still turned.
    SensorLost,
    /// The wheel stopped before it had turned enough.
    TooShort,
    /// A ride records, so the numbers would be the road's.
    Riding,
}

/// What the run-down showed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Findings {
    /// From the fastest turn to the end of the measurement.
    pub run_ms: u32,
    /// Speed lost, in thousandths of a turn a second each second.
    pub drag_mhz_s: u16,
    /// Shaking in step with the wheel, in thousandths of a g; none when the
    /// motion sensor is silent or too slow.
    pub shake_mg: Option<u16>,
    /// The part of it chance explains.
    pub chance_mg: Option<u16>,
}

impl Findings {
    pub fn drags(&self) -> bool {
        f32::from(self.drag_mhz_s) >= DRAG_HZ_S * 1000.0
    }

    pub fn shakes(&self) -> bool {
        self.shake_mg
            .zip(self.chance_mg)
            .is_some_and(|(shake, chance)| {
                f32::from(shake) >= SHAKE_G * 1000.0
                    && f32::from(shake) >= ABOVE_CHANCE * f32::from(chance)
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Waiting,
    Running,
    Done(Findings),
    Failed(Failure),
}

/// The speed sensor's page: when its last count was, in 1/1024 s, and the
/// count. Both wrap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    pub event_time: u16,
    pub count: u16,
    pub received_ms: u64,
}

/// The sum of the shaking in step with a pace.
#[derive(Clone, Copy, Debug)]
struct InStep {
    cos: Vector,
    sin: Vector,
}

impl InStep {
    const NONE: Self = Self {
        cos: [0.0; 3],
        sin: [0.0; 3],
    };

    fn add(&mut self, shake: Vector, turns: f32) {
        let angle = core::f32::consts::TAU * (turns - libm::floorf(turns));
        self.cos = plus(self.cos, scaled(shake, cosf(angle)));
        self.sin = plus(self.sin, scaled(shake, sinf(angle)));
    }

    /// The swing's size along its strongest axis.
    fn size(&self, reports: u32) -> f32 {
        let mut most = 0.0f32;
        for axis in 0..3 {
            let (cos, sin) = (self.cos[axis], self.sin[axis]);
            most = most.max(sqrtf(cos * cos + sin * sin));
        }
        2.0 * most / reports.max(1) as f32
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Spin {
    phase: Phase,
    since_ms: u64,
    last: Option<Count>,
    /// The sensor's clock, unwrapped, and how far this clock is ahead of it:
    /// the smallest delay any page had.
    event_ms: f64,
    ahead_ms: Option<f64>,
    /// Turns since the wheel was spun.
    turns: f32,
    /// Turns a second at the last count.
    hz: f32,
    fastest: (f32, u64),
    counted_ms: u64,
    reports: u32,
    wheel: InStep,
    chance: InStep,
}

state!(Spin = "spin");

impl Spin {
    pub const fn new(now: u64) -> Self {
        Self {
            phase: Phase::Waiting,
            since_ms: now,
            last: None,
            event_ms: 0.0,
            ahead_ms: None,
            turns: 0.0,
            hz: 0.0,
            fastest: (0.0, 0),
            counted_ms: now,
            reports: 0,
            wheel: InStep::NONE,
            chance: InStep::NONE,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Turns a second at the last count, for the rider to see the spin.
    pub fn turning_hz(&self) -> f32 {
        self.hz
    }

    pub fn active(&self) -> bool {
        matches!(self.phase, Phase::Waiting | Phase::Running)
    }

    /// Take a page of the speed sensor.
    pub fn count(&mut self, count: Count) {
        if !self.active() {
            return;
        }
        let Some(last) = self.last.replace(count) else {
            return;
        };
        let turned = count.count.wrapping_sub(last.count);
        let took_ms = f64::from(count.event_time.wrapping_sub(last.event_time)) * 1000.0 / 1024.0;
        if turned == 0 || took_ms == 0.0 {
            return;
        }
        self.event_ms += took_ms;
        let ahead_ms = count.received_ms as f64 - self.event_ms;
        self.ahead_ms = Some(self.ahead_ms.map_or(ahead_ms, |least| least.min(ahead_ms)));
        self.counted_ms = count.received_ms;
        let hz = f32::from(turned) * 1000.0 / took_ms as f32;
        // The first count after a rest spans the rest.
        self.hz = hz;
        match self.phase {
            Phase::Waiting if hz >= SPUN_HZ => {
                self.phase = Phase::Running;
                self.since_ms = count.received_ms;
                self.fastest = (hz, count.received_ms);
            }
            Phase::Running => {
                self.turns += f32::from(turned);
                if hz > self.fastest.0 {
                    // Still being spun: the hand on the wheel is no shake.
                    self.fastest = (hz, count.received_ms);
                    self.restart();
                } else if hz <= SLOW_HZ.min(self.fastest.0 / 2.0) {
                    self.finish(count.received_ms);
                }
            }
            _ => {}
        }
    }

    fn restart(&mut self) {
        self.turns = 0.0;
        self.reports = 0;
        self.wheel = InStep::NONE;
        self.chance = InStep::NONE;
    }

    pub fn felt(&mut self, felt: &Felt, up: Vector) {
        let (Phase::Running, Some(ahead_ms)) = (self.phase, self.ahead_ms) else {
            return;
        };
        let since_count_s = (felt.at_ms as f64 - ahead_ms - self.event_ms) as f32 / 1000.0;
        let turns = self.turns + self.hz * since_count_s;
        let shake = plus(felt.level_g, scaled(up, felt.vertical_g));
        self.wheel.add(shake, turns);
        self.chance.add(shake, turns * OFF_PACE);
        self.reports += 1;
    }

    /// Time passed. `riding` ends the check: the numbers would be the road's.
    pub fn tick(&mut self, now: u64, riding: bool) {
        if !self.active() {
            return;
        }
        if riding {
            self.phase = Phase::Failed(Failure::Riding);
            return;
        }
        match self.phase {
            Phase::Waiting if now.saturating_sub(self.since_ms) >= WAIT_MS => {
                self.phase = Phase::Failed(Failure::NotSpun);
            }
            Phase::Running if now.saturating_sub(self.counted_ms) >= SILENT_MS => {
                // A wheel this slow stopped; a fast one lost its sensor.
                if self.hz <= SPUN_HZ {
                    self.finish(self.counted_ms);
                } else {
                    self.phase = Phase::Failed(Failure::SensorLost);
                }
            }
            Phase::Running if now.saturating_sub(self.since_ms) >= RUN_MS => {
                self.finish(self.counted_ms);
            }
            _ => {}
        }
    }

    fn finish(&mut self, at_ms: u64) {
        let run_ms = at_ms.saturating_sub(self.fastest.1);
        // A wheel that stops within a few turns drags, which is an answer.
        // It turned too little for the shake to be one.
        let enough = self.turns >= MIN_TURNS;
        if run_ms < 1_000 {
            self.phase = Phase::Failed(Failure::TooShort);
            return;
        }
        let lost_hz = self.fastest.0 - self.hz;
        let drag = lost_hz * 1_000_000.0 / run_ms as f32;
        let measured = enough && self.reports as f32 >= REPORTS_PER_TURN * self.turns;
        let mg = |sum: &InStep| {
            measured.then(|| libm::roundf(sum.size(self.reports) * 1000.0).min(9_999.0) as u16)
        };
        self.phase = Phase::Done(Findings {
            run_ms: run_ms as u32,
            drag_mhz_s: drag.min(65_535.0) as u16,
            shake_mg: mg(&self.wheel),
            chance_mg: mg(&self.chance),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wheel spun to `hz` that loses `drag` a second and shakes the bike
    /// by `shake` g once a turn.
    struct Wheel {
        hz: f32,
        drag: f32,
        shake: f32,
        report_ms: u64,
    }

    impl Wheel {
        fn run(&self, spin: &mut Spin, from: u64) -> u64 {
            let (mut now, mut hz, mut turns) = (from, self.hz, 0.0f32);
            let (mut event, mut seed) = ((0u16, 0u16), 3u32);
            let mut heard = 0;
            while spin.active() && now < from + 200_000 {
                now += 5;
                spin.tick(now, false);
                let before = turns as u32;
                turns += hz * 0.005;
                hz = (hz - self.drag * 0.005).max(0.0);
                if turns as u32 != before {
                    // The magnet passes, a quarter turn after the heavy spot.
                    let ticks = (now - from) * 1024 / 1000;
                    event = (ticks as u16, turns as u32 as u16);
                }
                // A page every quarter second, up to 60 ms late.
                if now >= heard + 250 {
                    heard = now;
                    spin.count(Count {
                        event_time: event.0,
                        count: event.1,
                        received_ms: now + u64::from(seed >> 8) % 60,
                    });
                }
                if now % self.report_ms == 0 {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let noise = ((seed >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.06;
                    let swing = self.shake * (core::f32::consts::TAU * turns).sin();
                    spin.felt(
                        &Felt {
                            at_ms: now,
                            vertical_g: noise + swing,
                            level_g: [0.0; 3],
                        },
                        [0.0, 0.0, 1.0],
                    );
                }
            }
            now
        }
    }

    const GOOD: Wheel = Wheel {
        hz: 3.5,
        drag: 0.06,
        shake: 0.003,
        report_ms: 20,
    };

    fn done(wheel: &Wheel) -> Findings {
        let mut spin = Spin::new(1_000);
        wheel.run(&mut spin, 5_000);
        match spin.phase() {
            Phase::Done(findings) => findings,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_good_wheel_runs_long_and_quietly() {
        let findings = done(&GOOD);
        assert!(!findings.drags() && !findings.shakes(), "{findings:?}");
        assert!(findings.drag_mhz_s.abs_diff(60) < 8, "{findings:?}");
    }

    #[test]
    fn a_rubbing_brake_shows_as_drag() {
        let findings = done(&Wheel { drag: 0.4, ..GOOD });
        assert!(findings.drags() && !findings.shakes(), "{findings:?}");
    }

    #[test]
    fn a_heavy_spot_shows_as_shake_in_step_with_the_wheel() {
        let findings = done(&Wheel {
            shake: 0.05,
            ..GOOD
        });
        assert!(findings.shakes() && !findings.drags(), "{findings:?}");
        let shake = findings.shake_mg.unwrap();
        assert!((35..=55).contains(&shake), "{findings:?}");
    }

    #[test]
    fn a_silent_or_slow_motion_sensor_leaves_only_drag() {
        let findings = done(&Wheel {
            report_ms: 400,
            shake: 0.05,
            ..GOOD
        });
        assert_eq!((findings.shake_mg, findings.shakes()), (None, false));
        assert!(findings.drag_mhz_s > 0);
    }

    #[test]
    fn nothing_spun_a_ride_and_a_lost_sensor_each_say_so() {
        let mut spin = Spin::new(0);
        spin.tick(WAIT_MS - 1, false);
        assert_eq!(spin.phase(), Phase::Waiting);
        spin.tick(WAIT_MS, false);
        assert_eq!(spin.phase(), Phase::Failed(Failure::NotSpun));

        let mut spin = Spin::new(0);
        spin.tick(10, true);
        assert_eq!(spin.phase(), Phase::Failed(Failure::Riding));

        let mut spin = Spin::new(0);
        for (index, count) in [1u16, 2, 3, 4].into_iter().enumerate() {
            spin.count(Count {
                event_time: count * 300,
                count,
                received_ms: 300 * (index as u64 + 1),
            });
        }
        assert_eq!(spin.phase(), Phase::Running);
        spin.tick(1_200 + SILENT_MS, false);
        assert_eq!(spin.phase(), Phase::Failed(Failure::SensorLost));
    }
}
