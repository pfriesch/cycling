//! Leg balance, smoothness and torque effectiveness, from the power meter to
//! the ride file.
use super::*;
use tornante_domain::sensors::pedals::{Balance, Legs, Smoothness, Technique};

fn session_with(technique: Technique) -> std::collections::BTreeMap<u8, u64> {
    let mut sim = rider();
    sim.pair(&["POWER METER"]);
    let meter = sim.ant_sensor(device_type::POWER, POWER);
    meter.balance = Balance::from_code(0x80 | 52);
    meter.technique = Some(technique);
    sim.ride_at(28.0, 210.0, 0.0, 85.0);
    sim.start_ride();
    sim.advance(minutes(1));
    // Coasting counts in no average.
    sim.ant_sensor(device_type::POWER, POWER).balance = Balance::from_code(0x80);
    sim.ride_at(28.0, 0.0, 0.0, 0.0);
    sim.advance(seconds(20));
    sim.stop_ride();
    saved_session(&mut sim)
}

/// Effectiveness of the left and right leg, then smoothness, then both legs'
/// smoothness as one.
fn technique_in(session: &std::collections::BTreeMap<u8, u64>) -> [Option<u64>; 5] {
    const INVALID: u64 = 0xff;
    [101, 102, 103, 104, 105].map(|field| {
        session
            .get(&field)
            .copied()
            .filter(|&value| value != INVALID)
    })
}

#[test]
fn a_spider_meter_keeps_its_balance_and_one_smoothness() {
    let session = session_with(Technique {
        effectiveness: None,
        smoothness: Some(Smoothness::Combined(45)),
    });
    let balance = session[&37];
    assert_eq!(balance & 0x8000, 0x8000, "the right leg's");
    assert_near("right share", (balance & 0x3fff) as f64, 5_200.0, 60.0);
    assert_eq!(technique_in(&session), [None, None, None, None, Some(45)]);
}

#[test]
fn power_pedals_keep_both_legs_effectiveness_and_smoothness() {
    let session = session_with(Technique {
        effectiveness: Legs::new(Some(170), Some(160)),
        smoothness: Legs::new(Some(40), Some(44)).map(Smoothness::Legs),
    });
    assert_eq!(
        technique_in(&session),
        [Some(170), Some(160), Some(40), Some(44), None]
    );
}
