//! The simulated motion sensor: what an accelerometer and a gyroscope in the
//! handlebar mount would report of the world's speed, route and ground. It is
//! mounted tilted, at a scale the firmware is not told, as on the C606. The
//! shaking of each ground is made up; no ride was measured for it.
use crate::world::World;
use device_api::sensors::{Motion, MotionSample, MotionStream};
use std::collections::VecDeque;

const G_M_S2: f64 = 9.806_65;
const COUNTS_PER_G: f64 = 4096.0;
const COUNTS_PER_DPS: f64 = 32_767.0 / 2_000.0;
/// How far the mount tips the sensor forward.
const TILT_DEG: f64 = 25.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ground {
    #[default]
    Smooth,
    Rough,
    Cobbles,
    Gravel,
}

impl Ground {
    /// The shaking at 20 km/h, in g, and the pitch of its stones in metres.
    const fn shake(self) -> (f64, Option<f64>) {
        match self {
            Self::Smooth => (0.03, None),
            Self::Rough => (0.3, None),
            Self::Cobbles => (0.6, Some(0.15)),
            Self::Gravel => (0.6, None),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MotionSensor {
    pub report_ms: u64,
    pub ground: Ground,
    /// The next report carries this jolt, in g.
    pub jolt_g: f64,
    /// Shaking once a wheel turn, in g: a heavy or bent wheel.
    pub wheel_shake_g: f64,
    last_ms: u64,
    last_speed_m_s: f64,
    last_distance_m: f64,
    seed: u64,
}

impl Default for MotionSensor {
    fn default() -> Self {
        Self {
            report_ms: 10,
            ground: Ground::Smooth,
            jolt_g: 0.0,
            wheel_shake_g: 0.0,
            last_ms: 0,
            last_speed_m_s: 0.0,
            last_distance_m: 0.0,
            seed: 0x9e37_79b9_7f4a_7c15,
        }
    }
}

impl MotionSensor {
    /// Evenly spread between -1 and 1.
    fn noise(&mut self) -> f64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }

    fn reports(
        &mut self,
        speed_m_s: f64,
        distance_m: f64,
        turn_dps: f64,
        now: u64,
        out: &mut VecDeque<MotionSample>,
    ) {
        let due = now.saturating_sub(self.last_ms) / self.report_ms;
        if due == 0 {
            return;
        }
        let seconds = (due * self.report_ms) as f64 / 1000.0;
        let along_g = (speed_m_s - self.last_speed_m_s) / seconds / G_M_S2;
        let lean = (speed_m_s * turn_dps.to_radians() / G_M_S2).atan();
        let (shake_g, pitch_m) = self.ground.shake();
        let shake_g = shake_g * speed_m_s * 3.6 / 20.0;
        for step in 1..=due {
            let received_ms = self.last_ms + step * self.report_ms;
            let share = step as f64 / due as f64;
            let at_m = self.last_distance_m + (distance_m - self.last_distance_m) * share;
            let tau = std::f64::consts::TAU;
            let shake = match pitch_m {
                Some(pitch_m) => {
                    shake_g * (1.3 * (tau * at_m / pitch_m).sin() + 0.4 * self.noise())
                }
                None => shake_g * 1.73 * self.noise(),
            };
            let wheel = self.wheel_shake_g * (tau * at_m / (crate::ant::WHEEL_MM / 1000.0)).sin();
            let up = 1.0 / lean.cos() + shake + wheel + std::mem::take(&mut self.jolt_g);
            let axes = tilted(along_g, up).map(|g| (g * COUNTS_PER_G) as i16);
            out.push_back(report(MotionStream::Acceleration, axes, received_ms));
            // The gyroscope sees the part of the turn about the bike's up.
            let axes = tilted(0.0, turn_dps * lean.cos()).map(|dps| (dps * COUNTS_PER_DPS) as i16);
            out.push_back(report(MotionStream::Rotation, axes, received_ms));
        }
        self.last_ms += due * self.report_ms;
        self.last_speed_m_s = speed_m_s;
        self.last_distance_m = distance_m;
    }
}

/// Forward and up as the tilted sensor's axes read them.
fn tilted(forward: f64, up: f64) -> [f64; 3] {
    let (sin, cos) = TILT_DEG.to_radians().sin_cos();
    [forward * cos - up * sin, 0.0, forward * sin + up * cos]
}

fn report(stream: MotionStream, axes: [i16; 3], received_ms: u64) -> MotionSample {
    MotionSample {
        stream,
        motion: Motion { axes },
        received_ms,
    }
}

impl World {
    /// How fast the route turns here. It turns at its points, a bike over
    /// the second to either side of one.
    fn turn_dps(&self) -> f64 {
        let Some(route) = &self.route else {
            return 0.0;
        };
        let second_m = self.speed_kmh / 3.6;
        let before = route.course((self.distance_m - second_m).max(0.0));
        let after = route.course(self.distance_m + second_m);
        ((after - before + 540.0).rem_euclid(360.0) - 180.0) / 2.0
    }

    /// The motion reports up to `now`; none without a motion sensor.
    pub fn motion_reports(&mut self, now: u64) -> VecDeque<MotionSample> {
        let mut out = VecDeque::new();
        let turn_dps = self.turn_dps();
        if let Some(sensor) = &mut self.motion {
            // A restart begins its uptime again.
            sensor.last_ms = sensor.last_ms.min(now);
            sensor.reports(
                self.speed_kmh / 3.6,
                self.distance_m,
                turn_dps,
                now,
                &mut out,
            );
        }
        let over = out
            .len()
            .saturating_sub(device_api::sensors::MOTION_CAPACITY);
        out.drain(..over);
        out
    }
}
