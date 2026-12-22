//! What the ride records of the light, the air and the traffic around it.

use super::*;

#[test]
fn a_sample_keeps_the_light_temperature_and_vehicles_around_the_rider() {
    use device_api::sensors::{Light, Pressure};
    use vana_domain::ride::log::{Surroundings, Temperature};
    let seen = |runtime: &mut Runtime, radio: &mut Radio, fitted, now| {
        runtime
            .sample(
                now,
                &*radio,
                &Observations {
                    position: &Absent,
                    network_time: Default::default(),
                    input: &Absent,
                    physical: device_api::sensors::Snapshot {
                        pressure: Observation::Fresh {
                            value: Pressure {
                                pressure_centi_pa: 10_132_500,
                                temperature_centi_c: 2_130,
                            },
                            received_ms: now,
                        },
                        ..no_physical_sensors()
                    },
                    light: Observation::Fresh {
                        value: Light(u16::MAX),
                        received_ms: now,
                    },
                    fitted,
                },
            )
            .surroundings
    };
    let mut radio = Radio::new();
    let mut runtime = booted(Profile::HeartRate);
    let everything = Surroundings {
        light: Some(u16::MAX - 1),
        temperature: Some(Temperature::from_centi_c(2_130)),
        vehicles: None,
    };
    assert_eq!(seen(&mut runtime, &mut radio, FITTED, 1_000), everything);
    assert_eq!(
        seen(&mut runtime, &mut radio, Default::default(), 1_000),
        Surroundings::NONE,
        "a part that is not fitted has no reading"
    );
    // Two approaching vehicles, then a clear road: none is not no radar.
    for (threats, vehicles) in [(0b0101, 2), (0, 0)] {
        runtime
            .readings
            .radar
            .receive([0x30, threats, 0, 1, 0, 0, 1, 0], 1_000);
        assert_eq!(
            seen(&mut runtime, &mut radio, FITTED, 1_000).vehicles,
            Some(vehicles)
        );
    }
}
