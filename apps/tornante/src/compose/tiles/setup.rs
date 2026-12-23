//! The page settings' tiles: a title line, a row of the list, and the Ride
//! page's own fields as an editor shows them, with example numbers and a
//! ring round the one ACT changes.
use crate::compose::data::{Data, Effort, Metric, Status};
use crate::compose::input::{Action, ListAct, OnPage};
use crate::compose::kit::field::{Field, FieldTile};
use crate::compose::kit::lead::{Lead, LeadTile};
use crate::compose::kit::px;
use crate::compose::solve::Placed;
use crate::compose::tile::{Arg, Form, Forms, Tile, forms};
use crate::screens::home::distance;
use crate::screens::setup::{CHOICES, Note, ROWS, Route, Title};
use core::fmt::Write;
use firmware_shell::rendering::font::Face;
use tornante_draw::canvas::{Canvas, Shape, Trace};
use tornante_draw::chrome::{Align, Rect};
use tornante_draw::icons::{StaticIcon, Symbol};
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::{LAYOUT, Theme};

/// The title over the list, and the Ride page's editor's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Head {
    List = 0,
    Edit = 1,
}

impl Arg for Head {
    fn decode(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::List),
            1 => Some(Self::Edit),
            _ => None,
        }
    }

    fn encode(self) -> u8 {
        self as u8
    }
}

impl Head {
    fn face(self, at: &Scaled) -> &'static Face {
        match self {
            Self::List => at.face(LAYOUT.face.heading),
            Self::Edit => at.face(LAYOUT.face.label),
        }
    }

    /// The widest title, and the widest words at the right.
    const fn widest(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::List => (b"Ride pages", b"88:88"),
            Self::Edit => (b"Edit Ride", b"88 of 88"),
        }
    }
}

/// A chevron back, the title, and the time or the field's place.
pub struct SetupTitle;

impl Tile for SetupTitle {
    type Arg = Head;
    const NAME: &'static str = "setup title";

    fn forms(head: Head, at: &Scaled) -> Forms {
        let space = &LAYOUT.space;
        let (title, side) = head.widest();
        let face = head.face(at);
        let side_face = at.face(LAYOUT.face.label);
        let width = 2 * px(at, space.gutter)
            + at.art.symbol(Symbol::Chevron).ink(0, 0).width()
            + 2 * px(at, space.gap)
            + face.fit_width(title)
            + side_face.fit_width(side);
        forms(&[Form {
            width: width as u16,
            height: px(at, space.top_line) as u16,
            shapes: 1,
            runs: 2,
        }])
    }

    fn prepare(head: Head, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(setup) = data.setup() else {
            return;
        };
        let theme = data.theme();
        let space = &LAYOUT.space;
        let rect = placed.rect.rect();
        let middle = usize::midpoint(rect.top, rect.bottom);
        let icon = at.art.symbol(Symbol::Chevron);
        let ink = icon.ink(0, 0);
        let left = rect.left + px(at, space.gutter);
        out.shape(Shape::Icon {
            icon: StaticIcon(icon),
            left: left - ink.left,
            top: middle - ink.top - ink.height() / 2,
            color: theme.sub,
        });
        let mut title = Text::<12>::new();
        let mut side = Text::<8>::new();
        let _ = match setup.title {
            Title::Settings => title.push_str("Settings"),
            Title::Display => title.push_str("Display"),
            Title::Controls => title.push_str("Controls"),
            Title::Pages => title.push_str("Ride pages"),
            Title::Bells => title.push_str("Bell"),
            Title::Ride => title.push_str("Edit Ride"),
            Title::Field(number) => write!(title, "Field {number}"),
            Title::Helpers => title.push_str("Helpers"),
            Title::Pacer => title.push_str("Pacer"),
            Title::Altitude => title.push_str("Altitude"),
            Title::Route => title.push_str("Route"),
        };
        let side_ink = match head {
            Head::List => {
                let _ = side.push_str(data.clock());
                theme.text
            }
            Head::Edit => {
                let (focused, of) = setup.place;
                let _ = write!(side, "{focused} of {of}");
                theme.sub
            }
        };
        let side_face = at.face(LAYOUT.face.label);
        let right = rect.right - px(at, space.gutter);
        let shown = out.fit(
            &[side_face],
            side.as_bytes(),
            right - left,
            right,
            middle + usize::from(side_face.cap) / 2,
            Align::Right,
            side_ink,
        );
        let face = head.face(at);
        let x = left + ink.width() + px(at, space.gap);
        out.fit(
            &[face],
            title.as_bytes(),
            shown.left.saturating_sub(x),
            x,
            middle + usize::from(face.cap) / 2,
            Align::Left,
            theme.text,
        );
    }
}

/// A row of the list, by its place in the window it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot(u8);

impl Arg for Slot {
    fn decode(raw: u8) -> Option<Self> {
        (usize::from(raw) < ROWS).then_some(Self(raw))
    }

    fn encode(self) -> u8 {
        self.0
    }
}

