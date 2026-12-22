//! What the route planner chooses, on roads drawn for the choice.
use crate::PAGE_BYTES;
use crate::cache::Cache;
use crate::geo::Point;
use crate::pack::{HEADER_BYTES, Header};
use crate::route::{Planner, Preferences, Progress, Summary, Surface, Traffic, Work};
use crate::tests::{Road, at, pack, road, row_pack};
use crate::tile::{class, flag, surface};
use std::boxed::Box;
use std::vec;
use std::vec::Vec;

const PAVED: Preferences = Preferences {
    surface: Surface::Paved,
    ..Preferences::SHORTEST
};
const GRAVEL: Preferences = Preferences {
    surface: Surface::Gravel,
    ..Preferences::SHORTEST
};
const QUIET: Preferences = Preferences {
    traffic: Traffic::Quiet,
    ..Preferences::SHORTEST
};
const CYCLEWAYS: Preferences = Preferences {
    cycleways: true,
    ..Preferences::SHORTEST
};

fn plan(pack: &[u8], from: Point, to: Point, wants: Preferences) -> Option<(Vec<Point>, Summary)> {
    let header = Header::parse(pack[..HEADER_BYTES].try_into().unwrap()).unwrap();
    let mut arena = vec![0u8; 8 * PAGE_BYTES];
    let mut cache = Cache::new(&mut arena);
    let mut work = Box::new(Work::empty());
    let mut planner = Planner::new(&mut work);
    let mut source = pack;
    planner.start(from, to, wants);
    for _ in 0..10_000 {
        match planner.step(&mut source, &header, &mut cache) {
            Progress::Working => {}
            Progress::Done => return Some((planner.points().to_vec(), planner.summary())),
            Progress::Failed | Progress::Idle => return None,
        }
    }
    panic!("the planner never finished");
}

/// Two ways from west to east: 400 m straight on a road like `direct`, and
/// 500 m over a point to the north on one like `detour`.
fn choice(direct: &Road, detour: &Road) -> Vec<u8> {
    let along = |points: &[(f64, f64, f64)], like: &Road| Road {
        points: points.to_vec(),
        ..like.clone()
    };
    let (west, north, east) = ((-200.0, 0.0, 0.0), (0.0, 150.0, 0.0), (200.0, 0.0, 0.0));
    pack(&[
        along(&[west, east], direct),
        along(&[west, north, east], detour),
    ])
}

fn of(class: u8, surface: u8) -> Road {
    Road {
        surface,
        ..road(&[], class, 0)
    }
}

fn takes_detour(pack: &[u8], wants: Preferences) -> bool {
    let (points, _) = plan(pack, at(0, -200.0, 0.0), at(0, 200.0, 0.0), wants).expect("a route");
    points.contains(&at(0, 0.0, 150.0))
}

#[test]
fn each_preference_takes_the_longer_road_the_rider_prefers() {
    let street = of(class::RESIDENTIAL, surface::SMOOTH);
    let track = of(class::TRACK, surface::GRAVEL);
    for (avoided, direct, detour, wants) in [
        ("gravel", &track, &street, PAVED),
        ("dirt", &of(class::PATH, surface::LOOSE), &street, PAVED),
        (
            "cobbles",
            &of(class::RESIDENTIAL, surface::ROUGH),
            &street,
            PAVED,
        ),
        ("an unmapped path", &of(class::PATH, 0), &street, PAVED),
        ("asphalt", &street, &track, GRAVEL),
        (
            "a main road",
            &of(class::PRIMARY, surface::SMOOTH),
            &street,
            QUIET,
        ),
        (
            "a street",
            &street,
            &of(class::CYCLEWAY, surface::SMOOTH),
            CYCLEWAYS,
        ),
    ] {
        let pack = choice(direct, detour);
        assert!(
            !takes_detour(&pack, Preferences::SHORTEST),
            "shortest takes {avoided}"
        );
        assert!(takes_detour(&pack, wants), "the rider avoids {avoided}");
    }
}

