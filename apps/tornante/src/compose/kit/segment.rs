//! A segment's tiles: its name; the band that leads its page, which says how
//! far off its start is, how far ahead of or behind their best time the rider
//! is, and the time in the end; and three facts about it.
use super::{px, specs};
use crate::compose::data::Data;
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use crate::screens::ride::{self, Race};
use core::fmt::Write;
use firmware_shell::rendering::font::FaceRole;
use tornante_domain::ride::segment::{Finish, Leg};
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::Align;
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::{LAYOUT, Theme};

pub struct SegmentTile;

#[derive(Debug)]
pub struct Spec {
    name: &'static str,
}

impl Spec {
    const fn label(&self) -> &'static str {
        self.name
    }
}

specs! {
    /// What of the segment a tile shows.
    pub enum Part: Spec {
        Name = 0 => Spec { name: "NAME" },
        Lead = 1 => Spec { name: "TIME GAP" },
        Facts = 2 => Spec { name: "FACTS" },
    }
}

const FACES: [FaceRole; 4] = [
    LAYOUT.face.hero,
    LAYOUT.face.hero_narrow,
    LAYOUT.face.digits,
    LAYOUT.face.digits_small,
];
/// The widest number the band keeps in its full size.
const SLOT: &[u8] = b"88:88";
/// The longest words over the band's numbers.
const TITLE: &[u8] = b"BEHIND PR PACE";
const FACT: [&str; 3] = ["LENGTH KM", "88.8%", "HEIGHT M"];
/// The look whose facts leave out their units: beside a radar on a small
/// panel.
const SHORT: u8 = 1;

/// A fact's title without its unit.
fn short(title: &str) -> &str {
    title.trim_end_matches(" KM").trim_end_matches(" M")
}

type Said = Text<16>;

fn said(text: &str) -> Said {
    let mut said = Said::new();
    let _ = said.push_str(text);
    said
}

/// The band: a title over the number that leads, and a caption over the one
/// beside it.
struct Lead {
    title: &'static str,
    number: Text<12>,
    beside: Option<(&'static str, Text<12>)>,
    /// Better than the best, or worse; none without one to compare.
    good: Option<bool>,
}

fn clock(seconds: u32) -> Text<12> {
    let mut text = Text::new();
    ride::clock(&mut text, seconds);
    text
}

impl Lead {
    fn of(race: Race) -> Self {
        let best = race.segment.best_s().map(|s| ("PR", clock(s)));
        match race.leg {
            Leg::Before { start_mm } => {
                let mut number = Text::new();
                let _ = write!(number, "{}", start_mm.div_ceil(10_000) * 10);
                Self {
                    title: "STARTS IN M",
                    number,
                    beside: best,
                    good: None,
                }
            }
            Leg::On {
                time_s,
                ahead_s: Some(ahead_s),
                ..
            } => Self {
                // Without splits the best is taken as ridden at one pace.
                title: match (ahead_s >= 0, race.segment.splits) {
                    (true, true) => "AHEAD OF PR",
                    (true, false) => "UP ON PR PACE",
                    (false, true) => "BEHIND PR",
                    (false, false) => "BEHIND PR PACE",
                },
                number: clock(ahead_s.unsigned_abs()),
                beside: Some(("TIME", clock(time_s))),
                good: Some(ahead_s >= 0),
            },
            Leg::On { time_s, .. } => Self {
                title: "SEGMENT TIME",
                number: clock(time_s),
                beside: None,
                good: None,
            },
            Leg::After(result) => Self::after(result),
        }
    }

    fn after(result: Finish) -> Self {
        let off = result.before_s.map(|before| {
            let seconds = result.seconds();
            let mut text = Text::<12>::new();
            let sign = if seconds < before { "-" } else { "+" };
            let _ = text.push_str(sign);
            let _ = text.push_str(clock(seconds.abs_diff(before)).as_str());
            ("VS PR", text)
        });
        Self {
            title: match (off.is_some(), result.best()) {
                (false, _) => "FIRST TIME",
                (true, true) => "NEW PR",
                (true, false) => "FINISHED",
            },
            number: clock(result.seconds()),
            good: off.as_ref().map(|_| result.best()),
            beside: off,
        }
    }

