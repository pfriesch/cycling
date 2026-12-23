use super::*;
use std::vec::Vec;

struct Ride {
    now: u64,
    road: Road,
    speed_mm_s: u32,
    step_ms: u64,
    seed: u32,
    recording: bool,
}

impl Ride {
    fn new() -> Self {
        Self {
            now: 0,
            road: Road::new(),
            speed_mm_s: 5_556,
            step_ms: 8,
            seed: 7,
            recording: true,
        }
    }

    /// Near enough to normal noise with this root mean square.
    fn noise(&mut self, rms: f32) -> f32 {
        let mut sum = 0.0;
        for _ in 0..12 {
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            sum += (self.seed >> 8) as f32 / (1 << 24) as f32;
        }
        (sum - 6.0) * rms
    }

    fn ride(&mut self, seconds: u32, mut shake: impl FnMut(&mut Self, f32) -> f32) -> Reading {
        let mut reading = Reading::NONE;
        for _ in 0..seconds {
            for _ in 0..1000 / self.step_ms {
                self.now += self.step_ms;
                let vertical_g = shake(self, self.now as f32 / 1000.0);
                self.road.felt(&Felt {
                    at_ms: self.now,
                    vertical_g,
                    level_g: [0.0; 3],
                });
            }
            reading = self.road.second(Second {
                now: self.now,
                speed_mm_s: Some(self.speed_mm_s),
                location_e7: Some((self.now as i32, 0)),
                active_ms: self.now,
                counts: self.recording,
            });
        }
        reading
    }

    fn shaken(&mut self, seconds: u32, rms: f32) -> Reading {
        self.ride(seconds, |ride, _| ride.noise(rms))
    }

    /// Setts every 150 mm, laid by hand.
    fn setts(&mut self, seconds: u32) -> Reading {
        let hz = self.speed_mm_s as f32 / 150.0;
        self.ride(seconds, |ride, t| {
            (t * hz * core::f32::consts::TAU).sin() * 0.9 + ride.noise(0.25)
        })
    }
}

#[test]
fn each_surface_is_named_after_three_seconds_on_it() {
    let mut ride = Ride::new();
    assert_eq!(ride.shaken(2, 0.05).surface, None);
    assert_eq!(ride.shaken(1, 0.05).surface, Some(Surface::Smooth));
    assert_eq!(ride.shaken(4, 0.3).surface, Some(Surface::Rough));
    assert_eq!(ride.setts(4).surface, Some(Surface::Cobbles));
    assert_eq!(ride.shaken(2, 0.7).surface, Some(Surface::Cobbles));
    assert_eq!(ride.shaken(2, 0.7).surface, Some(Surface::Gravel));
    let named: Vec<_> = ride
        .road
        .tally
        .hazards()
        .map(|hazard| hazard.kind)
        .collect();
    assert_eq!(
        named,
        [
            Kind::Surface(Surface::Gravel),
            Kind::Surface(Surface::Cobbles),
            Kind::Surface(Surface::Rough),
        ]
    );
    assert_eq!(ride.road.tally.seconds.iter().sum::<u32>(), 13);
}

#[test]
fn the_same_road_reads_the_same_at_any_speed() {
    let mut readings = Vec::new();
    for speed in [3_000, 5_556, 10_000] {
        let mut ride = Ride::new();
        ride.speed_mm_s = speed;
        let shake = 0.3 * speed as f32 / 5_556.0;
        readings.push(ride.shaken(5, shake).roughness_cg.unwrap());
    }
    assert!(
        readings.iter().all(|cg| cg.abs_diff(30) <= 5),
        "{readings:?}"
    );
}

#[test]
fn a_slow_sensor_does_not_tell_cobbles_from_gravel() {
    for setts in [true, false] {
        let mut ride = Ride::new();
        ride.step_ms = 40;
        let reading = if setts {
            ride.setts(5)
        } else {
            ride.shaken(5, 0.7)
        };
        assert_eq!(reading.surface, Some(Surface::Rough));
    }
}

/// The wheel drops and hits the far edge.
fn hole(at_s: f32, jolt_g: f32, t: f32) -> f32 {
    let into = t - at_s;
    if (0.0..0.04).contains(&into) {
        -jolt_g / 2.0
    } else if (0.04..0.07).contains(&into) {
        jolt_g
    } else {
        0.0
    }
}

#[test]
fn a_pothole_is_logged_once_where_it_was_and_leaves_the_road_smooth() {
    let mut ride = Ride::new();
    ride.shaken(5, 0.08);
    let start = ride.now as f32 / 1000.0;
    // The rear wheel follows a fifth of a second later, in the next second.
    let reading = ride.ride(1, |ride, t| ride.noise(0.08) + hole(start + 0.85, 2.0, t));
    assert!(
        reading.pothole_cg.is_some_and(|cg| cg.abs_diff(200) < 30),
        "{reading:?}"
    );
    assert!(reading.roughness_cg.unwrap() < 20, "{reading:?}");
    let place = ride.now as i32;
    let rear = ride.ride(1, |ride, t| ride.noise(0.08) + hole(start + 1.05, 1.9, t));
    assert_eq!(rear.pothole_cg, None);
    assert_eq!(rear.surface, Some(Surface::Smooth));
    assert_eq!(ride.road.tally.potholes, 1);
    let logged: Vec<_> = ride.road.tally.hazards().copied().collect();
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0].location_e7, Some((place, 0)));
}

#[test]
fn coarse_ground_is_not_full_of_potholes() {
    let mut ride = Ride::new();
    ride.setts(60);
    ride.shaken(60, 0.7);
    assert_eq!(ride.road.tally.potholes, 0);
}

#[test]
fn walking_pace_and_a_silent_sensor_say_nothing() {
    let mut ride = Ride::new();
    ride.speed_mm_s = 1_500;
    assert_eq!(ride.shaken(5, 0.5), Reading::NONE);
    ride.speed_mm_s = 5_556;
    ride.step_ms = 200;
    assert_eq!(ride.shaken(5, 0.5), Reading::NONE);
}

#[test]
fn a_ride_that_is_not_recording_logs_nothing() {
    let mut ride = Ride::new();
    ride.recording = false;
    ride.shaken(5, 0.3);
    let start = ride.now as f32 / 1000.0;
    ride.ride(1, |_, t| hole(start + 0.5, 3.0, t));
    assert_eq!(ride.road.tally, Tally::new());
}

#[test]
fn the_log_keeps_the_newest_and_counts_them_all() {
    let mut tally = Tally::new();
    for index in 0..40 {
        tally.note(Hazard {
            kind: Kind::Pothole { jolt_cg: index },
            location_e7: None,
            active_ms: 0,
        });
    }
    let kept: Vec<_> = tally.hazards().collect();
    assert_eq!((kept.len(), tally.logged()), (HAZARDS, 40));
    assert_eq!(kept[0].kind, Kind::Pothole { jolt_cg: 39 });
    assert_eq!(kept[31].kind, Kind::Pothole { jolt_cg: 8 });
}
