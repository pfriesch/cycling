//! A prepared screen: text runs and shapes laid out once per frame, then
//! painted a display row at a time.
//!
//! Screens build a `Canvas` in `prepare` from measured text (`Line::fit`)
//! and the shapes of `docs/ui.md`, so placement is decided once and painting
//! only fills spans and blends glyph runs. `pixel` is the per-pixel original
//! that tests hold `paint` to, and `assert_laid_out` is the layout sweep's
//! check.
use super::chrome::{
    Align, Label, Line, Rect, Ring, Row, SECONDARY, blend, paint_disc_over, paint_rounded_over,
    rounded,
};
#[cfg(any(test, feature = "testing"))]
use super::chrome::{Look, Shown, disc};
use super::icons::StaticIcon;
use super::scaled::Scaled;
use firmware_shell::rendering::font::{Face, FaceRole, SPILL};
use firmware_shell::shell::Parts;
use heapless::Vec;

/// Text on a canvas: up to 24 characters.
pub type Run = Label<24>;

/// Columns kept clear between neighbouring runs, their spill included.
pub const GAP: usize = 8 + SPILL;

#[derive(Clone, Copy, Debug, Hash)]
pub enum Shape {
    /// A surface text may sit on: a field, a pad, a selected card.
    Panel {
        rect: Rect,
        radius: usize,
        color: u16,
    },
    /// A mark of its own, such as a chart bar: text never covers it.
    Bar {
        rect: Rect,
        radius: usize,
        color: u16,
    },
    /// A bar in two colours: the first left of column `split`, the second
    /// from it, as a zone gauge's segment lit up to where a reading falls.
    Split {
        rect: Rect,
        radius: usize,
        split: usize,
        colors: [u16; 2],
    },
    /// The outline of a rounded box, `width` thick inside `rect`: a focus
    /// ring over whatever it frames.
    Frame {
        rect: Rect,
        radius: usize,
        width: u8,
        color: u16,
    },
    /// A disc around (cx, cy) of `radius`, all in quarter pixels.
    Disc {
        cx: i32,
        cy: i32,
        radius: i32,
        color: u16,
    },
    /// An arc of a ring with round ends (`chrome::Ring`); `ends` caches
    /// where its ends are, so painting needs no trigonometry.
    Ring {
        ring: Ring,
        ends: [(i32, i32); 2],
        color: u16,
    },
    /// A play triangle filling `rect`, its flat side on the left.
    Play { rect: Rect, color: u16 },
    /// An icon in one colour with its square's top-left corner at
    /// (`left`, `top`): a mark of its own, like a bar.
    Icon {
        icon: StaticIcon,
        left: usize,
        top: usize,
        color: u16,
    },
}

impl Shape {
    /// The box the shape can cover.
    pub fn bounds(&self) -> Rect {
        match *self {
            Self::Panel { rect, .. }
            | Self::Bar { rect, .. }
            | Self::Split { rect, .. }
            | Self::Frame { rect, .. }
            | Self::Play { rect, .. } => rect,
            Self::Disc { cx, cy, radius, .. } => Rect {
                left: ((cx - radius - 2) / 4).max(0) as usize,
                top: ((cy - radius - 2) / 4).max(0) as usize,
                right: ((cx + radius + 2) / 4 + 1) as usize,
                bottom: ((cy + radius + 2) / 4 + 1) as usize,
            },
            Self::Ring { ring, .. } => ring.bounds(),
            Self::Icon {
                icon, left, top, ..
            } => icon.ink(left, top),
        }
    }

    /// A ring arc in `color`.
    pub fn ring(ring: Ring, color: u16) -> Self {
        Self::Ring {
            ring,
            ends: ring.ends(),
            color,
        }
    }

