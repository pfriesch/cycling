//! Under a sensor's battery line, a card of facts: its state, the live value
//! it reports or its maker, and its number and link or voltage. FORGET? keeps
//! a card of what it forgets.
use super::sensor_head::UNKNOWN_MAKER;
use crate::compose::data::Data;
use crate::compose::kit::facts::{Line, card_width, draw_card};
use crate::compose::kit::px;
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use crate::screens::sensors::{
    CalibrationNote, Connection, Menu, Part, Selected, WheelNote, gear_text, reading, reading_text,
    widest,
};
use core::fmt::Write;
use tornante_domain::sensors::ant::device_type;
use tornante_draw::canvas::Canvas;
use tornante_draw::chrome::Rect;
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::{LAYOUT, Theme, Tone};

pub struct SensorFacts;

const FORGET: [&str; 2] = ["Sensor", "ID"];
const LINK: &str = "ANT+";
const WIDEST_MAKER: &str = "Specialized";

fn text(words: &str) -> Text<24> {
    let mut text = Text::new();
    let _ = text.push_str(words);
    text
}

fn state(menu: &Menu, sensor: Selected) -> (Text<24>, Tone) {
    if let Some(note) = menu.calibration() {
        return (text(note.text().as_str()), note.tone());
    }
    let (words, tone) = match menu.wheel_check() {
        Some(note) => (note.text(), note.tone()),
        None => sensor.state(),
    };
    (text(words), tone)
}

fn value_row(menu: &Menu, sensor: Selected) -> (&'static str, Text<24>, Tone) {
    let kind = sensor.identity.device_type;
    if matches!(kind, device_type::SHIFTING | device_type::SHIFTING_DI2) {
        return match gear_text(menu.groupset(sensor.identity).and_then(|g| g.gears), true) {
            Some(gears) => ("Gear", gears, Tone::Text),
            None => ("Gear", text("--"), Tone::Sub),
        };
    }
    if let Some(reading) = reading(kind) {
        let value = reading_text(reading, sensor.reading);
        return if value.as_str().is_empty() {
            (reading_name(kind), text("--"), Tone::Sub)
        } else {
            (reading_name(kind), value, reading.tone)
        };
    }
    let maker = sensor.product.maker().unwrap_or(UNKNOWN_MAKER);
    ("Maker", text(maker), Tone::Text)
}

const fn reading_name(kind: u8) -> &'static str {
    match kind {
        device_type::POWER => "Power",
        device_type::HEART_RATE => "Heart rate",
        device_type::SPEED => "Speed",
        device_type::SPEED_CADENCE | device_type::CADENCE => "Cadence",
        _ => "Value",
    }
}

fn id_row(menu: &Menu, sensor: Selected) -> Text<24> {
    let mut line = Text::new();
    let id = menu.identity_label(sensor.identity);
    match sensor.volts() {
        Some(volts) => {
            let _ = write!(line, "{} · {} V", id.as_str(), volts.as_str());
        }
        None => {
            let _ = write!(line, "{} · {LINK}", id.as_str());
        }
    }
    line
}

fn inset(at: &Scaled, rect: Rect) -> Rect {
    let margin = px(at, LAYOUT.space.gap);
    Rect {
        left: rect.left + margin,
        right: rect.right.saturating_sub(margin),
        ..rect
    }
}

fn detail(out: &mut Canvas, at: &Scaled, theme: &Theme, rect: Rect, menu: &Menu, sensor: Selected) {
    let rect = inset(at, rect);
    let (status, status_tone) = state(menu, sensor);
    let (value_label, value, value_tone) = value_row(menu, sensor);
    let id = id_row(menu, sensor);
    let lines = [
        Line {
            label: b"Status",
            value: status.as_bytes(),
            color: theme.tone(status_tone),
        },
        Line {
            label: value_label.as_bytes(),
            value: value.as_bytes(),
            color: theme.tone(value_tone),
        },
        Line {
            label: b"ID",
            value: id.as_bytes(),
            color: theme.text,
        },
    ];
    draw_card(
        out,
        at,
        theme,
        rect,
        LAYOUT.space.dense_row,
        lines.into_iter(),
    );
}

