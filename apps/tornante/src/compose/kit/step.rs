//! A line of the workout step: its name, how many of the block's repeats
//! are done and the target it asks for; the reading the target checks as
//! the page's hero, with whether it is on target; the time left beside
//! another reading; or the next step, its zone as a square before it.
use super::{px, specs};
use crate::compose::data::{Data, Metric as Reading, Reads};
use crate::compose::input::Action;
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use crate::screens::ride::Training;
use crate::screens::ride::workout::{clock, km, unit};
use core::fmt::Write;
use firmware_shell::rendering::font::{Face, FaceRole, SPILL};
use tornante_domain::workout::model::{Intensity, Length, Metric};
use tornante_domain::workout::player::{Compliance, Left, TestReadout};
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::{Align, Rect};
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::{LAYOUT, Theme};

pub struct StepTile;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    Title,
    Reading,
    Left,
    Next,
}

#[derive(Debug)]
pub struct Spec {
    pub name: &'static str,
    pub shows: Shows,
}

impl Spec {
    pub const fn label(&self) -> &'static str {
        self.name
    }
}

specs! {
    /// A line of the workout step. Ids: Workout 64–127.
    pub enum Step: Spec {
        Title = 64 => Spec { name: "TITLE", shows: Shows::Title },
        Reading = 65 => Spec { name: "READING", shows: Shows::Reading },
        Left = 66 => Spec { name: "LEFT", shows: Shows::Left },
        Next = 67 => Spec { name: "NEXT", shows: Shows::Next },
    }
}

/// The hero's slot in its own face, then in each face a longer reading
/// steps down to: one digit more a step, so a sprint drops a face whole
/// rather than cut.
const HERO_SLOTS: [&[u8]; 3] = [b"888", b"8888", b"65535"];
const LEFT_SLOT: &[u8] = b"88:88";
const NEXT_SLOT: &[u8] = b"88:88";
const HERO_FACES: [FaceRole; 4] = [
    LAYOUT.face.hero,
    LAYOUT.face.hero_narrow,
    LAYOUT.face.digits,
    LAYOUT.face.digits_small,
];
/// The hero's looks, best first.
const HERO_LOOKS: usize = HERO_FACES.len() - 1;
const ON_TARGET: &[u8] = b"ON TARGET";
const DONE: &[u8] = b"Workout done";
/// The longest words over the step's time.
const LAP_TO_START: &[u8] = b"LAP TO START";

/// The step's name in sentence case.
const fn name(intensity: Intensity) -> &'static str {
    match intensity {
        Intensity::Warmup => "Warm up",
        Intensity::Work => "Work",
        Intensity::Recovery => "Recover",
        Intensity::Cooldown => "Cool down",
        Intensity::Test => "Test",
    }
}

/// The unit over the hero, `W 3S` for the smoothed power.
const fn said(metric: Metric) -> &'static [u8] {
    match metric {
        Metric::Power => b"W 3S",
        metric => unit(metric),
    }
}

/// The reading beside the time left: heart rate, or power while the step
/// already checks heart rate.
const fn beside(metric: Metric) -> (Reading, &'static [u8]) {
    match metric {
        Metric::Heart => (Reading::Power, b"PWR 3S W"),
        Metric::Power | Metric::Cadence => (Reading::Heart, b"HEART BPM"),
    }
}

fn tone(metric: Metric, theme: &Theme) -> u16 {
    match metric {
        Metric::Power => theme.power,
        Metric::Heart => theme.heart,
        Metric::Cadence => theme.cadence,
    }
}

fn checked(training: &Training) -> Metric {
    (training.now.band).map_or(Metric::Power, |band| band.metric)
}

/// Look `form`'s face for the hero and the faces a longer reading steps
/// down to.
fn hero_faces(form: usize, at: &Scaled) -> [&'static Face; 3] {
    let last = HERO_FACES.len() - 1;
    [0, 1, 2].map(|step| at.face(HERO_FACES[(form + step).min(last)]))
}