    fn paint(&self, row: &mut Row) {
        match *self {
            Self::Panel {
                rect,
                radius,
                color,
            }
            | Self::Bar {
                rect,
                radius,
                color,
            } => paint_bar(row, rect, radius, color),
            Self::Split {
                rect,
                radius,
                split,
                colors: [left, right],
            } => {
                paint_bar(&mut row.within(rect.left..split), rect, radius, left);
                paint_bar(&mut row.within(split..rect.right), rect, radius, right);
            }
            Self::Frame {
                rect,
                radius,
                width,
                color,
            } => {
                let y = row.y();
                if !(rect.top..rect.bottom).contains(&y) {
                    return;
                }
                let ink = row.ink(color);
                row.each_over(rect.left..rect.right, |x, under| {
                    let coverage = framed(rect, radius, usize::from(width), x, y);
                    (coverage > 0).then(|| blend(ink, under, coverage))
                });
            }
            Self::Disc {
                cx,
                cy,
                radius,
                color,
            } => paint_disc_over(row, (cx, cy, radius), color),
            Self::Ring { ring, ends, color } => ring.paint(row, &ends, color),
            Self::Play { rect, color } => {
                if let Some(width) = play_width(rect, row.y()) {
                    row.span(rect.left..rect.left + width, color);
                }
            }
            Self::Icon {
                icon,
                left,
                top,
                color,
            } => icon.paint(row, left, top, color),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    fn pixel(&self, look: Look, x: usize, y: usize, under: Shown) -> Option<Shown> {
        let (coverage, color) = match *self {
            Self::Panel {
                rect,
                radius,
                color,
            }
            | Self::Bar {
                rect,
                radius,
                color,
            } => (rounded(rect, fitted(rect, radius), x, y), color),
            Self::Split {
                rect,
                radius,
                split,
                colors: [left, right],
            } => (
                rounded(rect, fitted(rect, radius), x, y),
                if x < split { left } else { right },
            ),
            Self::Frame {
                rect,
                radius,
                width,
                color,
            } => (framed(rect, radius, usize::from(width), x, y), color),
            Self::Disc {
                cx,
                cy,
                radius,
                color,
            } => (disc(x, y, cx, cy, radius), color),
            Self::Ring { ring, ends, color } => (ring.coverage(x, y, &ends), color),
            Self::Play { rect, color } => {
                let inside = x >= rect.left
                    && play_width(rect, y).is_some_and(|width| x - rect.left < width);
                (if inside { 15 } else { 0 }, color)
            }
            Self::Icon {
                icon,
                left,
                top,
                color,
            } => return icon.pixel(x, y, left, top, look.ink(color), under),
        };
        (coverage > 0).then(|| blend(look.ink(color), under, coverage))
    }
}

/// Points a trace keeps.
pub const TRACE_POINTS: usize = 32;
/// The trace's stroke half width and antialias reach, in quarter pixels.
const TRACE_HALF: i32 = 3;
const TRACE_REACH: i32 = TRACE_HALF + 2;

/// A polyline in `rect`, its points in the unit square: x east, y south,
/// `0` to `255`. Painted anti-aliased in `color` over what lies beneath.
/// Points are kept at 6 bits a coordinate, well inside a line's own width
/// on a thumbnail, so the view that holds five of them stays on its stack
/// budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Trace {
    rect: Rect,
    color: u16,
    len: u8,
    /// [`TRACE_POINTS`] points of 12 bits, x then y.
    points: [u8; TRACE_POINTS * 12 / 8],
}

impl Trace {
    /// A trace through `points`; none without two points, with more than
    /// [`TRACE_POINTS`], or in an empty box.
    pub fn new(rect: Rect, color: u16, points: &[(u8, u8)]) -> Option<Self> {
        if !(2..=TRACE_POINTS).contains(&points.len()) || rect.width() == 0 || rect.height() == 0 {
            return None;
        }
        let mut trace = Self {
            rect,
            color,
            len: points.len() as u8,
            points: [0; TRACE_POINTS * 12 / 8],
        };
        for (index, &(u, v)) in points.iter().enumerate() {
            trace.pack(index, u, v);
        }
        Some(trace)
    }

