//! The top of a sensor's page: a large battery graphic beside its charge,
//! over one line of what the battery means. FORGET? shows a trash on a red
//! disc over the question.
use crate::compose::data::Data;
use crate::compose::kit::charge;
use crate::compose::kit::px;
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use crate::screens::sensors::{
    Charge, Groupset, LineFace, NAMES, Part, Selected, detail_line, names,
};
use core::fmt::Write;
use firmware_shell::rendering::font::SPILL;
use tornante_domain::sensors::ant::BatteryStatus;
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::{Align, Rect};
use tornante_draw::icons::{Icon, StaticIcon, Symbol};
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::{LAYOUT, Theme};

pub struct SensorHead;

pub const UNKNOWN_MAKER: &str = "ANT+ sensor";
const FORGET_NOTE: &str = "It stops reconnecting";

fn question(sensor: Selected) -> Text<32> {
    let long = names(sensor.identity.device_type).long;
    let (first, rest) = long.split_at(1);
    let first = char::from(first.as_bytes()[0].to_ascii_lowercase());
    let mut text = Text::new();
    let _ = write!(text, "Forget {first}{rest}?");
    text
}

fn forget_baselines(at: &Scaled) -> (usize, usize, usize) {
    let space = &LAYOUT.space;
    let (heading, note) = (at.face(LAYOUT.face.heading), at.face(LAYOUT.face.note));
    let title = px(at, space.badge) + px(at, space.gap) + heading.fit_height();
    let subtitle = title + px(at, space.gap) + note.fit_height();
    let bottom = subtitle + usize::from(note.height - note.top - note.cap);
    (title, subtitle, bottom)
}