impl Tile for StepTile {
    type Arg = Step;
    const NAME: &'static str = "step";

    fn reads(step: Step) -> Option<Reads> {
        (step.spec().shows == Shows::Reading).then_some(Reads::Target)
    }

    fn forms(step: Step, at: &Scaled) -> Forms {
        let space = &LAYOUT.space;
        let gutters = 2 * px(at, space.gutter);
        let gap = px(at, space.gap);
        let (label, tag) = (at.face(LAYOUT.face.label), at.face(LAYOUT.face.tag));
        match step.spec().shows {
            Shows::Title => {
                // Beside a radar on a small panel both step down a face.
                let note = at.face(LAYOUT.face.note);
                let words = note
                    .fit_width(b"Recover 8/8")
                    .max(note.fit_width(name(Intensity::Cooldown).as_bytes()));
                forms(&[Form {
                    width: (gutters + words + gap + note.fit_width(b"888-888 W")) as u16,
                    height: label.fit_height() as u16,
                    shapes: 0,
                    runs: 2,
                }])
            }
            Shows::Reading => (0..HERO_LOOKS)
                .map(|form| {
                    let faces = hero_faces(form, at);
                    let number = faces
                        .iter()
                        .zip(HERO_SLOTS)
                        .map(|(face, slot)| face.width(slot))
                        .max()
                        .unwrap_or(0);
                    Form {
                        width: (gutters + number + tag.ink_width(ON_TARGET)) as u16,
                        height: faces[0].fit_height() as u16,
                        shapes: 0,
                        runs: 3,
                    }
                })
                .collect(),
            Shows::Left => {
                let digits = at.face(LAYOUT.face.digits);
                let small = at.face(LAYOUT.face.digits_small);
                let time = tag.fit_width(LAP_TO_START).max(small.fit_width(LEFT_SLOT));
                let reading = tag.fit_width(b"HEART BPM").max(small.fit_width(b"888"));
                forms(&[Form {
                    width: (gutters + time + gap + reading) as u16,
                    height: (tag.fit_height() + gap + digits.fit_height()) as u16,
                    shapes: 0,
                    runs: 4,
                }])
            }
            Shows::Next => {
                let note = at.face(LAYOUT.face.note);
                let name = Intensity::ALL
                    .iter()
                    .map(|&intensity| note.fit_width(name(intensity).as_bytes()))
                    .max()
                    .unwrap_or(0);
                forms(&[Form {
                    width: (gutters
                        + tag.fit_width(b"NEXT")
                        + 3 * gap
                        + px(at, space.dot)
                        + label.fit_width(NEXT_SLOT)
                        + name) as u16,
                    height: label.fit_height() as u16,
                    shapes: 1,
                    runs: 3,
                }])
            }
        }
    }

    fn action(step: Step) -> Option<Action> {
        (step.spec().shows == Shows::Left).then_some(Action::ExtendStep)
    }

    fn prepare(step: Step, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(training) = data.training() else {
            return;
        };
        let gutter = px(at, LAYOUT.space.gutter);
        let rect = placed.rect.rect();
        let rect = Rect {
            left: rect.left + gutter,
            right: rect.right - gutter,
            ..rect
        };
        let theme = data.theme();
        match step.spec().shows {
            Shows::Title => title(training, rect, at, theme, out),
            Shows::Reading => {
                let faces = hero_faces(usize::from(placed.form), at);
                reading(training, rect, faces, at, theme, out);
            }
            Shows::Left => left(training, rect, at, data, out),
            Shows::Next if !training.done => next(training, rect, at, theme, out),
            Shows::Next => {}
        }
    }
}