    fn pack(&mut self, index: usize, u: u8, v: u8) {
        let quantize = |value: u8| ((u16::from(value) * 63 + 127) / 255) as u32;
        let value = quantize(u) | quantize(v) << 6;
        let bit = index * 12;
        let byte = bit / 8;
        let shift = bit % 8;
        let mut word = u32::from(self.points[byte]);
        if let Some(&high) = self.points.get(byte + 1) {
            word |= u32::from(high) << 8;
        }
        let mask = 0xfff << shift;
        let word = (word & !mask) | value << shift;
        self.points[byte] = (word & 0xff) as u8;
        if let Some(high) = self.points.get_mut(byte + 1) {
            *high = (word >> 8) as u8;
        }
    }

    /// The box it can cover, stroke included.
    pub fn bounds(&self) -> Rect {
        Rect {
            left: self.rect.left.saturating_sub(2),
            top: self.rect.top.saturating_sub(2),
            right: self.rect.right + 2,
            bottom: self.rect.bottom + 2,
        }
    }

    /// Point `index` in quarter pixels of the panel.
    fn at(&self, index: usize) -> (i32, i32) {
        let bit = index * 12;
        let byte = bit / 8;
        let shift = bit % 8;
        let mut word = u32::from(self.points[byte]) >> shift;
        if let Some(&high) = self.points.get(byte + 1) {
            word |= u32::from(high) << (8 - shift);
        }
        let u = (word & 0x3f) as i32;
        let v = ((word >> 6) & 0x3f) as i32;
        let x = 4 * self.rect.left as i32 + 2 + u * 4 * (self.rect.width() as i32 - 1) / 63;
        let y = 4 * self.rect.top as i32 + 2 + v * 4 * (self.rect.height() as i32 - 1) / 63;
        (x, y)
    }

    fn paint(&self, row: &mut Row) {
        let y = row.y();
        let bounds = self.bounds();
        if y < bounds.top || y >= bounds.bottom {
            return;
        }
        let y4 = 4 * y as i32 + 2;
        let ink = row.ink(self.color);
        for index in 0..usize::from(self.len) - 1 {
            let (ax, ay) = self.at(index);
            let (bx, by) = self.at(index + 1);
            let (lo_y, hi_y) = if ay < by { (ay, by) } else { (by, ay) };
            if y4 + TRACE_REACH < lo_y || y4 - TRACE_REACH > hi_y {
                continue;
            }
            let (lo_x, hi_x) = if ax < bx { (ax, bx) } else { (bx, ax) };
            let (left, right) = pixel_columns(lo_x - TRACE_REACH, hi_x + TRACE_REACH);
            if left >= right {
                continue;
            }
            row.each_over(left..right, |x, under| {
                let px4 = 4 * x as i32 + 2;
                match segment_coverage(ax, ay, bx, by, px4, y4) {
                    0 => None,
                    coverage => Some(blend(ink, under, coverage)),
                }
            });
        }
    }