pub struct SetupRow;

fn note(note: Note, theme: &Theme) -> (Text<12>, u16) {
    let mut words = Text::new();
    let (fixed, ink) = match note {
        Note::Fields(count) => {
            let _ = write!(words, "{count} fields");
            ("", theme.sub)
        }
        Note::Percent(percent) => {
            let _ = write!(words, "{percent}%");
            ("", theme.sub)
        }
        Note::Word(word) => (word, theme.sub),
        Note::Speed(tenths) => {
            let _ = write!(words, "{}", tenths / 10);
            if tenths % 10 != 0 {
                let _ = write!(words, ".{}", tenths % 10);
            }
            (" km/h", theme.sub)
        }
        Note::Metres(metres) => {
            let _ = write!(words, "{metres} m");
            ("", theme.sub)
        }
        Note::LastRide => ("Last ride", theme.sub),
        Note::On => ("On", theme.good),
        Note::Off => ("Off", theme.sub),
        Note::Auto => ("Auto", theme.sub),
        Note::None | Note::Chosen | Note::Route(_) => ("", theme.sub),
    };
    let _ = words.push_str(fixed);
    (words, ink)
}

/// "42 km, 610 m up"; the distance alone without elevations.
fn length(route: &Route) -> Text<24> {
    let mut words = Text::new();
    let _ = words.push_str(distance(route.distance_m).as_str());
    if route.ascent_m > 0 {
        let _ = write!(words, ", {} m up", route.ascent_m);
    }
    words
}

impl Tile for SetupRow {
    type Arg = Slot;
    const NAME: &'static str = "setup row";

    fn forms(_: Slot, at: &Scaled) -> Forms {
        let space = &LAYOUT.space;
        let label = at.face(LAYOUT.face.label);
        let names = CHOICES.iter().map(|choice| choice.name);
        let name = names.map(|name| label.fit_width(name.as_bytes())).max();
        let check = usize::from(at.art.symbol(Symbol::Check).size);
        let pages =
            label.fit_width(b"Glance strip") + at.face(LAYOUT.face.note).fit_width(b"Blue-yellow");
        let inner = (name.unwrap_or(0) + check).max(pages);
        let width = 4 * px(at, space.gutter) + px(at, space.gap) + inner;
        forms(&[Form {
            width: width as u16,
            height: px(at, space.item) as u16,
            shapes: 3,
            runs: 2,
        }])
    }

    fn prepare(slot: Slot, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(setup) = data.setup() else {
            return;
        };
        let Some(row) = setup.rows[usize::from(slot.0)] else {
            return;
        };
        let route = match row.note {
            Note::Route(index) => setup.routes[usize::from(index)].as_ref(),
            _ => None,
        };
        let theme = data.theme();
        let space = &LAYOUT.space;
        let rect = placed.rect.rect();
        let (gutter, ring) = (px(at, space.gutter), px(at, space.ring));
        // The ring stands off the card, in the gap the rows leave.
        let off = ring + px(at, space.rule).max(1);
        let card = Rect {
            left: rect.left + gutter,
            right: rect.right - gutter,
            top: rect.top + off,
            bottom: rect.bottom - off,
        };
        let radius = px(at, LAYOUT.radius.card);
        out.shape(Shape::Panel {
            rect: card,
            radius,
            color: theme.raised,
        });
        if row.focused {
            out.shape(Shape::Frame {
                rect: Rect {
                    left: card.left - off,
                    right: card.right + off,
                    ..rect
                },
                radius: radius + off,
                width: ring as u8,
                color: theme.focus,
            });
        }
        let middle = usize::midpoint(card.top, card.bottom);
        let right = card.right - gutter;
        let thumb_left = route.and_then(|route| route.outline).map(|outline| {
            let margin = px(at, space.tight);
            let side = card.height().saturating_sub(2 * margin).max(1);
            let top = card.top + card.height().saturating_sub(side) / 2;
            let rect = Rect {
                left: right.saturating_sub(side),
                right,
                top,
                bottom: top + side,
            };
            // The theme has no route colour; text reads on every raised card.
            if let Some(trace) = Trace::new(rect, theme.text, outline.points()) {
                out.trace(trace);
            }
            rect.left
        });
        let right_edge = match thumb_left {
            Some(left) => left.saturating_sub(px(at, space.gap)),
            None => right,
        };
        let mut end = right_edge;
        if row.note == Note::Chosen || route.is_some_and(|route| route.loaded) {
            let check = at.art.symbol(Symbol::Check);
            let ink = check.ink(0, 0);
            end = right_edge.saturating_sub(ink.width());
            out.shape(Shape::Icon {
                icon: StaticIcon(check),
                left: end.saturating_sub(ink.left),
                top: middle - ink.top - ink.height() / 2,
                color: theme.good,
            });
        }
        let (words, ink) = note(row.note, theme);
        if !words.as_bytes().is_empty() {
            let face = at.face(LAYOUT.face.note);
            let run = out.fit(
                &[face],
                words.as_bytes(),
                right - card.left,
                right,
                middle + usize::from(face.cap) / 2,
                Align::Right,
                ink,
            );
            end = run.left;
        }
        let label = at.face(LAYOUT.face.label);
        let left = card.left + gutter;
        let width = end.saturating_sub(left);
        let (name, base) = match route {
            None => (row.name.as_bytes(), middle + usize::from(label.cap) / 2),
            Some(route) => {
                let face = at.face(LAYOUT.face.note);
                let gap = px(at, space.gap);
                let caps = usize::from(label.cap) + gap + usize::from(face.cap);
                let top = middle - caps / 2;
                out.fit(
                    &[face],
                    length(route).as_bytes(),
                    width,
                    left,
                    top + caps,
                    Align::Left,
                    theme.sub,
                );
                (route.name(), top + usize::from(label.cap))
            }
        };
        out.fit(&[label], name, width, left, base, Align::Left, theme.text);
    }