    /// The band's fill and the ink on it.
    fn colors(&self, theme: &Theme) -> (u16, u16) {
        match self.good {
            Some(true) => (theme.good, theme.on_tone),
            Some(false) => (theme.bad, theme.on_tone),
            None => (theme.raised, theme.text),
        }
    }
}

/// Three facts, each with its title.
fn facts(race: Race) -> [(Said, Text<12>); 3] {
    let segment = race.segment;
    let far = |name: &str, mm: u32| {
        let mut title = said(name);
        let mut value = Text::<12>::new();
        let metres = mm / 1000;
        let _ = if metres < 1000 {
            let _ = title.push_str(" M");
            write!(value, "{metres}")
        } else {
            let _ = title.push_str(" KM");
            write!(value, "{}.{}", metres / 1000, metres / 100 % 10)
        };
        (title, value)
    };
    let grade = |name: &str, tenths: i32| {
        let mut value = Text::<12>::new();
        ride::grade(&mut value, Some(tenths));
        (said(name), value)
    };
    let height = || {
        let points = segment.points();
        let altitude = |at: Option<&tornante_domain::ride::segment::Point>| {
            at.map_or(0, |point| i32::from(point.altitude_dm))
        };
        let up = altitude(points.last()) - altitude(points.first());
        let mut value = Text::<12>::new();
        let _ = write!(value, "{}", (up + 5).div_euclid(10));
        (said("HEIGHT M"), value)
    };
    let average = || grade("AVG", segment.average_grade_tenths());
    match race.leg {
        Leg::On { along_mm, .. } => [
            far("TO GO", segment.length_mm().saturating_sub(along_mm)),
            grade("GRADE", segment.grade_tenths(along_mm)),
            match segment.best_s() {
                Some(best) => (said("PR"), clock(best)),
                None => height(),
            },
        ],
        Leg::Before { .. } | Leg::After(_) => {
            [far("LENGTH", segment.length_mm()), average(), height()]
        }
    }
}

impl Tile for SegmentTile {
    type Arg = Part;
    const NAME: &'static str = "segment";

    fn forms(part: Part, at: &Scaled) -> Forms {
        let space = &LAYOUT.space;
        let tag = at.face(LAYOUT.face.tag);
        let (gutter, gap) = (px(at, space.gutter), px(at, space.gap));
        let least = at.face(LAYOUT.face.summary);
        let facts = |title: fn(&str) -> &str| Form {
            width: (2 * gutter
                + 2 * px(at, space.tight)
                + FACT
                    .into_iter()
                    .map(|widest| {
                        let title = tag.fit_width(title(widest).as_bytes());
                        title.max(least.fit_width(b"8:88"))
                    })
                    .sum::<usize>()) as u16,
            height: (2 * gap
                + tag.fit_height()
                + px(at, space.tight)
                + at.face(LAYOUT.face.digits_small).fit_height()) as u16,
            shapes: 0,
            runs: 6,
        };
        let form = match part {
            Part::Name => Form {
                width: (2 * gutter + tag.fit_width(b"SEGMENT")) as u16,
                height: (tag.fit_height() + px(at, space.tight) + gap) as u16,
                shapes: 0,
                runs: 1,
            },
            Part::Lead => Form {
                width: (2 * gutter
                    + tag.fit_width(TITLE).max(
                        at.face(LAYOUT.face.digits_small).fit_width(SLOT)
                            + gap
                            + least.fit_width(b"+88:88"),
                    )) as u16,
                height: (tag.fit_height()
                    + at.face(LAYOUT.face.digits).fit_height()
                    + 2 * px(at, space.pad)
                    + gap) as u16,
                shapes: 1,
                runs: 4,
            },
            Part::Facts => return forms(&[facts(|title| title), facts(short)]),
        };
        forms(&[form])
    }