#[test]
fn a_pack_without_surfaces_goes_by_its_unpaved_flag() {
    let mut track = of(class::TRACK, 0);
    track.flags = flag::UNPAVED;
    let pack = choice(&track, &of(class::RESIDENTIAL, 0));
    assert!(takes_detour(&pack, PAVED));
    assert!(!takes_detour(&pack, GRAVEL));
}

#[test]
fn a_disliked_road_is_still_taken_when_it_is_the_only_one() {
    let mut dirt = of(class::PATH, surface::LOOSE);
    dirt.points = vec![(-200.0, 0.0, 0.0), (200.0, 0.0, 0.0)];
    let (points, summary) = plan(
        &pack(&[dirt]),
        at(0, -200.0, 0.0),
        at(0, 200.0, 0.0),
        Preferences::default(),
    )
    .expect("the only road");
    assert_eq!(points, [at(0, -200.0, 0.0), at(0, 200.0, 0.0)]);
    assert!((summary.length_m - 400.0).abs() < 1.0, "{summary:?}");
    assert_eq!(summary.unpaved_m, summary.length_m);
}

#[test]
fn a_oneway_road_routes_only_in_its_direction() {
    let mut one = road(&[(-200.0, 0.0, 0.0), (200.0, 0.0, 0.0)], class::PRIMARY, 0);
    one.flags = flag::ONEWAY;
    let pack = pack(&[one]);
    let (west, east) = (at(0, -200.0, 0.0), at(0, 200.0, 0.0));
    assert!(plan(&pack, west, east, Preferences::SHORTEST).is_some());
    assert!(plan(&pack, east, west, Preferences::SHORTEST).is_none());
}

#[test]
fn a_route_follows_the_shape_of_the_road_ridden_backwards_and_across_tiles() {
    // The tiles meet at 0..=TILE micro-degrees: the shared point is the
    // east edge of tile 0 and the west edge of tile 1.
    let edge = crate::tests::HALF_WIDTH_M;
    let pack = row_pack(&[
        &[road(
            &[(edge, 0.0, 0.0), (300.0, 80.0, 0.0), (0.0, 0.0, 0.0)],
            class::TERTIARY,
            0,
        )],
        &[road(
            &[(-edge, 0.0, 0.0), (-300.0, -80.0, 0.0), (0.0, 0.0, 0.0)],
            class::TERTIARY,
            0,
        )],
    ]);
    let (points, _) = plan(
        &pack,
        at(0, 0.0, 0.0),
        at(1, 0.0, 0.0),
        Preferences::default(),
    )
    .expect("a route across the tiles");
    assert_eq!(
        points,
        [
            at(0, 0.0, 0.0),
            at(0, 300.0, 80.0),
            at(0, edge, 0.0),
            at(1, -300.0, -80.0),
            at(1, 0.0, 0.0),
        ]
    );
}

#[test]
fn a_route_of_more_points_than_it_holds_keeps_its_corners() {
    // Up and down a field, 30 rows of 560 m with a point every 8 m.
    let drawn: Vec<(f64, f64, f64)> = (0..30)
        .flat_map(|row| {
            (0..=70).map(move |k| {
                let east = f64::from(if row % 2 == 0 { k } else { 70 - k }) * 8.0;
                (east - 280.0, f64::from(row) * 20.0 - 300.0, 0.0)
            })
        })
        .collect();
    let on = |k: usize| at(0, drawn[k].0, drawn[k].1);
    let pack = pack(&[road(&drawn, class::TERTIARY, 0)]);
    let (points, summary) =
        plan(&pack, on(0), on(drawn.len() - 1), Preferences::SHORTEST).expect("the only road");
    assert!(
        points.len() <= crate::route::ROUTE_POINTS,
        "{}",
        points.len()
    );
    assert!((summary.length_m - 17_380.0).abs() < 50.0, "{summary:?}");
    for corner in (0..30).flat_map(|row| [row * 71, row * 71 + 70]) {
        assert!(points.contains(&on(corner)), "corner {corner} is kept");
    }
}
