//! What the sensors of a simulated pass say.
use device_api::observation::{Error, Observation};
use device_api::sensors::{MotionSample, Startup};
use std::collections::VecDeque;

/// The sensors a pass reads, as the recorder samples them: the simulator
/// has no sensor device, only what its world gives each pass.
pub struct Sensed {
    pub startup: Startup,
    pub physical: Option<device_api::sensors::Snapshot>,
    pub light: Observation<device_api::sensors::Light>,
    pub fitted: device_api::sensors::SensorSet,
    pub motion: VecDeque<MotionSample>,
}

impl device_api::sensors::Sensors for Sensed {
    fn startup_status(&self) -> Startup {
        self.startup
    }
    fn startup_reason(&self) -> Option<u8> {
        None
    }
    fn snapshot(&self, _: u64) -> device_api::sensors::Snapshot {
        self.physical.unwrap_or(device_api::sensors::Snapshot {
            pressure: Observation::Unavailable,
            motion: [Observation::Unavailable; 2],
            identity: Observation::Unavailable,
            reports: 0,
            invalid_reports: 0,
            losses: 0,
        })
    }
    fn take_motion(&mut self) -> Option<MotionSample> {
        self.motion.pop_front()
    }
    fn light(&self, _: u64) -> Observation<device_api::sensors::Light> {
        self.light
    }
    fn identity_status(&self) -> device_api::sensors::IdentityQuery {
        device_api::sensors::IdentityQuery::Idle
    }
    fn query_identity(&mut self, _: u64) -> Result<(), Error> {
        Err(Error::Unsupported)
    }
    fn fitted(&self) -> device_api::sensors::SensorSet {
        self.fitted
    }
}
