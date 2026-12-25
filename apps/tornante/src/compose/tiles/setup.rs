//! The page settings' tiles: a title line, a row of the list, and the Ride
//! page's own fields as an editor shows them, with example numbers and a
//! ring round the one ACT changes.
use crate::compose::data::{Data, Effort, Metric, OnGauge, Status};
use crate::compose::input::{Action, ListAct, OnPage};
use crate::compose::kit::field::{Field, FieldTile};
use crate::compose::kit::lead::{Lead, LeadTile};
use crate::compose::kit::px;
use crate::compose::solve::Placed;
use crate::compose::tile::{Arg, Form, Forms, Tile, forms};
use crate::screens::home::distance;
use crate::screens::setup::{CHOICES, Note, ROWS, Route, Setup, Title};
use core::fmt::Write;
use firmware_shell::rendering::font::Face;
use tornante_domain::ride::course::outline::Outline;
use tornante_draw::canvas::{Canvas, Shape, TRACE_PAD, Trace};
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

/// How far the route card stands inside its row.
fn card_off(at: &Scaled) -> usize {
    px(at, LAYOUT.space.ring) + px(at, LAYOUT.space.rule).max(1)
}

pub(crate) fn card_rect(placed: &Placed, at: &Scaled) -> Rect {
    let rect = placed.rect.rect();
    let gutter = px(at, LAYOUT.space.gutter);
    let off = card_off(at);
    Rect {
        left: rect.left + gutter,
        right: rect.right - gutter,
        top: rect.top + off,
        bottom: rect.bottom - off,
    }
}

/// Where a route's thumbnail goes: the box it reserves and the drawing area
/// for its normalised points.
pub(crate) struct Thumbnail {
    pub outer: Rect,
    pub drawing: Rect,
}

/// The thumbnail box for `outline` on a row whose card is `card`, right
/// aligned at the card's inner edge and vertically centred, at most
/// `available` wide. The stroke and dot stay [`TRACE_PAD`] inside the box.
fn thumbnail(card: Rect, at: &Scaled, outline: &Outline, available: usize) -> Thumbnail {
    let gutter = px(at, LAYOUT.space.gutter);
    let right = card.right.saturating_sub(gutter);
    let height = card.height().max(1);
    let width = ((height * 14) / 10).min(available).max(1);
    let inner_height = height.saturating_sub(2 * TRACE_PAD).max(1);
    let inner_width = width.saturating_sub(2 * TRACE_PAD).max(1);
    let (ex, ey) = outline.extents();
    let (mut draw_width, mut draw_height) = if ex == 0 && ey == 0 {
        (1, 1)
    } else if ey == 0 {
        (inner_width, 1)
    } else if ex == 0 {
        (1, inner_height)
    } else {
        let (ex, ey) = (u64::from(ex), u64::from(ey));
        if ex * inner_height as u64 >= ey * inner_width as u64 {
            let w = inner_width;
            let h = ((ey * w as u64 + ex / 2) / ex) as usize;
            (w, h)
        } else {
            let h = inner_height;
            let w = ((ex * h as u64 + ey / 2) / ey) as usize;
            (w, h)
        }
    };
    draw_width = draw_width.clamp(1, inner_width);
    draw_height = draw_height.clamp(1, inner_height);
    let outer_width = draw_width + 2 * TRACE_PAD;
    let outer_height = draw_height + 2 * TRACE_PAD;
    let left = right.saturating_sub(outer_width);
    let top = card.top + card.height().saturating_sub(outer_height) / 2;
    let outer = Rect {
        left,
        right,
        top,
        bottom: top + outer_height,
    };
    let drawing = Rect {
        left: left + TRACE_PAD,
        top: top + TRACE_PAD,
        right: left + TRACE_PAD + draw_width,
        bottom: top + TRACE_PAD + draw_height,
    };
    Thumbnail { outer, drawing }
}

/// The columns a loaded route's check mark takes.
fn check_width(at: &Scaled) -> usize {
    at.art.symbol(Symbol::Check).ink(0, 0).width()
}

/// The thumbnail of `route` on a row whose card is `card`, no wider than
/// leaves its distance and climb whole; none until its outline is read.
fn route_thumbnail(card: Rect, at: &Scaled, route: &Route) -> Option<Thumbnail> {
    let outline = route.outline.as_ref()?;
    let gap = px(at, LAYOUT.space.gap);
    let words = at
        .face(LAYOUT.face.note)
        .fit_width(length(route).as_bytes());
    let check = if route.loaded { check_width(at) } else { 0 };
    let inner = card.width().saturating_sub(2 * px(at, LAYOUT.space.gutter));
    let room = inner.saturating_sub(words + check + gap);
    Some(thumbnail(card, at, outline, room))
}

