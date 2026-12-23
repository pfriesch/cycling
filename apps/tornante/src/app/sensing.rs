//! What the onboard motion sensor tells of the ride: lean and braking
//! (`ride::cornering`), the road (`ride::road`) and a wheel spun on a stand
//! (`ride::wheel_check`). The domain owns the measurements; this feeds them
//! and keeps what the next recorded sample takes.
use super::Runtime;
use core::fmt::Write;
use device_api::ant::{Identity, Packet};
use device_api::sensors::{MotionStream, Sensors};
use firmware_services::why;
use tornante_domain::ride::cornering::{self, Cornering, Handling};
use tornante_domain::ride::current::Outing;
use tornante_domain::ride::log::Status;
use tornante_domain::ride::road::{self, Kind, Reading, Road};
use tornante_domain::ride::wheel_check::{Count, Failure, Phase, Spin};
use tornante_domain::sensors::ant::device_type;
use tornante_domain::sensors::motion::Frame;

use crate::screens::sensors::WheelNote;
use crate::screens::workout::Handled;

/// Reports one pass takes at most; the device's queue holds no more.
const REPORTS_PER_PASS: usize = device_api::sensors::MOTION_CAPACITY;
/// Hazards one `RIDE ROAD` reply lists.
const LISTED: usize = 4;

pub(super) struct Sensing {
    frame: Frame,
    pub(super) cornering: Cornering,
    pub(super) road: Road,
    /// The ride the tallies count.
    outing: Option<Outing>,
    /// The strongest since the last recorded sample. The journal samples on
    /// its own second, so one of ours may fall between two of its.
    handling: Handling,
    pothole_cg: Option<u16>,
    /// The wheel check, for the speed sensor it listens to.
    pub(super) spin: Option<(Identity, Spin)>,
    /// The phase of it the rider was last told.
    told: Phase,
}

state!(Sensing {
    frame,
    outing,
    handling,
    pothole_cg,
    spin
});

/// The value further from zero; `after` when neither is.
fn stronger(before: Option<i8>, after: Option<i8>) -> Option<i8> {
    match (before, after) {
        (Some(a), Some(b)) if a.unsigned_abs() > b.unsigned_abs() => before,
        (_, Some(_)) => after,
        _ => before,
    }
}

impl Sensing {
    pub(super) const fn new() -> Self {
        Self {
            frame: Frame::new(),
            cornering: Cornering::new(),
            road: Road::new(),
            outing: None,
            handling: Handling::NONE,
            pothole_cg: None,
            spin: None,
            told: Phase::Waiting,
        }
    }

    /// The motion the next recorded sample carries.
    fn unrecorded(&self) -> (Handling, Option<road::Stored>) {
        let handling = if self.handling == Handling::NONE {
            self.cornering.now
        } else {
            self.handling
        };
        let road = Reading {
            pothole_cg: self.pothole_cg,
            ..self.road.now
        };
        (handling, road::Stored::of(road))
    }

    pub(super) fn handled(&self) -> Handled {
        let tally = &self.cornering.tally;
        Handled {
            now: self.cornering.now,
            max_lean_deg: tally.max_left_deg.max(tally.max_right_deg),
            max_brake_cg: tally.max_brake_cg,
            roughness_cg: self.road.now.roughness_cg,
            potholes: self.road.tally.potholes,
        }
    }

    /// The journal took a sample.
    pub(super) fn recorded(&mut self) {
        self.handling = Handling::NONE;
        self.pothole_cg = None;
    }

    /// A speed sensor's page, for the wheel check that listens to it.
    pub(super) fn hear_wheel(&mut self, packet: &Packet) {
        if let Some((sensor, spin)) = &mut self.spin
            && *sensor == packet.identity
        {
            let [.., t0, t1, c0, c1] = packet.data;
            spin.count(Count {
                event_time: u16::from_le_bytes([t0, t1]),
                count: u16::from_le_bytes([c0, c1]),
                received_ms: packet.received_ms,
            });
        }
    }
}

/// What a second of riding gives the measurements.
pub(super) struct Second {
    pub(super) now: u64,
    pub(super) speed_mm_s: Option<u32>,
    pub(super) fix: Option<tornante_domain::ride::breadcrumb::Reported>,
}

