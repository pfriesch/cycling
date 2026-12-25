use super::testing::record;
use super::*;
use crate::testing::{Region, formatted};
use std::boxed::Box;
use std::vec::Vec;

fn line(id: u64) -> Vec<u8> {
    let points = [
        ((46_500_000, 10_450_000), 5_000, 0),
        ((46_505_000, 10_451_000), 5_200, 70),
        ((46_510_000, 10_450_000), 5_100, 150),
    ];
    record(id, "Prato - Stelvio Süd", 151, true, &points)
}

fn reloaded(region: &mut Region) -> Box<Segments> {
    let mut segments = Box::new(Segments::new());
    while load_next(region, &mut segments).unwrap() {}
    segments
}

fn ids(segments: &Segments) -> Vec<u64> {
    segments.list().iter().map(|segment| segment.id).collect()
}

#[test]
fn a_segment_reads_back_as_the_phone_sent_it() {
    let mut region = formatted();
    let mut segments = Box::new(Segments::new());
    put(&mut region, &mut segments, &line(5_000_000_123)).unwrap();
    let again = reloaded(&mut region);
    assert_eq!(again.list(), segments.list());
    let segment = again.get(0).unwrap();
    assert_eq!(segment.id, 5_000_000_123);
    assert_eq!(segment.name(), "PRATO - STELVIO SUED");
    assert_eq!(segment.best_s(), Some(151));
    assert!((1_110_000..1_130_000).contains(&segment.length_mm()));
    let mut bytes = Vec::new();
    encode(segment, &mut |piece| bytes.extend_from_slice(piece));
    // The name goes back as it is shown.
    let named = |bytes: &[u8]| [&bytes[..7], &bytes[40..bytes.len() - 4]].concat();
    assert_eq!(named(&bytes), named(&line(5_000_000_123)));
}

/// The companion's test writes these bytes (`apps/companion/data/src/strava.rs`).
#[test]
fn a_segment_reads_as_the_companion_writes_it() {
    let hex = include_str!("from_phone.hex").trim();
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    let mut region = formatted();
    let mut segments = Box::new(Segments::new());
    put(&mut region, &mut segments, &bytes).unwrap();
    let segment = segments.get(0).unwrap();
    assert_eq!(
        (segment.id, segment.name(), segment.best_s()),
        (5_000_000_123, "COTE DU VIEUX MOULIN", Some(150))
    );
    assert!(
        (990_000..1_010_000).contains(&segment.length_mm()),
        "{}",
        segment.length_mm()
    );
}

#[test]
fn an_id_sent_again_replaces_its_segment() {
    let mut region = formatted();
    let mut segments = Box::new(Segments::new());
    for id in [1, 2, 1] {
        put(&mut region, &mut segments, &line(id)).unwrap();
    }
    assert_eq!(ids(&segments), [1, 2]);
    assert_eq!(ids(&reloaded(&mut region)), [1, 2]);
}

#[test]
fn a_full_list_refuses_one_more() {
    let mut region = formatted();
    let mut segments = Box::new(Segments::new());
    for id in 1..=SEGMENTS as u64 {
        put(&mut region, &mut segments, &line(id)).unwrap();
    }
    assert_eq!(
        put(&mut region, &mut segments, &line(99)),
        Err(Refusal::Full)
    );
    put(&mut region, &mut segments, &line(3)).unwrap();
    assert_eq!(reloaded(&mut region).list().len(), SEGMENTS);
}

#[test]
fn removing_one_leaves_no_gap() {
    let mut region = formatted();
    let mut segments = Box::new(Segments::new());
    for id in 1..=4 {
        put(&mut region, &mut segments, &line(id)).unwrap();
    }
    assert_eq!(remove(&mut region, &mut segments, 2), Ok(true));
    assert_eq!(remove(&mut region, &mut segments, 2), Ok(false));
    assert_eq!(ids(&segments), [1, 4, 3]);
    assert_eq!(ids(&reloaded(&mut region)), [1, 4, 3]);
    clear(&mut region, &mut segments).unwrap();
    assert!(reloaded(&mut region).list().is_empty());
}

#[test]
fn records_that_cannot_be_ridden_are_refused() {
    let mut region = formatted();
    let mut segments = Box::new(Segments::new());
    let good = line(1);
    let mut check = |bytes: &[u8], why| {
        assert_eq!(put(&mut region, &mut segments, bytes), Err(why));
    };
    check(b"", Refusal::Damaged);
    check(&good[..good.len() - 1], Refusal::Damaged);
    let mut flipped = good.clone();
    flipped[70] ^= 1;
    check(&flipped, Refusal::Damaged);
    let mut newer = good.clone();
    newer[4] = 2;
    check(&newer, Refusal::Version);
    let (a, b) = ((46_500_000, 10_450_000), (46_510_000, 10_450_000));
    let invalid =
        |id, name, best_s, points: &[testing::Given]| record(id, name, best_s, true, points);
    check(
        &invalid(0, "A", 60, &[(a, 0, 0), (b, 0, 60)]),
        Refusal::Invalid,
    );
    check(
        &invalid(1, "A", 60, &[(a, 0, 0), (a, 0, 60)]),
        Refusal::Invalid,
    );
    check(
        &invalid(1, "A", 60, &[(a, 0, 30), (b, 0, 20)]),
        Refusal::Invalid,
    );
    check(
        &invalid(1, "A", 0, &[(a, 0, 0), (b, 0, 60)]),
        Refusal::Invalid,
    );
    assert!(segments.list().is_empty());
}

#[test]
fn another_versions_segments_are_never_written_over() {
    // Whatever its length, and wherever it stands behind a damaged one.
    for (index, length) in [(0, line(1).len()), (0, 1_500), (1, 1_500), (11, 80)] {
        let mut region = formatted();
        let mut newer = line(1);
        newer[4] = VERSION + 1;
        newer.resize(length, 0);
        file::write(&mut region, &name(0), |put| put(b"damaged")).unwrap();
        file::write(&mut region, &name(index), |put| put(&newer)).unwrap();
        let mut segments = Box::new(Segments::new());
        let read = loop {
            match load_next(&mut region, &mut segments) {
                Ok(true) => {}
                read => break read,
            }
        };
        assert_eq!(read, Err(StoreError::Foreign), "{index} {length}");
    }
}

#[test]
fn a_best_ride_starts_at_zero() {
    let (a, b) = ((46_500_000, 10_450_000), (46_510_000, 10_450_000));
    let late = record(1, "A", 60, true, &[(a, 0, 3), (b, 0, 60)]);
    let refused = put(&mut formatted(), &mut Box::new(Segments::new()), &late);
    assert_eq!(refused, Err(Refusal::Invalid));
}

#[test]
fn clearing_takes_the_segments_behind_a_damaged_one() {
    let mut region = formatted();
    let mut segments = Box::new(Segments::new());
    for id in 1..=3 {
        put(&mut region, &mut segments, &line(id)).unwrap();
    }
    file::write(&mut region, &name(1), |put| put(b"damaged")).unwrap();
    let mut segments = reloaded(&mut region);
    assert_eq!(ids(&segments), [1]);
    clear(&mut region, &mut segments).unwrap();
    for id in 4..=5 {
        put(&mut region, &mut segments, &line(id)).unwrap();
    }
    assert_eq!(ids(&reloaded(&mut region)), [4, 5]);
}