    fn prepare(part: Part, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(race) = data.segment() else {
            return;
        };
        match part {
            Part::Name => name(race, placed, at, data.theme(), out),
            Part::Lead => lead(&Lead::of(race), placed, at, data.theme(), out),
            Part::Facts => three(&facts(race), placed, at, data.theme(), out),
        }
    }
}

fn name(race: Race, placed: &Placed, at: &Scaled, theme: &Theme, out: &mut Canvas) {
    let rect = placed.rect.rect();
    let gutter = px(at, LAYOUT.space.gutter);
    out.fit(
        &[at.face(LAYOUT.face.tag)],
        race.segment.name().as_bytes(),
        rect.width().saturating_sub(2 * gutter),
        rect.left + gutter,
        rect.bottom - px(at, LAYOUT.space.gap),
        Align::Left,
        theme.text,
    );
}

fn lead(lead: &Lead, placed: &Placed, at: &Scaled, theme: &Theme, out: &mut Canvas) {
    let space = &LAYOUT.space;
    let rect = placed.rect.rect();
    let (left, right) = (
        rect.left + px(at, space.gutter),
        rect.right.saturating_sub(px(at, space.gutter)),
    );
    let tag = at.face(LAYOUT.face.tag);
    let small = at.face(LAYOUT.face.digits_small);
    let gap = px(at, space.gap);
    let title_base = rect.top + px(at, space.pad) + tag.fit_height();
    let base = rect.bottom - px(at, space.pad);
    let (fill, ink) = lead.colors(theme);
    out.shape(Shape::Panel {
        rect,
        radius: 0,
        color: fill,
    });
    out.fit(
        &[tag],
        lead.title.as_bytes(),
        right.saturating_sub(left),
        left,
        title_base,
        Align::Left,
        ink,
    );
    let mut number_right = right;
    if let Some((caption, value)) = &lead.beside {
        let half = right.saturating_sub(left) / 2;
        let value = out.fit(
            &[small, at.face(LAYOUT.face.summary)],
            value.as_bytes(),
            half,
            right,
            base,
            Align::Right,
            ink,
        );
        let caption = out.fit(
            &[tag],
            caption.as_bytes(),
            half,
            right,
            base.saturating_sub(usize::from(small.cap) + gap),
            Align::Right,
            ink,
        );
        number_right = value.left.min(caption.left).saturating_sub(gap);
    }
    let room = number_right.saturating_sub(left);
    let height = base.saturating_sub(title_base + gap);
    // The slot picks the face, so the number keeps its size as it runs.
    let first = FACES
        .iter()
        .position(|&face| {
            let face = at.face(face);
            face.fit_width(SLOT) <= room && face.fit_height() <= height
        })
        .unwrap_or(FACES.len() - 1);
    let faces: heapless::Vec<_, 5> = FACES[first..]
        .iter()
        .map(|&face| at.face(face))
        .chain([at.face(LAYOUT.face.summary)])
        .collect();
    out.fit(
        &faces,
        lead.number.as_bytes(),
        room,
        left,
        base,
        Align::Left,
        ink,
    );
}

fn three(
    facts: &[(Said, Text<12>); 3],
    placed: &Placed,
    at: &Scaled,
    theme: &Theme,
    out: &mut Canvas,
) {
    let space = &LAYOUT.space;
    let rect = placed.rect.rect();
    let (gutter, gap) = (px(at, space.gutter), px(at, space.gap));
    let tag = at.face(LAYOUT.face.tag);
    let (left, right) = (rect.left + gutter, rect.right.saturating_sub(gutter));
    let width = right.saturating_sub(left + 2 * px(at, space.tight)) / 3;
    // A title at a side takes the room the middle one leaves.
    let middle = tag.fit_width(facts[1].0.as_bytes());
    let aside = right.saturating_sub(left + middle + 2 * px(at, space.tight)) / 2;
    let ends = [
        (left, Align::Left),
        ((left + right) / 2, Align::Center),
        (right, Align::Right),
    ];
    for ((title, value), (x, align)) in facts.iter().zip(ends) {
        let room = if align == Align::Center {
            middle
        } else {
            aside
        };
        let title = if placed.form == SHORT {
            short(title.as_str())
        } else {
            title.as_str()
        };
        out.fit(
            &[tag],
            title.as_bytes(),
            room,
            x,
            rect.top + gap + tag.fit_height(),
            align,
            theme.sub,
        );
        out.fit(
            &[
                at.face(LAYOUT.face.digits_small),
                at.face(LAYOUT.face.summary),
                at.face(LAYOUT.face.line),
            ],
            value.as_bytes(),
            width,
            x,
            rect.bottom - gap,
            align,
            theme.text,
        );
    }
}