fn widest_detail_line(at: &Scaled) -> usize {
    let (label, note) = (at.face(LAYOUT.face.label), at.face(LAYOUT.face.note));
    let groupset = |minutes_left, seen| Groupset {
        percent: Some(100),
        minutes_left,
        seen,
        gears: None,
    };
    let cases = [
        detail_line(
            Charge::Percent(100),
            true,
            Some(groupset(Some(u32::MAX), None)),
        ),
        detail_line(Charge::Percent(100), true, Some(groupset(None, None))),
        detail_line(Charge::Level(BatteryStatus::Good), true, None),
        detail_line(Charge::Unknown, true, None),
        detail_line(
            Charge::Percent(100),
            false,
            Some(groupset(Some(u32::MAX), Some((31, "Dec")))),
        ),
        detail_line(
            Charge::Percent(100),
            false,
            Some(groupset(None, Some((31, "Dec")))),
        ),
        detail_line(Charge::Percent(100), false, Some(groupset(None, None))),
        detail_line(Charge::Level(BatteryStatus::Critical), false, None),
        detail_line(Charge::Unknown, false, Some(groupset(None, None))),
    ];
    cases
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

fn disc(out: &mut Canvas, (cx, cy): (usize, usize), diameter: usize, color: u16) {
    out.shape(Shape::Disc {
        cx: (4 * cx) as i32,
        cy: (4 * cy) as i32,
        radius: (2 * diameter) as i32,
        color,
    });
}

fn icon_in(out: &mut Canvas, icon: &'static Icon, tile: Rect, color: u16) {
    let ink = icon.ink(0, 0);
    out.shape(Shape::Icon {
        icon: StaticIcon(icon),
        left: (tile.left + tile.right - ink.width()) / 2 - ink.left,
        top: (tile.top + tile.bottom - ink.height()) / 2 - ink.top,
        color,
    });
}

fn detail(
    out: &mut Canvas,
    at: &Scaled,
    theme: &Theme,
    rect: Rect,
    menu: &crate::screens::sensors::Menu,
    sensor: Selected,
) {
    let groupset = menu.groupset(sensor.identity);
    let charge = Charge::of_sensor(sensor, groupset);
    let known = charge != Charge::Unknown;
    let color = if !sensor.live() && known {
        theme.sub
    } else {
        theme.tone(charge.tone())
    };
    let hero_height = charge::hero_height(at);
    let hero_rect = Rect {
        bottom: rect.top + hero_height,
        ..rect
    };
    charge::hero(out, at, theme, hero_rect, charge, color);
    let line = detail_line(charge, sensor.live(), groupset);
    let face = match line.face {
        LineFace::Label => at.face(LAYOUT.face.label),
        LineFace::Note => at.face(LAYOUT.face.note),
    };
    let base = hero_rect.bottom + px(at, LAYOUT.space.gap) + face.fit_height();
    let color = theme.tone(line.tone);
    let text = line.text.as_bytes();
    if text.len() <= 24 {
        let centre = rect.left + rect.width().saturating_sub(SPILL) / 2;
        out.fit(
            &[face],
            text,
            rect.width(),
            centre,
            base,
            Align::Center,
            color,
        );
        return;
    }
    let at_space = text[..24]
        .iter()
        .rposition(|&byte| byte == b' ')
        .unwrap_or(24);
    let (first, rest) = (&text[..at_space], &text[at_space + 1..]);
    let gap = face.width(b" ");
    let total = face.width(first) + gap + face.width(rest);
    let left = rect.left + rect.width().saturating_sub(total) / 2;
    let first_run = out.fit(
        &[face],
        first,
        face.fit_width(first),
        left,
        base,
        Align::Left,
        color,
    );
    let after = first_run.left + face.width(first) + gap;
    out.fit(
        &[face],
        rest,
        rect.right.saturating_sub(after),
        after,
        base,
        Align::Left,
        color,
    );
}

fn forget(out: &mut Canvas, at: &Scaled, theme: &Theme, rect: Rect, sensor: Selected) {
    let centre = rect.left + rect.width().saturating_sub(SPILL) / 2;
    let middle = (rect.left + rect.right) / 2;
    let badge = px(at, LAYOUT.space.badge);
    let tile = Rect {
        left: middle - badge / 2,
        top: rect.top,
        right: middle - badge / 2 + badge,
        bottom: rect.top + badge,
    };
    disc(out, (middle, rect.top + badge / 2), badge, theme.bad);
    icon_in(out, at.art.symbol(Symbol::Trash), tile, theme.on_tone);
    let (heading, note) = (at.face(LAYOUT.face.heading), at.face(LAYOUT.face.note));
    let (title_base, subtitle_base, _) = forget_baselines(at);
    out.fit(
        &[heading, at.face(LAYOUT.face.label)],
        question(sensor).as_bytes(),
        rect.width(),
        centre,
        rect.top + title_base,
        Align::Center,
        theme.text,
    );
    out.fit(
        &[note],
        FORGET_NOTE.as_bytes(),
        rect.width(),
        centre,
        rect.top + subtitle_base,
        Align::Center,
        theme.sub,
    );
}

impl Tile for SensorHead {
    type Arg = Part;
    const NAME: &'static str = "sensor head";

    fn forms(part: Part, at: &Scaled) -> Forms {
        let space = &LAYOUT.space;
        let gutters = 2 * px(at, space.gutter);
        let (width, height, shapes, runs) = match part {
            Part::Detail => {
                let pair =
                    charge::hero_width(at) + px(at, space.pad) + charge::widest_charge_width(at);
                let width = pair.max(widest_detail_line(at));
                let line = at.face(LAYOUT.face.label).fit_height();
                (
                    width,
                    charge::hero_height(at) + px(at, space.gap) + line,
                    7,
                    3,
                )
            }
            Part::Forget => {
                let label = at.face(LAYOUT.face.label);
                let longest = NAMES.iter().map(|names| label.width(names.long.as_bytes()));
                let title = label.fit_width(b"Forget ?") + longest.max().unwrap_or(0);
                let note = at.face(LAYOUT.face.note).fit_width(FORGET_NOTE.as_bytes());
                (gutters + title.max(note), forget_baselines(at).2, 2, 2)
            }
        };
        forms(&[Form {
            width: width as u16,
            height: height as u16,
            shapes,
            runs,
        }])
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
            Part::Forget => forget(out, at, theme, rect, sensor),
        }
    }
}