/// What the step asks for: its range, a ramp's stage, or a test's running
/// number.
fn target(training: &Training) -> (Text<24>, bool) {
    let now = &training.now;
    let mut text = Text::new();
    let _ = match (now.ramp_watts, now.band, now.test) {
        (Some(watts), Some(_), _) => write!(text, "{watts} W"),
        (None, Some(band), _) => {
            let unit = match band.metric {
                Metric::Power => "W",
                Metric::Heart => "bpm",
                Metric::Cadence => "rpm",
            };
            if band.low == band.high {
                write!(text, "{} {unit}", band.low)
            } else {
                write!(text, "{}-{} {unit}", band.low, band.high)
            }
        }
        (_, None, Some(TestReadout::Average(watts))) => write!(text, "Avg {watts} W"),
        (_, None, Some(TestReadout::BestMinute(watts))) => write!(text, "Best {watts} W"),
        (_, None, None) => Ok(()),
    };
    (text, now.band.is_none())
}

fn title(training: &Training, rect: Rect, at: &Scaled, theme: &Theme, out: &mut Canvas) {
    let (label, note) = (at.face(LAYOUT.face.label), at.face(LAYOUT.face.note));
    let base = rect.bottom;
    if training.done {
        let width = rect.width();
        out.fit(
            &[label],
            DONE,
            width,
            rect.left,
            base,
            Align::Left,
            theme.text,
        );
        return;
    }
    let (asks, plain) = target(training);
    let color = if plain {
        theme.sub
    } else {
        tone(checked(training), theme)
    };
    let mut room = rect.width();
    if !asks.as_str().is_empty() {
        let text = asks.as_bytes();
        let run = out.fit(
            &[label, note],
            text,
            room,
            rect.right,
            base,
            Align::Right,
            color,
        );
        room = run
            .left
            .saturating_sub(rect.left + px(at, LAYOUT.space.gap));
    }
    let played = &training.now.played;
    let name = name(played.step.intensity);
    let mut words = Text::<24>::new();
    if played.of > 1 {
        let repeat = played.repetition + 1;
        let _ = write!(words, "{name} {repeat} of {}", played.of);
        if label.fit_width(words.as_bytes()) > room {
            words = Text::new();
            let _ = write!(words, "{name} {repeat}/{}", played.of);
        }
    } else {
        let _ = words.push_str(name);
    }
    out.fit(
        &[label, note, at.face(LAYOUT.face.tag)],
        words.as_bytes(),
        room,
        rect.left,
        base,
        Align::Left,
        theme.text,
    );
}