impl Runtime {
    /// Take the motion reports since the last pass; composition calls this
    /// before `pass`.
    pub fn feel(&mut self, sensors: &mut impl Sensors) {
        let sensing = &mut self.sensing;
        for _ in 0..REPORTS_PER_PASS {
            let Some(report) = sensors.take_motion() else {
                return;
            };
            let (axes, at_ms) = (report.motion.axes, report.received_ms);
            match report.stream {
                MotionStream::Acceleration => {
                    let steady = sensing.cornering.steady();
                    if let Some(felt) = sensing.frame.accelerate(axes, at_ms, steady) {
                        sensing.cornering.felt(&felt);
                        sensing.road.felt(&felt);
                        if let Some(((_, spin), up)) = sensing.spin.as_mut().zip(sensing.frame.up())
                        {
                            spin.felt(&felt, up);
                        }
                    }
                }
                MotionStream::Rotation => {
                    if let Some(dps) = sensing.frame.rotate(axes) {
                        sensing.cornering.turned(dps, at_ms);
                    }
                }
            }
        }
    }

    /// One second passed; close its measurements.
    pub(super) fn sense_second(&mut self, second: Second) {
        let Second {
            now,
            speed_mm_s,
            fix,
        } = second;
        let outing = self.ride.outing();
        let sensing = &mut self.sensing;
        if outing.is_some() && outing != sensing.outing {
            sensing.outing = outing;
            sensing.cornering.tally = cornering::Tally::new();
            sensing.road.tally = road::Tally::new();
        }
        let counts = self.ride.active().status() == Status::Recording;
        let handling = sensing.cornering.second(cornering::Second {
            now,
            speed_mm_s,
            fix: fix.map(|fix| (fix.taken_loop_ms, fix.location_e7)),
            counts,
        });
        let road = sensing.road.second(road::Second {
            now,
            speed_mm_s,
            location_e7: fix.map(|fix| fix.location_e7),
            active_ms: self.ride.active_ms(now),
            counts,
        });
        sensing.handling = Handling {
            lean_deg: stronger(sensing.handling.lean_deg, handling.lean_deg),
            accel_cg: stronger(sensing.handling.accel_cg, handling.accel_cg),
        };
        sensing.pothole_cg = sensing.pothole_cg.max(road.pothole_cg);
    }

    pub(super) fn sensed_motion(&self) -> (Handling, Option<road::Stored>) {
        self.sensing.unrecorded()
    }

    /// The rider asked to check the wheel `sensor` counts, or to stop a
    /// check that runs.
    pub(super) fn check_wheel(&mut self, sensor: Identity, now: u64) {
        let running = |(at, spin): &(Identity, Spin)| *at == sensor && spin.active();
        self.sensing.spin = if self.sensing.spin.as_ref().is_some_and(running) {
            None
        } else {
            Some((sensor, Spin::new(now)))
        };
        why!(
            "wheel_check.asked",
            sensor,
            starts = self.sensing.spin.is_some()
        );
        self.service_wheel_check(now);
        self.display.redraw();
    }

    /// Time a wheel check out, and end it when a ride starts.
    pub(super) fn service_wheel_check(&mut self, now: u64) {
        let riding = self.recorder_busy();
        let Some((_, spin)) = &mut self.sensing.spin else {
            return;
        };
        spin.tick(now, riding);
        let phase = spin.phase();
        if phase != self.sensing.told {
            why!("wheel_check.phase", from = self.sensing.told, to = phase);
            self.sensing.told = phase;
            self.display.redraw();
        }
    }

    /// `RIDE LEAN`: this second's lean and braking, the ride's most and what
    /// the calibration has learned.
    pub(super) fn lean_report(&self, output: &mut impl Write) -> core::fmt::Result {
        let Cornering { now, tally, .. } = &self.sensing.cornering;
        number(output, "lean_deg", now.lean_deg)?;
        number(output, " accel_cg", now.accel_cg)?;
        write!(
            output,
            " max_left_deg={} max_right_deg={} max_brake_cg={} max_push_cg={} corners={} hard_brakes={}",
            tally.max_left_deg,
            tally.max_right_deg,
            tally.max_brake_cg,
            tally.max_push_cg,
            tally.corners,
            tally.hard_brakes
        )?;
        number(output, " counts_per_g", self.sensing.frame.counts_per_g())?;
        let learned = |known: bool| if known { "learned" } else { "learning" };
        write!(
            output,
            " forward={} turn_rate={}",
            learned(self.sensing.cornering.forward().is_some()),
            learned(self.sensing.cornering.gyro_scale().is_some())
        )
    }