/// Add the trace of the route on row `slot`, borrowing its points from the
/// setup page's data.
pub(crate) fn add_trace<'a>(
    placed: &Placed,
    at: &Scaled,
    slot: u8,
    setup: &'a Setup,
    theme: &Theme,
    out: &mut Canvas<'a>,
) {
    let Some(row) = setup.rows.get(usize::from(slot)).copied().flatten() else {
        return;
    };
    let Note::Route(index) = row.note else {
        return;
    };
    let Some(route) = setup
        .routes
        .get(usize::from(index))
        .and_then(Option::as_ref)
    else {
        return;
    };
    let (Some(outline), Some(thumb)) = (
        route.outline.as_ref(),
        route_thumbnail(card_rect(placed, at), at, route),
    ) else {
        return;
    };
    // The theme has no route colour; text reads on every raised card.
    if let Some(trace) = Trace::new(thumb.drawing, theme.text, outline.points()) {
        out.trace(trace.with_dot(theme.good));
    }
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
        let off = card_off(at);
        let card = card_rect(placed, at);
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
        let thumb = route.and_then(|route| route_thumbnail(card, at, route));
        let right_edge = match &thumb {
            Some(thumb) => thumb.outer.left.saturating_sub(px(at, space.gap)),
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

    fn place(&self, effort: Effort) -> Option<OnGauge> {
        Some(OnGauge {
            zone: self.zone(effort)?,
            within: 1,
            range: 2,
        })
    }

    fn blends(&self) -> bool {
        self.0.blends()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::solve::Rect16;
    use crate::screens::setup::{LARGE_ROWS, Row};
    use tornante_draw::canvas::{TRACE_DOT_RADIUS, trace_point};
    use tornante_draw::theme::DARK;

    struct Page(Setup);

    impl Data for Page {
        fn metric(&self, _: Metric) -> Option<i32> {
            None
        }

        fn zone(&self, _: Effort) -> Option<u8> {
            None
        }

        fn setup(&self) -> Option<&Setup> {
            Some(&self.0)
        }

        fn theme(&self) -> &'static Theme {
            &DARK
        }
    }

    fn outline(extents: (u16, u16)) -> Outline {
        Outline::with_extents(&[(0, 0), (128, 128), (255, 255)], extents).unwrap()
    }

    fn box_of(card: Rect, extents: (u16, u16)) -> Thumbnail {
        let at = Scaled::of(240, 320);
        thumbnail(card, &at, &outline(extents), card.width())
    }

    fn assert_aspect(thumb: &Thumbnail, extents: (u16, u16)) {
        let (ex, ey) = (u64::from(extents.0), u64::from(extents.1));
        let width = thumb.drawing.width() as u64;
        let height = thumb.drawing.height() as u64;
        assert!(
            (width * ey).abs_diff(height * ex) <= ex.max(ey),
            "{extents:?}: drawing {}x{} does not keep its aspect ({}x{})",
            thumb.drawing.width(),
            thumb.drawing.height(),
            extents.0,
            extents.1
        );
    }

    #[test]
    fn wide_tall_and_square_routes_get_their_own_boxes() {
        let at = Scaled::of(240, 320);
        let gutter = px(&at, LAYOUT.space.gutter);
        let card = Rect {
            left: 10,
            right: 230,
            top: 20,
            bottom: 84,
        };
        let max_height = card.height();
        let max_width = (max_height * 14) / 10;

        let wide = box_of(card, (65535, 21845));
        assert_eq!(wide.outer.right, card.right - gutter, "right aligned");
        assert_eq!(wide.outer.left, wide.outer.right - wide.outer.width());
        assert_eq!(wide.outer.width(), max_width, "wide fills 1.4 times tall");
        assert!(wide.outer.height() <= max_height);
        assert_eq!(
            wide.outer.top,
            card.top + card.height().saturating_sub(wide.outer.height()) / 2
        );
        assert_aspect(&wide, (65535, 21845));

        let tall = box_of(card, (21845, 65535));
        assert_eq!(tall.outer.right, card.right - gutter);
        assert_eq!(tall.outer.height(), max_height, "tall as the card");
        assert_eq!(tall.outer.top, card.top);
        assert_eq!(tall.outer.bottom, card.bottom);
        assert!(tall.outer.width() < tall.outer.height());
        assert!(
            tall.outer.left > card.left + gutter,
            "leaves room for the name"
        );
        assert_aspect(&tall, (21845, 65535));

        let square = box_of(card, (65535, 65535));
        assert_eq!(square.outer.right, card.right - gutter);
        assert_eq!(square.outer.height(), max_height);
        assert_eq!(square.outer.width(), square.outer.height());
        assert_aspect(&square, (65535, 65535));

        let at = Scaled::of(240, 320);
        let north = Outline::with_extents(&[(128, 0), (128, 255)], (0, 65535)).unwrap();
        let north_south = thumbnail(card, &at, &north, card.width());
        assert_eq!(north_south.outer.width(), 1 + 2 * TRACE_PAD, "stroke room");
        assert_eq!(north_south.outer.height(), max_height);
        assert_aspect(&north_south, (1, 65535));
        let start = trace_point(north_south.drawing, north.points()[0]);
        let reach = TRACE_DOT_RADIUS + 2;
        assert!(start.0 - reach >= 4 * north_south.outer.left as i32);
        assert!(start.0 + reach <= 4 * north_south.outer.right as i32);
        assert!(start.1 - reach >= 4 * north_south.outer.top as i32);
        assert!(start.1 + reach <= 4 * north_south.outer.bottom as i32);
    }

    #[test]
    fn a_wide_thumbnail_leaves_the_distance_and_climb_whole() {
        let at = Scaled::of(240, 320);
        let row = Placed {
            rect: Rect16::of(Rect {
                left: 0,
                top: 20,
                right: 240,
                bottom: 20
                    + at.unit(usize::from(LAYOUT.space.item) + usize::from(LAYOUT.space.rule)),
            }),
            node: 0,
            form: 0,
        };
        for (distance_m, ascent_m) in [(48_000, 2_181), (225_000, 1_606), (888_000, 28_888)] {
            for loaded in [false, true] {
                let shape = Some(outline((65535, 32768)));
                let route = Route::new("COLLE DEL NIVOLET", distance_m, ascent_m, loaded, shape);
                let mut routes = [None; 5];
                routes[0] = Some(route);
                let mut rows = [None; ROWS];
                rows[0] = Some(Row {
                    name: "No route",
                    note: Note::Route(0),
                    focused: true,
                });
                let page = Page(Setup {
                    title: Title::Route,
                    rows,
                    routes,
                    ..Setup::EMPTY
                });
                let mut canvas = Canvas::default();
                SetupRow::prepare(Slot(0), &row, &at, &page, &mut canvas);
                let setup = page.setup().unwrap();
                add_trace(&row, &at, 0, setup, page.theme(), &mut canvas);
                let words = length(&route);
                let whole = |run: &tornante_draw::canvas::Run| run.line.text() == words.as_bytes();
                assert!(canvas.runs.iter().any(whole), "{words:?} is cut");
                let drawn = canvas.traces[0].bounds();
                assert!(
                    drawn.width() >= 20,
                    "{words:?}: {drawn:?} still shows a shape"
                );
            }
        }
    }

    #[test]
    fn a_full_route_list_fits_the_canvas_in_both_row_sizes() {
        let at = Scaled::of(240, 320);
        let shape = outline((65535, 32768));
        let route = Some(Route::new("Lake loop", 42_300, 310, true, Some(shape)));
        for &(large, visible) in &[(false, ROWS), (true, LARGE_ROWS)] {
            let mut rows = [None; ROWS];
            for (index, row) in rows.iter_mut().enumerate() {
                let note = if index == 0 {
                    Note::None
                } else {
                    Note::Route((index - 1) as u8)
                };
                *row = Some(Row {
                    name: "No route",
                    note,
                    focused: index == 1,
                });
            }
            let page = Page(Setup {
                title: Title::Route,
                rows,
                large,
                routes: [route; 5],
                ..Setup::EMPTY
            });
            let mut canvas = Canvas::default();
            let title = Placed {
                rect: Rect16::of(Rect {
                    left: 0,
                    top: 0,
                    right: 240,
                    bottom: at.unit(usize::from(LAYOUT.space.top_line)),
                }),
                node: 0,
                form: 0,
            };
            SetupTitle::prepare(Head::List, &title, &at, &page, &mut canvas);
            let row = Placed {
                rect: Rect16::of(Rect {
                    left: 0,
                    top: 20,
                    right: 240,
                    bottom: 20
                        + at.unit(usize::from(LAYOUT.space.item) + usize::from(LAYOUT.space.rule)),
                }),
                node: 0,
                form: 0,
            };
            for slot in 0..visible {
                SetupRow::prepare(Slot(slot as u8), &row, &at, &page, &mut canvas);
                add_trace(
                    &row,
                    &at,
                    slot as u8,
                    page.setup().unwrap(),
                    page.theme(),
                    &mut canvas,
                );
            }
            canvas.assert_kept("a full route list");
            assert_eq!(canvas.traces.len(), visible - 1);
            assert!(canvas.shapes.len() <= 29, "shapes stay in the canvas");
            assert!(canvas.runs.len() <= 28, "runs stay in the canvas");
        }
    }
}