fn reading(
    training: &Training,
    rect: Rect,
    faces: [&'static Face; 3],
    at: &Scaled,
    theme: &Theme,
    out: &mut Canvas,
) {
    let now = &training.now;
    let metric = checked(training);
    let tag = at.face(LAYOUT.face.tag);
    let column = tag.fit_width(ON_TARGET);
    let mut value = Text::<12>::new();
    let _ = match now.reading {
        Some(reading) => write!(value, "{reading}"),
        None => value.push_str("--"),
    };
    let run = out.fit(
        &faces,
        value.as_bytes(),
        (rect.width() + SPILL).saturating_sub(tag.ink_width(ON_TARGET)),
        rect.left,
        rect.bottom,
        Align::Left,
        tone(metric, theme),
    );
    // The unit's capitals start level with the digits.
    let digits = usize::from(run.line.face().cap);
    let unit_base = rect.bottom - digits + usize::from(tag.cap);
    let mut say = |text: &[u8], base, color| {
        out.fit(&[tag], text, column, rect.right, base, Align::Right, color);
    };
    say(said(metric), unit_base, theme.sub);
    match now.compliance.filter(|_| !training.done) {
        Some(Compliance::In) => say(ON_TARGET, rect.bottom, theme.good),
        Some(Compliance::Under) => say(b"TOO LOW", rect.bottom, theme.warn),
        Some(Compliance::Over) => say(b"TOO HIGH", rect.bottom, theme.warn),
        None => {}
    }
}

fn left(training: &Training, rect: Rect, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
    let theme = data.theme();
    let tag = at.face(LAYOUT.face.tag);
    let digits = [
        at.face(LAYOUT.face.digits),
        at.face(LAYOUT.face.digits_mid),
        at.face(LAYOUT.face.digits_small),
    ];
    let title_base = rect.top + tag.fit_height();
    let base = rect.bottom;

    let metric = checked(training);
    let (reading, name) = beside(metric);
    let mut value = Text::<12>::new();
    reading.write(data.metric(reading), &mut value);
    let color = match reading {
        Reading::Power => theme.power,
        _ => theme.heart,
    };
    let room = tag.fit_width(name).max(digits[0].fit_width(b"888"));
    let right = rect.right;
    out.fit(&[tag], name, room, right, title_base, Align::Right, color);
    let run = out.fit(
        &digits,
        value.as_bytes(),
        room,
        right,
        base,
        Align::Right,
        color,
    );
    if training.done {
        return;
    }

    let now = &training.now;
    let mut value = Text::<12>::new();
    let words: &[u8] = match now.left {
        Left::Secs(secs) => {
            clock(&mut value, secs);
            b"LEFT"
        }
        Left::Metres(metres) => {
            km(&mut value, metres);
            b"KM LEFT"
        }
        Left::Open(secs) => {
            clock(&mut value, secs);
            let starts_test = now
                .next
                .is_some_and(|next| next.step.intensity == Intensity::Test);
            if starts_test {
                LAP_TO_START
            } else {
                b"LAP TO END"
            }
        }
    };
    let room = run
        .left
        .saturating_sub(rect.left + px(at, LAYOUT.space.gap));
    let x = rect.left;
    out.fit(&[tag], words, room, x, title_base, Align::Left, theme.sub);
    out.fit(
        &digits,
        value.as_bytes(),
        room,
        x,
        base,
        Align::Left,
        theme.text,
    );
}

fn next(training: &Training, rect: Rect, at: &Scaled, theme: &Theme, out: &mut Canvas) {
    let space = &LAYOUT.space;
    let gap = px(at, space.gap);
    let (left, right) = (rect.left, rect.right);
    let (label, tag) = (at.face(LAYOUT.face.label), at.face(LAYOUT.face.tag));
    let base = rect.bottom;
    let said = out.fit(
        &[tag],
        b"NEXT",
        right - left,
        left,
        base,
        Align::Left,
        theme.sub,
    );
    let mut x = said.left + tag.ink_width(b"NEXT") + gap;
    let Some(played) = training.now.next else {
        out.fit(
            &[label],
            b"Finish",
            right.saturating_sub(x),
            x,
            base,
            Align::Left,
            theme.text,
        );
        return;
    };
    let dot = px(at, space.dot);
    let middle = base - label.cap as usize / 2;
    out.shape(Shape::Bar {
        rect: Rect {
            left: x,
            right: x + dot,
            top: middle - dot / 2,
            bottom: middle - dot / 2 + dot,
        },
        radius: px(at, LAYOUT.radius.bar),
        color: theme.zone(training.next_zone),
    });
    x += dot + gap;
    let mut value = Text::<12>::new();
    match played.step.length {
        Length::Time(secs) => clock(&mut value, u32::from(secs)),
        Length::Distance(metres) => {
            let _ = write!(value, "{}.{} km", metres / 1000, metres % 1000 / 100);
        }
        Length::Open => {}
    }
    if !value.as_bytes().is_empty() {
        let run = out.fit(
            &[label],
            value.as_bytes(),
            right.saturating_sub(x),
            x,
            base,
            Align::Left,
            theme.text,
        );
        x = run.left + label.ink_width(run.line.text()) + gap;
    }
    // Beside a radar on a small panel two words may not fit: the first says
    // enough.
    let whole = name(played.step.intensity);
    let words = if tag.fit_width(whole.as_bytes()) <= right.saturating_sub(x) {
        whole
    } else {
        whole.split(' ').next().unwrap_or(whole)
    };
    out.fit(
        &[label, at.face(LAYOUT.face.note), tag],
        words.as_bytes(),
        right.saturating_sub(x),
        x,
        base,
        Align::Left,
        theme.text,
    );
}