    #[cfg(any(test, feature = "testing"))]
    fn pixel(&self, look: Look, x: usize, y: usize, under: Shown) -> Option<Shown> {
        let bounds = self.bounds();
        if !bounds.contains(x, y) {
            return None;
        }
        let (px4, py4) = (4 * x as i32 + 2, 4 * y as i32 + 2);
        let ink = look.ink(self.color);
        let mut color = under;
        let mut painted = false;
        for index in 0..usize::from(self.len) - 1 {
            let (ax, ay) = self.at(index);
            let (bx, by) = self.at(index + 1);
            match segment_coverage(ax, ay, bx, by, px4, py4) {
                0 => {}
                coverage => {
                    color = blend(ink, color, coverage);
                    painted = true;
                }
            }
        }
        painted.then_some(color)
    }
}

/// Pixel columns whose centres lie between quarter-pixel columns `min` and
/// `max`.
fn pixel_columns(min: i32, max: i32) -> (usize, usize) {
    let left = (min + 1).div_euclid(4).max(0) as usize;
    let right = ((max - 2).div_euclid(4) + 1).max(0) as usize;
    (left, right.max(left))
}

/// Coverage 0..=15 of the segment from `a` to `b` at a pixel centre, all in
/// quarter pixels.
fn segment_coverage(ax: i32, ay: i32, bx: i32, by: i32, px: i32, py: i32) -> u8 {
    const INNER2: i32 = (TRACE_HALF - 2) * (TRACE_HALF - 2);
    const OUTER2: i32 = TRACE_REACH * TRACE_REACH;
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let (qx, qy) = if len2 == 0 {
        (ax, ay)
    } else {
        let (vx, vy) = (px - ax, py - ay);
        let dot = vx * dx + vy * dy;
        if dot <= 0 {
            (ax, ay)
        } else if dot >= len2 {
            (bx, by)
        } else {
            let t = dot * 256 / len2;
            (ax + dx * t / 256, ay + dy * t / 256)
        }
    };
    let (ex, ey) = (px - qx, py - qy);
    let d2 = ex * ex + ey * ey;
    if d2 <= INNER2 {
        15
    } else if d2 >= OUTER2 {
        0
    } else {
        ((OUTER2 - d2) * 15 / (OUTER2 - INNER2)) as u8
    }
}

type Part<'a> = (&'a [Shape], &'a [Trace], &'a [Run]);

fn paint((shapes, traces, runs): Part<'_>, row: &mut Row) {
    for shape in shapes {
        shape.paint(row);
    }
    for trace in traces {
        trace.paint(row);
    }
    for run in runs {
        run.paint(row);
    }
}

#[cfg(any(test, feature = "testing"))]
fn pixel(
    (shapes, traces, runs): Part<'_>,
    look: Look,
    x: usize,
    y: usize,
    background: Shown,
) -> Shown {
    let mut color = background;
    for shape in shapes {
        if let Some(pixel) = shape.pixel(look, x, y, color) {
            color = pixel;
        }
    }
    for trace in traces {
        if let Some(pixel) = trace.pixel(look, x, y, color) {
            color = pixel;
        }
    }
    for run in runs {
        if let Some(pixel) = run.pixel(look, x, y, color) {
            color = pixel;
        }
    }
    color
}

/// The columns a play triangle covers on row `y`: none outside it, at
/// least one inside.
fn play_width(rect: Rect, y: usize) -> Option<usize> {
    let (rows, wide) = (rect.height() as i32, rect.width() as i32);
    let gy = y.checked_sub(rect.top)? as i32;
    (gy < rows).then(|| ((wide * (rows - (2 * gy - (rows - 1)).abs()) / rows) as usize).max(1))
}

pub fn paint_bar(row: &mut Row, rect: Rect, radius: usize, color: u16) {
    if !(rect.top..rect.bottom).contains(&row.y()) {
        return;
    }
    let radius = fitted(rect, radius);
    let color = row.ink(color);
    paint_rounded_over(row, rect, radius, 0, |x, y, under| {
        let coverage = rounded(rect, radius, x, y);
        (coverage > 0).then(|| blend(color, under, coverage))
    })
}

/// Coverage of a rounded box's outline: the box less the box inside it.
fn framed(rect: Rect, radius: usize, width: usize, x: usize, y: usize) -> u8 {
    let radius = fitted(rect, radius);
    let hole = rounded(rect.inset(width), radius.saturating_sub(width), x, y);
    rounded(rect, radius, x, y).saturating_sub(hole)
}

/// A corner radius no larger than half the shape's shorter side.
const fn fitted(rect: Rect, radius: usize) -> usize {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let half = if width < height { width } else { height } / 2;
    if radius < half { radius } else { half }
}