fn forget(out: &mut Canvas, at: &Scaled, theme: &Theme, rect: Rect, menu: &Menu, sensor: Selected) {
    let maker = sensor.product.maker().unwrap_or(UNKNOWN_MAKER);
    let mut id = text(menu.identity_label(sensor.identity).as_str());
    let _ = write!(id, " · {LINK}");
    let values = [text(maker), id];
    let lines = FORGET.iter().zip(&values).map(|(label, value)| Line {
        label: label.as_bytes(),
        value: value.as_bytes(),
        color: theme.text,
    });
    draw_card(out, at, theme, inset(at, rect), LAYOUT.space.row, lines);
}

fn widest_state(at: &Scaled) -> usize {
    let note = at.face(LAYOUT.face.note);
    let notes = CalibrationNote::ALL.map(|note| note.text());
    let states = Connection::ALL.map(Connection::text);
    let wheel = WheelNote::ALL.map(WheelNote::text);
    let fixed = states.iter().chain(&wheel);
    widest::of(note, fixed.map(|words| words.as_bytes()))
        .max(widest::of(note, notes.iter().map(|note| note.as_bytes())))
}

fn reading_width(at: &Scaled, kind: u8) -> Option<usize> {
    let note = at.face(LAYOUT.face.note);
    let reading = reading(kind)?;
    let number = reading
        .metric
        .extremes()
        .iter()
        .map(|text| note.fit_width(text.as_bytes()))
        .max()
        .unwrap_or(0);
    Some(number + note.fit_width(reading.unit.as_bytes()))
}

fn widest_id(at: &Scaled) -> usize {
    let note = at.face(LAYOUT.face.note);
    widest::identity(note).max(note.width(b"65535.255"))
        + note
            .fit_width(b" \xc2\xb7 2.9 V")
            .max(note.fit_width(b" \xc2\xb7 ANT+"))
}

fn detail_width(at: &Scaled) -> usize {
    let note = at.face(LAYOUT.face.note);
    let width = |label: &[u8], value: usize| note.fit_width(label) + value;
    let cadence = reading_width(at, device_type::SPEED_CADENCE)
        .into_iter()
        .chain(reading_width(at, device_type::CADENCE))
        .max()
        .unwrap_or(0);
    let gears = note.fit_width(b"-- - --").max(note.fit_width(b"8 - 8"));
    let makers = note
        .fit_width(UNKNOWN_MAKER.as_bytes())
        .max(note.fit_width(WIDEST_MAKER.as_bytes()));
    let rows = [
        width(b"Status", widest_state(at)),
        width(b"Power", reading_width(at, device_type::POWER).unwrap_or(0)),
        width(
            b"Heart rate",
            reading_width(at, device_type::HEART_RATE).unwrap_or(0),
        ),
        width(b"Cadence", cadence),
        width(b"Speed", reading_width(at, device_type::SPEED).unwrap_or(0)),
        width(b"Gear", gears),
        width(b"Maker", makers),
        width(b"ID", widest_id(at)),
    ];
    card_width(at, 0, rows.into_iter().max().unwrap_or(0))
}

impl Tile for SensorFacts {
    type Arg = Part;
    const NAME: &'static str = "sensor facts";

    fn forms(part: Part, at: &Scaled) -> Forms {
        let note = at.face(LAYOUT.face.note);
        let form = match part {
            Part::Detail => Form {
                width: (detail_width(at) + 2 * px(at, LAYOUT.space.gap)) as u16,
                height: (3 * px(at, LAYOUT.space.dense_row)) as u16,
                shapes: 3,
                runs: 6,
            },
            Part::Forget => {
                let label = widest::of(note, FORGET.iter().map(|label| label.as_bytes()));
                let face = at.face(LAYOUT.face.label);
                let id = widest::identity(face) + face.width(b" \xc2\xb7 ANT+");
                let value = face.fit_width(UNKNOWN_MAKER.as_bytes()).max(id);
                Form {
                    width: (card_width(at, label, value) + 2 * px(at, LAYOUT.space.gap)) as u16,
                    height: (FORGET.len() * px(at, LAYOUT.space.row)) as u16,
                    shapes: FORGET.len() as u8,
                    runs: 2 * FORGET.len() as u8,
                }
            }
        };
        forms(&[form])
    }

    fn prepare(part: Part, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(menu) = data.sensors() else {
            return;
        };
        let Some(sensor) = menu.shown() else {
            return;
        };
        let theme = data.theme();
        let rect = placed.rect.rect();
        match part {
            Part::Detail => detail(out, at, theme, rect, menu, sensor),
            Part::Forget => forget(out, at, theme, rect, menu, sensor),
        }
    }
}