    /// `RIDE ROAD`: this second's road, the ride's seconds on each surface
    /// and its newest hazards.
    pub(super) fn road_report(&self, output: &mut impl Write) -> core::fmt::Result {
        let Road {
            now,
            tally,
            measured,
            ..
        } = &self.sensing.road;
        let surface = now.surface.map_or("none", road::Surface::name);
        write!(output, "surface={surface}")?;
        number(output, " roughness_cg", now.roughness_cg)?;
        write!(
            output,
            " reports_hz={} rms_mg={} peak_mg={}",
            measured.reports_hz,
            (measured.rms_g * 1000.0) as u32,
            (measured.peak_g * 1000.0) as u32
        )?;
        number(
            output,
            " pitch_hz",
            measured.pitch.map(|(at_hz, _)| at_hz as u32),
        )?;
        for (surface, seconds) in road::Surface::ALL.into_iter().zip(tally.seconds) {
            write!(output, " {}_s={seconds}", surface.name())?;
        }
        write!(
            output,
            " potholes={} hazards={}",
            tally.potholes,
            tally.logged()
        )?;
        for hazard in tally.hazards().take(LISTED) {
            match hazard.kind {
                Kind::Pothole { jolt_cg } => write!(output, " pothole:{jolt_cg}")?,
                Kind::Surface(surface) => write!(output, " {}", surface.name())?,
            }
            write!(output, "@{}", hazard.active_ms / 1000)?;
            if let Some((lat, lon)) = hazard.location_e7 {
                write!(output, ",{lat},{lon}")?;
            }
        }
        Ok(())
    }

    /// `RIDE SPIN`: how the wheel check stands; `START` and `STOP` run it
    /// for the active speed sensor.
    pub(super) fn spin_command(
        &mut self,
        argument: Option<&str>,
        now: u64,
        output: &mut impl Write,
    ) -> &'static str {
        let active = self
            .sensing
            .spin
            .as_ref()
            .is_some_and(|(_, spin)| spin.active());
        match argument {
            None => {}
            Some("START") if active => return "BUSY",
            Some("START") => {
                let saved = &self.preferences.sensors;
                let Some((_, sensor)) = [device_type::SPEED, device_type::SPEED_CADENCE]
                    .into_iter()
                    .find_map(|kind| saved.active(kind))
                else {
                    return "STATE";
                };
                self.check_wheel(sensor, now);
            }
            Some("STOP") => self.sensing.spin = None,
            Some(_) => return "INVALID",
        }
        match self.spin_report(output) {
            Ok(()) => "OK",
            Err(_) => "OUTPUT",
        }
    }

    fn spin_report(&self, output: &mut impl Write) -> core::fmt::Result {
        let Some((_, spin)) = &self.sensing.spin else {
            return write!(output, "state=idle");
        };
        match spin.phase() {
            Phase::Waiting => write!(output, "state=waiting"),
            Phase::Running => write!(
                output,
                "state=running turns_mhz={}",
                (spin.turning_hz() * 1000.0) as u32
            ),
            Phase::Failed(failure) => write!(
                output,
                "state=failed reason={}",
                match failure {
                    Failure::NotSpun => "not_spun",
                    Failure::SensorLost => "sensor_lost",
                    Failure::TooShort => "too_short",
                    Failure::Riding => "riding",
                }
            ),
            Phase::Done(found) => {
                write!(
                    output,
                    "state=done run_ms={} drag_mhz_s={} drags={}",
                    found.run_ms,
                    found.drag_mhz_s,
                    found.drags()
                )?;
                number(output, " shake_mg", found.shake_mg)?;
                number(output, " chance_mg", found.chance_mg)?;
                write!(output, " shakes={}", found.shakes())
            }
        }
    }

    /// The wheel check as the sensor's page tells it.
    pub(super) fn wheel_note(&self) -> Option<(Identity, WheelNote)> {
        let (sensor, spin) = self.sensing.spin.as_ref()?;
        Some((*sensor, WheelNote::of(spin.phase())))
    }
}

fn number<T: core::fmt::Display>(
    output: &mut impl Write,
    name: &str,
    value: Option<T>,
) -> core::fmt::Result {
    match value {
        Some(value) => write!(output, "{name}={value}"),
        None => write!(output, "{name}=none"),
    }
}