/// Runs and shapes in paint order: shapes first, then traces, then text over them.
#[derive(Clone, Default, Hash)]
pub struct Canvas {
    pub shapes: Vec<Shape, 29>,
    pub traces: Vec<Trace, 5>,
    pub runs: Vec<Run, 28>,
    cover: Option<(u8, u8, u8)>,
    /// Shapes, traces and runs that found the canvas full: the layout check
    /// fails a frame that lost any, where firmware quietly paints without them.
    #[cfg(any(test, feature = "invariants"))]
    dropped: usize,
}

impl Canvas {
    pub const EMPTY: Self = Self {
        shapes: Vec::new(),
        traces: Vec::new(),
        runs: Vec::new(),
        cover: None,
        #[cfg(any(test, feature = "invariants"))]
        dropped: 0,
    };

    pub fn start_cover(&mut self, (shapes, runs): (usize, usize)) {
        self.shapes.truncate(self.shapes.capacity() - shapes);
        self.runs.truncate(self.runs.capacity() - runs);
        self.cover = Some((
            self.shapes.len() as u8,
            self.traces.len() as u8,
            self.runs.len() as u8,
        ));
    }

    fn split(&self) -> (Part<'_>, Part<'_>) {
        let (shapes, traces, runs) = self.cover.map_or(
            (self.shapes.len(), self.traces.len(), self.runs.len()),
            |(s, t, r)| (usize::from(s), usize::from(t), usize::from(r)),
        );
        let (under_shapes, over_shapes) = self.shapes.split_at(shapes);
        let (under_traces, over_traces) = self.traces.split_at(traces);
        let (under_runs, over_runs) = self.runs.split_at(runs);
        (
            (under_shapes, under_traces, under_runs),
            (over_shapes, over_traces, over_runs),
        )
    }

    pub fn shape(&mut self, shape: Shape) {
        if self.shapes.push(shape).is_err() {
            self.drop_one();
        }
    }

    pub fn trace(&mut self, trace: Trace) {
        if self.traces.push(trace).is_err() {
            self.drop_one();
        }
    }

    /// Place `run`; returns it for neighbours to measure from.
    pub fn run(&mut self, run: Run) -> Run {
        if self.runs.push(run).is_err() {
            self.drop_one();
        }
        run
    }

    #[cfg(any(test, feature = "invariants"))]
    fn drop_one(&mut self) {
        self.dropped += 1;
    }

    #[cfg(not(any(test, feature = "invariants")))]
    fn drop_one(&mut self) {}

    /// Fail a canvas that lost a shape, trace or run to its capacity.
    #[cfg(any(test, feature = "invariants"))]
    #[track_caller]
    pub fn assert_kept(&self, what: impl core::fmt::Display) {
        assert!(
            self.dropped == 0,
            "{what}: {} shapes, traces or runs found the canvas full",
            self.dropped
        );
    }

