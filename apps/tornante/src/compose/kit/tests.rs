use super::field::Field;
use super::lead::Lead;
use super::{field, grid};
use crate::compose::data::{Data, Effort, Metric, OnGauge};
use crate::compose::input::Controls;
use crate::compose::node::{Flags, Node, Size, What};
use crate::compose::parse::Screen;
use crate::compose::registry::{FIELD, LEAD, RULE, tile};
use crate::compose::solve::{Placed, Rect16, Solved};
use std::vec::Vec;
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::Rect;
use tornante_draw::scaled::BASE;
use tornante_draw::theme::{DARK, ZONE_PARTS};

/// A 2 × 3 grid's boxes on the base panel, each with its tile kind.
fn solved() -> Vec<(u8, Rect)> {
    let rows = [
        [field(Field::Pwr), field(Field::Heart)],
        [field(Field::Spd), field(Field::Cad)],
        [field(Field::Dist), field(Field::Np)],
    ];
    let nodes: Vec<Node> = grid(&rows, Size::grow(1)).collect();
    let bytes: Vec<u8> = nodes.iter().flat_map(|node| node.bytes()).collect();
    let screen = Screen::parse(0, &bytes, &BASE, Controls::FREE).unwrap();
    let mut out = Solved::EMPTY;
    screen.solve(Flags::NONE, &mut out);
    out.leaves()
        .iter()
        .filter_map(|placed| match nodes[usize::from(placed.node)].what()? {
            What::Leaf { component, .. } => Some((component, placed.rect.rect())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_grid_shares_its_room_evenly_and_its_rules_line_up() {
    let boxes = solved();
    let (width, height) = (BASE.panel.width, BASE.panel.height);
    let kind = |want| -> Vec<Rect> {
        boxes
            .iter()
            .filter(|(component, _)| *component == want)
            .map(|(_, rect)| *rect)
            .collect()
    };
    let (fields, rules) = (kind(FIELD), kind(RULE));
    assert_eq!(fields.len(), 6);
    assert_eq!(rules.len(), 3 + 2, "a rule in each row, one between rows");
    let across: Vec<_> = rules.iter().filter(|r| r.height() == 1).collect();
    let down: Vec<_> = rules.iter().filter(|r| r.width() == 1).collect();
    assert_eq!((across.len(), down.len()), (2, 3));
    assert!(across.iter().all(|r| r.left == 0 && r.right == width));
    assert!(down.windows(2).all(|pair| pair[0].left == pair[1].left));
    let spread = |sizes: Vec<usize>| sizes.iter().max().unwrap() - sizes.iter().min().unwrap();
    assert!(spread(fields.iter().map(Rect::height).collect()) <= 1);
    assert!(spread(fields.iter().map(Rect::width).collect()) <= 1);
    let bottom = boxes.iter().map(|(_, r)| r.bottom).max().unwrap();
    assert_eq!(bottom, height, "the grid fills the panel");
}

#[test]
fn a_field_names_itself_by_its_title_and_reads_its_metric() {
    let kind = tile(FIELD);
    let mut label = std::string::String::new();
    kind.label(Field::Heart as u8, &mut label).unwrap();
    assert_eq!(label, "HEART BPM");
    for &field in Field::ALL {
        assert!(kind.accepts(field as u8), "{field:?}");
        assert!(kind.reads(field as u8).is_some(), "{field:?}");
    }
}

/// A rider whose zones blend, at `within` parts of 100 into zone 4, or whose
/// zones do not, or who has no reading.
struct Rider {
    within: Option<u32>,
    blends: bool,
}

impl Data for Rider {
    fn metric(&self, metric: Metric) -> Option<i32> {
        self.within.map(|_| match metric {
            Metric::Heart => 152,
            _ => 232,
        })
    }

    fn zone(&self, _: Effort) -> Option<u8> {
        self.within.map(|_| 4)
    }

    fn lap_zone(&self) -> Option<u8> {
        self.zone(Effort::Power)
    }

    fn place(&self, _: Effort) -> Option<OnGauge> {
        self.within.map(|within| OnGauge {
            zone: 4,
            within,
            range: 100,
        })
    }

    fn lap_place(&self) -> Option<OnGauge> {
        self.place(Effort::Power)
    }

    fn blends(&self) -> bool {
        self.blends
    }
}

/// The colours a tile fills its whole box with, its panels, and its words.
fn drawn(component: u8, arg: u8, rider: &Rider) -> (Option<u16>, usize, Vec<Vec<u8>>) {
    let rect = Rect16 {
        left: 0,
        top: 0,
        right: 240,
        bottom: 100,
    };
    let placed = Placed {
        rect,
        node: 0,
        form: 0,
    };
    let mut out = Canvas::default();
    tile(component).prepare(arg, &placed, &BASE, rider, &mut out);
    let panels = || {
        out.shapes.iter().filter_map(|shape| match shape {
            Shape::Panel { rect, color, .. } => Some((*rect, *color)),
            _ => None,
        })
    };
    let whole = panels().find(|(filled, _)| *filled == rect.rect());
    let words = out.runs.iter().map(|run| run.line.text().to_vec());
    (
        whole.map(|(_, color)| color),
        panels().count(),
        words.collect(),
    )
}

#[test]
fn power_and_heart_fields_stand_on_the_blend_wherever_a_rider_sees_them() {
    let blended = |within| Rider {
        within,
        blends: true,
    };
    let fields = [
        (Field::Pwr, 7),
        (Field::PwrTag, 7),
        (Field::ClimbPwr, 7),
        (Field::Power, 7),
        (Field::MapPwr, 7),
        (Field::Heart, 5),
        (Field::HeartTag, 5),
        (Field::ClimbHeart, 5),
        (Field::HeartRate, 5),
        (Field::MapHeart, 5),
    ]
    .map(|(field, zones)| (FIELD, field as u8, zones));
    let leads = [
        (Lead::Of(Field::Pwr), 7),
        (Lead::Row(Field::Pwr), 7),
        (Lead::Row(Field::Heart), 5),
        (Lead::Lap, 7),
    ]
    .map(|(lead, zones)| (LEAD, lead.id(), zones));
    for (component, arg, zones) in fields.into_iter().chain(leads) {
        for within in [0, 30, 50, 99] {
            let at = 3 * ZONE_PARTS + within * ZONE_PARTS / 100;
            let (fill, panels, _) = drawn(component, arg, &blended(Some(within)));
            assert_eq!(fill, Some(DARK.blend(zones, at).0), "{component}({arg})");
            assert_eq!(panels, 1, "{component}({arg}) keeps no zone pill");
        }
        let (fill, ..) = drawn(component, arg, &blended(None));
        assert_eq!(fill, None, "{component}({arg}) without a reading");
        let plain = |blends| {
            let within = Some(30);
            drawn(component, arg, &Rider { within, blends }).2
        };
        let sorted = |mut words: Vec<Vec<u8>>| {
            words.sort();
            words
        };
        let (on, off) = (sorted(plain(true)), sorted(plain(false)));
        assert_eq!(on, off, "{component}({arg}) says the same");
    }
    let (cadence, ..) = drawn(FIELD, Field::Cad as u8, &blended(Some(30)));
    assert_eq!(cadence, None, "only power and heart rate have zones");
}