    fn action(slot: Slot) -> Option<Action> {
        Some(Action::List(ListAct::Tap(u16::from(slot.0))))
    }
}

/// Example readings, so the editor shows the page as it looks on the road.
struct Example<'d>(&'d dyn Data);

impl Data for Example<'_> {
    fn metric(&self, metric: Metric) -> Option<i32> {
        Some(match metric {
            Metric::Power => 232,
            Metric::AvgPower | Metric::VirtualPower => 198,
            Metric::NormalizedPower => 214,
            Metric::Heart => 152,
            Metric::AvgHeart => 146,
            Metric::Speed => 8_730,
            Metric::AvgSpeed => 8_290,
            Metric::Cadence => 88,
            Metric::Grade => 32,
            Metric::Ascent => 412,
            Metric::Distance => 42_600,
            Metric::FrontGear => 2,
            Metric::RearGear => 7,
            Metric::GearRatio => 294,
            Metric::ShiftBattery => 80,
            Metric::Shift => 1,
            Metric::Sunrise => 6 * 60 + 40,
            Metric::Sunset => 20 * 60 + 15,
            Metric::SunsetIn => 2 * 60 + 10,
            Metric::LapTime => 6 * 60 + 12,
            Metric::LastLight => 20 * 60 + 46,
            Metric::LastLightIn => 2 * 60 + 41,
            Metric::ClimbRate => 840,
            Metric::VerticalSpeed => 790,
            Metric::Descent => 365,
            Metric::PacerTime => 24,
            Metric::PacerGap => 180,
            Metric::Balance => 52,
            Metric::Smoothness => 23,
            Metric::Effectiveness => 84,
            Metric::Headwind => 14,
            Metric::Crosswind => -9,
            Metric::WindSpeed => 17,
            Metric::WindGust => 31,
            _ => return self.0.metric(metric),
        })
    }

    fn zone(&self, effort: Effort) -> Option<u8> {
        Some(match effort {
            Effort::Power => 4,
            Effort::Heart => 3,
        })
    }

    fn powered(&self) -> bool {
        self.0.powered()
    }

    fn theme(&self) -> &'static Theme {
        self.0.theme()
    }

    fn status(&self) -> Status {
        self.0.status()
    }
}

/// `forms` with the ring the focus adds.
fn ringed(mut forms: Forms) -> Forms {
    for form in &mut forms {
        form.shapes += 1;
    }
    forms
}

fn ring(placed: &Placed, at: &Scaled, theme: &Theme, out: &mut Canvas) {
    out.shape(Shape::Frame {
        rect: placed.rect.rect(),
        radius: px(at, LAYOUT.radius.card),
        width: px(at, LAYOUT.space.ring) as u8,
        color: theme.focus,
    });
}

/// A field of the Ride page in its editor.
pub struct EditField;

impl Tile for EditField {
    type Arg = Field;
    const NAME: &'static str = "edit field";

    fn forms(field: Field, at: &Scaled) -> Forms {
        ringed(FieldTile::forms(field, at))
    }

    fn prepare(field: Field, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        FieldTile::prepare(field, placed, at, &Example(data), out);
    }

    fn focused(field: Field, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        Self::prepare(field, placed, at, data, out);
        ring(placed, at, data.theme(), out);
    }

    fn action(_: Field) -> Option<Action> {
        Some(Action::Page(OnPage::Item(0)))
    }
}

/// A band of the Ride page in its editor.
pub struct EditLead;

impl Tile for EditLead {
    type Arg = Lead;
    const NAME: &'static str = "edit lead";

    fn forms(lead: Lead, at: &Scaled) -> Forms {
        ringed(LeadTile::forms(lead, at))
    }

    fn prepare(lead: Lead, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        LeadTile::prepare(lead, placed, at, &Example(data), out);
    }

    fn focused(lead: Lead, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        Self::prepare(lead, placed, at, data, out);
        ring(placed, at, data.theme(), out);
    }

    fn action(_: Lead) -> Option<Action> {
        Some(Action::Page(OnPage::Item(0)))
    }
}