    /// `text` in the largest of `faces` that fits `width`, placed by `align`
    /// at `x` with its capitals ending on `base`.
    #[allow(clippy::too_many_arguments)]
    pub fn fit(
        &mut self,
        faces: &[&'static Face],
        text: &[u8],
        width: usize,
        x: usize,
        base: usize,
        align: Align,
        color: u16,
    ) -> Run {
        self.run(on_baseline(
            Line::fit(faces, text, width),
            x,
            base,
            align,
            color,
        ))
    }

    /// A caption in `SECONDARY` whose capitals end on `base`, cut to `width`,
    /// in the caption face of `at`'s step.
    pub fn caption(
        &mut self,
        at: &Scaled,
        text: &[u8],
        width: usize,
        x: usize,
        base: usize,
        align: Align,
    ) -> Run {
        let face = at.face(FaceRole::Caption);
        self.fit(&[face], text, width, x, base, align, SECONDARY)
    }

    pub fn paint(&self, row: &mut Row) {
        paint(self.split().0, row);
    }

    pub fn paint_cover(&self, row: &mut Row) {
        paint(self.split().1, row);
    }

    pub fn parts(&self, parts: &mut Parts) {
        for shape in &self.shapes {
            let bounds = shape.bounds();
            parts.add(bounds.top..bounds.bottom, shape);
        }
        for trace in &self.traces {
            let bounds = trace.bounds();
            parts.add(bounds.top..bounds.bottom, trace);
        }
        for run in &self.runs {
            parts.add(run.top..run.bottom(), run);
        }
    }

    /// Drop what `rows` covers, down to the first row it leaves clear, so
    /// nothing shows cut off below it or stranded off its panel.
    pub fn hide(&mut self, rows: core::ops::Range<usize>) {
        let mut cut = rows.end;
        while let Some(bottom) = self
            .spans()
            .filter(|&(top, bottom)| top < cut && cut < bottom)
            .map(|(_, bottom)| bottom)
            .max()
        {
            cut = bottom;
        }
        let shown = |top: usize, bottom: usize| bottom <= rows.start || cut <= top;
        self.shapes.retain(|shape| {
            let bounds = shape.bounds();
            shown(bounds.top, bounds.bottom)
        });
        self.traces.retain(|trace| {
            let bounds = trace.bounds();
            shown(bounds.top, bounds.bottom)
        });
        self.runs.retain(|run| shown(run.top, run.bottom()));
    }

    /// Drop what lies wholly inside `rows`, which something paints over;
    /// what reaches past them keeps showing there.
    pub fn hide_within(&mut self, rows: core::ops::Range<usize>) {
        let shown = |top: usize, bottom: usize| top < rows.start || rows.end < bottom;
        self.shapes.retain(|shape| {
            let bounds = shape.bounds();
            shown(bounds.top, bounds.bottom)
        });
        self.traces.retain(|trace| {
            let bounds = trace.bounds();
            shown(bounds.top, bounds.bottom)
        });
        self.runs.retain(|run| shown(run.top, run.bottom()));
    }

    /// Drop the runs that cross `rows` and the shapes wholly inside them;
    /// a shape that reaches past them keeps showing where nothing covers it.
    pub fn hide_words(&mut self, rows: core::ops::Range<usize>) {
        let clear = |top: usize, bottom: usize| bottom <= rows.start || rows.end <= top;
        self.runs.retain(|run| clear(run.top, run.bottom()));
        self.shapes.retain(|shape| {
            let bounds = shape.bounds();
            bounds.top < rows.start || rows.end < bounds.bottom
        });
        self.traces.retain(|trace| {
            let bounds = trace.bounds();
            bounds.top < rows.start || rows.end < bounds.bottom
        });
    }

    fn spans(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let shapes = self.shapes.iter().map(|shape| shape.bounds());
        let shapes = shapes.map(|bounds| (bounds.top, bounds.bottom));
        let traces = self.traces.iter().map(|trace| trace.bounds());
        let traces = traces.map(|bounds| (bounds.top, bounds.bottom));
        shapes
            .chain(traces)
            .chain(self.runs.iter().map(|run| (run.top, run.bottom())))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn pixel(&self, look: Look, x: usize, y: usize, background: Shown) -> Shown {
        pixel(self.split().0, look, x, y, background)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn cover_pixel(&self, look: Look, x: usize, y: usize, background: Shown) -> Shown {
        pixel(self.split().1, look, x, y, background)
    }

    /// Whether some run reads exactly `text`.
    #[cfg(any(test, feature = "testing"))]
    pub fn shows(&self, text: &str) -> bool {
        self.runs
            .iter()
            .any(|run| run.line.text() == text.as_bytes())
    }

    /// The run that reads exactly `text`.
    #[cfg(any(test, feature = "testing"))]
    pub fn find(&self, text: &str) -> Option<&Run> {
        self.runs
            .iter()
            .find(|run| run.line.text() == text.as_bytes())
    }

    /// Runs whole, inside `bounds`, apart from each other and from bars
    /// (but for a label wholly on one);
    /// every shape inside `bounds`; and each of `want` shown whole.
    #[cfg(any(test, feature = "testing"))]
    #[track_caller]
    pub fn assert_laid_out(&self, bounds: Rect, want: &[&str], what: &str) {
        self.assert_laid_out_at(&super::scaled::BASE, bounds, want, what);
    }

    /// `assert_laid_out`, with the word gap at `at`'s step.
    #[cfg(any(test, feature = "testing"))]
    #[track_caller]
    pub fn assert_laid_out_at(&self, at: &Scaled, bounds: Rect, want: &[&str], what: &str) {
        use super::chrome::layout::{assert_apart_at, assert_shown, text};
        self.assert_kept(what);
        let texts: std::vec::Vec<_> = self.runs.iter().filter_map(text).collect();
        assert_apart_at(at, &texts, bounds, what);
        // Bars may touch each other (a chart), so check each against text.
        for shape in &self.shapes {
            let b = shape.bounds();
            let inside = b.left >= bounds.left
                && b.top >= bounds.top
                && b.right <= bounds.right
                && b.bottom <= bounds.bottom;
            assert!(inside, "{what}: {shape:?} leaves {bounds:?}");
            if matches!(shape, Shape::Bar { .. } | Shape::Icon { .. }) {
                // A label on a bar, such as a zone chip's, sits wholly inside it.
                let on = |r: &Rect| {
                    r.left > b.left && r.right < b.right && r.top > b.top && r.bottom < b.bottom
                };
                let mut both = std::vec![(std::string::String::from("bar"), b)];
                both.extend(texts.iter().filter(|(_, r)| !on(r)).cloned());
                assert_apart_at(at, &both, bounds, what);
            }
        }
        for trace in &self.traces {
            let b = trace.bounds();
            let inside = b.left >= bounds.left
                && b.top >= bounds.top
                && b.right <= bounds.right
                && b.bottom <= bounds.bottom;
            assert!(inside, "{what}: a trace leaves {bounds:?}");
            let mut both = std::vec![(std::string::String::from("trace"), b)];
            both.extend(texts.iter().cloned());
            assert_apart_at(at, &both, bounds, what);
        }
        assert_shown(&texts, want, what);
    }
}

/// A run whose capitals end on `base`.
pub fn on_baseline(line: Line<24>, x: usize, base: usize, align: Align, color: u16) -> Run {
    let face = line.face();
    let top = base - face.fit_height();
    Label::new(line, x, top, align, color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chrome::{BLACK, POWER, WHITE};
    use crate::look::look;
    use crate::theme::Style;

    #[test]
    fn shape_edges_blend_over_the_shapes_beneath() {
        let fill = Rect {
            left: 0,
            top: 0,
            right: 40,
            bottom: 40,
        };
        let mut canvas = Canvas::default();
        canvas.shape(Shape::Bar {
            rect: fill,
            radius: 0,
            color: POWER,
        });
        canvas.shape(Shape::Disc {
            cx: 80,
            cy: 80,
            radius: 12,
            color: WHITE,
        });
        canvas.shape(Shape::Bar {
            rect: Rect {
                left: 4,
                top: 2,
                right: 12,
                bottom: 4,
            },
            radius: 1,
            color: WHITE,
        });
        for style in crate::theme::Style::ALL {
            assert_edges_blend_over_the_shapes_beneath(&canvas, look(style));
        }
    }

    fn assert_edges_blend_over_the_shapes_beneath(canvas: &Canvas, look: Look) {
        let (black, white, power) = (look.ink(BLACK), look.ink(WHITE), look.ink(POWER));
        let mut edges = 0;
        for y in 0..40 {
            let mut pixels = [black.0; 40];
            canvas.paint(&mut Row::new(y, &mut pixels).looked(look));
            for (x, &painted) in pixels.iter().enumerate() {
                let painted = Shown(painted);
                assert_eq!(painted, canvas.pixel(look, x, y, black), "({x}, {y})");
                let coverage = canvas.shapes[1..]
                    .iter()
                    .map(|shape| match *shape {
                        Shape::Disc { cx, cy, radius, .. } => disc(x, y, cx, cy, radius),
                        Shape::Bar { rect, radius, .. } => {
                            rounded(rect, fitted(rect, radius), x, y)
                        }
                        Shape::Panel { .. }
                        | Shape::Play { .. }
                        | Shape::Split { .. }
                        | Shape::Frame { .. }
                        | Shape::Ring { .. }
                        | Shape::Icon { .. } => 0,
                    })
                    .max()
                    .unwrap_or(0);
                if (1..15).contains(&coverage) {
                    edges += 1;
                    assert_eq!(painted, blend(white, power, coverage), "({x}, {y})");
                    assert_ne!(painted, blend(white, black, coverage), "({x}, {y})");
                }
            }
        }
        assert!(edges > 8, "the disc and the cap have edges");
    }

    #[test]
    fn a_trace_paints_like_its_pixels_and_a_cover_hides_it() {
        let rect = Rect {
            left: 12,
            top: 10,
            right: 72,
            bottom: 70,
        };
        let points = [(0, 128), (60, 20), (140, 210), (255, 255)];
        let trace = Trace::new(rect, WHITE, &points).unwrap();
        let mut canvas = Canvas::default();
        canvas.trace(trace);
        let night = look(Style::NIGHT);
        let bg = Shown(0);
        let bounds = trace.bounds();
        let mut ink = 0;
        for y in 0..80 {
            let mut pixels = [0u16; 80];
            canvas.paint(&mut Row::new(y, &mut pixels).looked(night));
            for (x, &pixel) in pixels.iter().enumerate() {
                let painted = Shown(pixel);
                assert_eq!(painted, canvas.pixel(night, x, y, bg), "({x}, {y})");
                if painted != bg {
                    ink += 1;
                }
            }
        }
        assert!(ink > 80, "the trace draws");

        let mut covered = Canvas::default();
        covered.trace(trace);
        covered.start_cover((1, 0));
        covered.shape(Shape::Panel {
            rect,
            radius: 0,
            color: POWER,
        });
        let cover = night;
        let panel = cover.ink(POWER);
        for y in bounds.top..bounds.bottom {
            let mut pixels = [0u16; 80];
            let mut base = Row::new(y, &mut pixels);
            let mut row = base.looked(cover);
            covered.paint(&mut row);
            covered.paint_cover(&mut row);
            for (x, &pixel) in pixels
                .iter()
                .enumerate()
                .take(bounds.right.min(80))
                .skip(bounds.left)
            {
                if rect.contains(x, y) {
                    assert_eq!(Shown(pixel), panel, "covered at ({x}, {y})");
                    assert_eq!(covered.cover_pixel(cover, x, y, bg), panel);
                }
            }
        }
        // A trace after the cover belongs to it.
        let mut over = Canvas::default();
        over.start_cover((0, 0));
        over.trace(trace);
        for y in bounds.top..bounds.bottom {
            let mut pixels = [0u16; 80];
            over.paint(&mut Row::new(y, &mut pixels).looked(cover));
            assert!(pixels.iter().all(|&pixel| pixel == 0), "not under");
            let mut pixels = [0u16; 80];
            over.paint_cover(&mut Row::new(y, &mut pixels).looked(cover));
            for (x, &pixel) in pixels.iter().enumerate() {
                assert_eq!(
                    Shown(pixel),
                    over.cover_pixel(cover, x, y, bg),
                    "({x}, {y})"
                );
            }
        }
    }
}
