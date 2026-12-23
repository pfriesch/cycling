//! The battery page's own battery: the large graphic and its charge over the
//! line of time left, then a card of the battery's age and one log session.
use crate::compose::data::Data;
use crate::compose::kit::charge;
use crate::compose::kit::facts::{Line, card_width, draw_card};
use crate::compose::kit::px;
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use crate::screens::battery::{DETAIL_WIDEST, Hours, SESSION_WIDEST};
use crate::screens::sensors::{Charge, LineFace, own_line};
use core::fmt::Write;
use firmware_shell::rendering::font::{Face, SPILL};
use tornante_draw::canvas::Canvas;
use tornante_draw::chrome::{Align, Rect};
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::LAYOUT;

pub struct BatteryHead;
pub struct BatteryCard;

fn own_line_widest(at: &Scaled) -> usize {
    let (label, note) = (at.face(LAYOUT.face.label), at.face(LAYOUT.face.note));
    [
        own_line(true, None),
        own_line(false, Some(u16::MAX)),
        own_line(false, None),
    ]
    .into_iter()
    .map(|line| {
        let face = match line.face {
            LineFace::Label => label,
            LineFace::Note => note,
        };
        face.fit_width(line.text.as_bytes())
    })
    .max()
    .unwrap_or(0)
}

fn full_text(minutes: Option<u16>) -> Text<16> {
    let mut text = Text::new();
    match minutes {
        Some(minutes) => {
            let _ = write!(text, "{}", Hours(minutes));
        }
        None => {
            let _ = text.push_str("--");
        }
    }
    text
}

fn health_text(health: Option<u8>) -> Text<16> {
    let mut text = Text::new();
    match health {
        Some(percent) => {
            let _ = write!(text, "about {percent}%");
        }
        None => {
            let _ = text.push_str("after 3 rides");
        }
    }
    text
}

fn cycles_text(tenths: u32) -> Text<16> {
    let tenths = tenths.min(99_999);
    let mut text = Text::new();
    let _ = write!(text, "{}.{}", tenths / 10, tenths % 10);
    text
}

fn card_width_needed(at: &Scaled) -> usize {
    let note = at.face(LAYOUT.face.note);
    let full = full_text(Some(u16::MAX));
    let health = health_text(Some(100));
    let after = health_text(None);
    let cycles = cycles_text(99_999);
    let labels = [
        note.fit_width(b"Full charge lasts"),
        note.fit_width(b"Health"),
        note.fit_width(b"Full charges"),
    ];
    let values = [
        note.fit_width(full.as_bytes()).max(note.fit_width(b"--")),
        note.fit_width(health.as_bytes())
            .max(note.fit_width(after.as_bytes())),
        note.fit_width(cycles.as_bytes()),
    ];
    let sum = labels
        .into_iter()
        .zip(values)
        .map(|(label, value)| label + value)
        .max()
        .unwrap_or(0);
    card_width(at, 0, sum)
}

impl Tile for BatteryHead {
    type Arg = ();
    const NAME: &'static str = "battery head";

    fn forms((): (), at: &Scaled) -> Forms {
        let space = &LAYOUT.space;
        let pair = charge::hero_width(at) + px(at, space.pad) + charge::widest_charge_width(at);
        let width = pair.max(own_line_widest(at));
        let height =
            charge::hero_height(at) + px(at, space.gap) + at.face(LAYOUT.face.label).fit_height();
        forms(&[Form {
            width: (2 * px(at, space.gutter) + width) as u16,
            height: height as u16,
            shapes: 7,
            runs: 3,
        }])
    }

    fn prepare((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(battery) = data.battery_page() else {
            return;
        };
        let theme = data.theme();
        let rect = placed.rect.rect();
        let charge = Charge::of_percent(battery.percent());
        let color = if battery.charging() && battery.percent().is_some() {
            theme.good
        } else {
            theme.tone(charge.tone())
        };
        let hero_height = charge::hero_height(at);
        let hero_rect = Rect {
            bottom: rect.top + hero_height,
            ..rect
        };
        charge::hero(out, at, theme, hero_rect, charge, color);
        let line = own_line(battery.charging(), battery.minutes_left());
        let face = match line.face {
            LineFace::Label => at.face(LAYOUT.face.label),
            LineFace::Note => at.face(LAYOUT.face.note),
        };
        let base = hero_rect.bottom + px(at, LAYOUT.space.gap) + face.fit_height();
        let centre = rect.left + rect.width().saturating_sub(SPILL) / 2;
        out.fit(
            &[face],
            line.text.as_bytes(),
            rect.width(),
            centre,
            base,
            Align::Center,
            theme.tone(line.tone),
        );
    }
}

impl Tile for BatteryCard {
    type Arg = ();
    const NAME: &'static str = "battery card";

    fn forms((): (), at: &Scaled) -> Forms {
        let space = &LAYOUT.space;
        let note: &Face = at.face(LAYOUT.face.note);
        let card = card_width_needed(at);
        let session = note.fit_width(SESSION_WIDEST);
        let detail = note.fit_width(DETAIL_WIDEST);
        let width =
            card.max(2 * px(at, space.gutter) + session.max(detail)) + 2 * px(at, space.gap);
        let height = 3 * px(at, space.dense_row)
            + px(at, space.gutter)
            + note.fit_height()
            + px(at, space.gap)
            + note.fit_height();
        forms(&[Form {
            width: width as u16,
            height: height as u16,
            shapes: 3,
            runs: 8,
        }])
    }

    fn prepare((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(battery) = data.battery_page() else {
            return;
        };
        let theme = data.theme();
        let rect = placed.rect.rect();
        let margin = px(at, LAYOUT.space.gap);
        let rect = Rect {
            left: rect.left + margin,
            right: rect.right.saturating_sub(margin),
            ..rect
        };
        let row = px(at, LAYOUT.space.dense_row);
        let card_rect = Rect {
            bottom: rect.top + 3 * row,
            ..rect
        };
        let full = full_text(battery.full_minutes());
        let health = health_text(battery.health());
        let cycles = cycles_text(battery.cycles_tenths());
        let full_color = if battery.full_minutes().is_some() {
            theme.text
        } else {
            theme.sub
        };
        let health_color = if battery.health().is_some() {
            theme.text
        } else {
            theme.sub
        };
        let lines = [
            Line {
                label: b"Full charge lasts",
                value: full.as_bytes(),
                color: full_color,
            },
            Line {
                label: b"Health",
                value: health.as_bytes(),
                color: health_color,
            },
            Line {
                label: b"Full charges",
                value: cycles.as_bytes(),
                color: theme.text,
            },
        ];
        draw_card(
            out,
            at,
            theme,
            card_rect,
            LAYOUT.space.dense_row,
            lines.into_iter(),
        );
        let note = at.face(LAYOUT.face.note);
        let left = rect.left + px(at, LAYOUT.space.gutter);
        let room = rect.width().saturating_sub(2 * px(at, LAYOUT.space.gutter));
        let session_top = card_rect.bottom + px(at, LAYOUT.space.gutter);
        let session_base = session_top + note.fit_height();
        if !battery.session().is_empty() {
            out.fit(
                &[note],
                battery.session().as_bytes(),
                room,
                left,
                session_base,
                Align::Left,
                theme.text,
            );
        }
        let detail_top = session_top + note.fit_height() + px(at, LAYOUT.space.gap);
        let detail_base = detail_top + note.fit_height();
        if !battery.detail().is_empty() {
            out.fit(
                &[note],
                battery.detail().as_bytes(),
                room,
                left,
                detail_base,
                Align::Left,
                theme.sub,
            );
        }
    }
}
