use super::*;
use crate::sensors::motion::Frame;
use std::vec::Vec;

/// A bike with the sensor mounted askew, ridden by the test.
struct Bike {
    now: u64,
    speed: f32,
    heading: f32,
    east_m: f32,
    north_m: f32,
    frame: Frame,
    cornering: Cornering,
    /// Counts for each degree a second to the right; none without a gyro.
    gyro: Option<f32>,
    motion: bool,
    seconds: Vec<Handling>,
}

const COUNTS: f32 = 4096.0;
/// The mounting: forward, right and up along the sensor's axes.
const FORWARD: Vector = [0.0, 0.8, 0.6];
const UP: Vector = [0.0, -0.6, 0.8];

impl Bike {
    fn new() -> Self {
        Self {
            now: 1_000,
            speed: 0.0,
            heading: 0.0,
            east_m: 0.0,
            north_m: 0.0,
            frame: Frame::new(),
            cornering: Cornering::new(),
            gyro: Some(-32767.0 / 2000.0),
            motion: true,
            seconds: Vec::new(),
        }
    }

    /// Ride with this acceleration in g and turn rate to the right.
    fn ride(&mut self, seconds: u32, g: f32, turn_dps: f32) -> Handling {
        for _ in 0..seconds {
            for _ in 0..50 {
                self.now += 20;
                let dt = 0.02;
                self.speed = (self.speed + g * 9.80665 * dt).max(0.0);
                self.heading += turn_dps * dt;
                let way = self.heading.to_radians();
                self.east_m += self.speed * dt * way.sin();
                self.north_m += self.speed * dt * way.cos();
                if !self.motion {
                    continue;
                }
                let along = if self.speed > 0.0 { g } else { 0.0 };
                let shake = if self.now.is_multiple_of(40) {
                    0.1
                } else {
                    -0.1
                };
                let felt = plus(scaled(FORWARD, along), scaled(UP, 1.0 + shake));
                let axes = scaled(felt, COUNTS).map(|axis| axis as i16);
                let steady = self.cornering.steady();
                if let Some(felt) = self.frame.accelerate(axes, self.now, steady) {
                    self.cornering.felt(&felt);
                }
                if let Some(counts) = self.gyro
                    && let Some(dps) = self
                        .frame
                        .rotate(scaled(UP, turn_dps * counts + 40.0).map(|axis| axis as i16))
                {
                    self.cornering.turned(dps, self.now);
                }
            }
            let fix = (
                (self.north_m / crate::ride::geo::M_PER_E7) as i32,
                (self.east_m / crate::ride::geo::M_PER_E7) as i32,
            );
            let handling = self.cornering.second(Second {
                now: self.now,
                speed_mm_s: Some((self.speed * 1000.0) as u32),
                fix: Some((self.now, fix)),
                counts: true,
            });
            self.seconds.push(handling);
        }
        *self.seconds.last().unwrap()
    }

    fn corners_and_stops(&mut self) {
        self.ride(10, 0.0, 0.0);
        for turn in [20.0, -20.0, 25.0, -25.0] {
            self.ride(6, 0.12, 0.0);
            self.ride(5, 0.0, turn);
            self.ride(3, -0.2, 0.0);
        }
    }
}

fn near(value: Option<i8>, expected: i8, within: u8) -> bool {
    value.is_some_and(|value| value.abs_diff(expected) <= within)
}

#[test]
fn lean_comes_from_gps_until_the_gyro_has_proved_itself() {
    let mut bike = Bike::new();
    bike.ride(10, 0.0, 0.0);
    bike.ride(6, 0.15, 0.0);
    assert_eq!(bike.cornering.gyro_scale(), None);
    // 8.8 m/s at 20 degrees a second leans 17 degrees.
    assert!(near(bike.ride(5, 0.0, 20.0).lean_deg, 17, 2));
    let other = bike.ride(5, 0.0, -20.0).lean_deg;
    assert!(near(other, -17, 2), "{other:?} {:?}", bike.cornering);
    bike.corners_and_stops();
    let scale = bike.cornering.gyro_scale().expect("the gyro agrees");
    assert!(
        (scale + 1.0).abs() < 0.1,
        "a mirrored axis is learned: {scale}"
    );
    let speed = bike.speed;
    let lean = bike.ride(1, 0.0, 30.0).lean_deg;
    let expected = (speed * 30f32.to_radians() / 9.80665).atan().to_degrees();
    assert!(
        near(lean, expected as i8, 3),
        "the first second of a corner shows its lean: {lean:?}, not {expected}"
    );
}

#[test]
fn a_second_stream_that_is_no_gyro_is_never_used() {
    let mut bike = Bike::new();
    bike.gyro = Some(0.0);
    for _ in 0..5 {
        bike.corners_and_stops();
    }
    assert_eq!(bike.cornering.gyro_scale(), None);
}

#[test]
fn braking_reads_the_same_in_any_mounting() {
    let mut bike = Bike::new();
    bike.corners_and_stops();
    let forward = bike.cornering.forward().expect("forward is learned");
    assert!(dot(forward, FORWARD) > 0.98, "{forward:?}");
    bike.ride(8, 0.15, 0.0);
    assert!(near(bike.ride(1, -0.5, 0.0).accel_cg, -50, 4));
    assert!(near(bike.ride(3, 0.0, 0.0).accel_cg, 0, 4));
}

#[test]
fn without_a_motion_sensor_the_change_in_speed_gives_braking_and_gps_the_lean() {
    let mut bike = Bike::new();
    bike.motion = false;
    bike.ride(8, 0.15, 0.0);
    assert!(near(bike.ride(4, 0.0, 15.0).lean_deg, 17, 2));
    assert!(near(bike.ride(2, -0.3, 0.0).accel_cg, -30, 2));
    assert_eq!(bike.cornering.forward(), None);
}

#[test]
fn standing_still_is_upright_and_no_speed_is_no_reading() {
    let mut bike = Bike::new();
    let rest = bike.ride(10, 0.0, 0.0);
    assert_eq!((rest.lean_deg, rest.accel_cg), (Some(0), Some(0)));
    let blind = bike.cornering.second(Second {
        now: bike.now + 1_000,
        speed_mm_s: None,
        fix: None,
        counts: true,
    });
    assert_eq!(blind.lean_deg, None);
}

#[test]
fn the_tally_counts_each_corner_and_hard_stop_once() {
    let mut tally = Tally::new();
    let lean = |deg| Handling {
        lean_deg: Some(deg),
        accel_cg: None,
    };
    for deg in [0, 11, 14, 9, 13, 5, 0, -12, -31, -4] {
        tally.add(lean(deg));
    }
    assert_eq!(
        (tally.corners, tally.max_right_deg, tally.max_left_deg),
        (2, 14, 31)
    );
    for cg in [10, -29, -30, -55, -16, -40, -10, -35] {
        tally.add(Handling {
            lean_deg: None,
            accel_cg: Some(cg),
        });
    }
    assert_eq!(
        (tally.hard_brakes, tally.max_brake_cg, tally.max_push_cg),
        (2, 55, 10)
    );
}

#[test]
fn a_gps_jump_is_not_a_corner() {
    let mut bike = Bike::new();
    bike.motion = false;
    bike.ride(10, 0.1, 0.0);
    bike.east_m += 60.0;
    let jumped = bike.ride(1, 0.0, 0.0);
    assert!(
        jumped.lean_deg.is_none_or(|lean| lean.abs() < 60),
        "{jumped:?}"
    );
}
