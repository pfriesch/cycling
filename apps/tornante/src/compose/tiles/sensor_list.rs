use crate::compose::data::Data;
use crate::compose::kit::charge::{small_glyph, small_width};
use crate::compose::kit::px;
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use crate::screens::sensors::{
    Charge, List, Menu, Row, Selected, gear_text, list_time_left, names, reading, reading_text,
    widest,
};
use core::fmt::Write;
use device_api::ant::Identity;
use firmware_shell::rendering::font::Face;
use tornante_domain::sensors::ant::device_type;
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::{Align, Rect};
use tornante_draw::icons::{Icon, Sensor, Size, StaticIcon, Symbol};
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::{LAYOUT, Theme, Tone};

pub struct SensorList;

pub const SHOWN: usize = 5;

fn height(row: Row, at: &Scaled) -> usize {
    let space = &LAYOUT.space;
    px(at, if row.short() { space.row } else { space.item })
}

/// The rows `list` shows in `rect`, each with its index and its box.
pub fn placed(
    menu: &Menu,
    list: List,
    rect: Rect,
    at: &Scaled,
) -> heapless::Vec<(usize, Row, Rect), SHOWN> {
    let rect = Rect {
        top: rect.top + px(at, LAYOUT.space.rule),
        ..rect
    };
    let tall = |index: usize| menu.rows(list).nth(index).map_or(0, |row| height(row, at));
    let focus = menu.focus(list).unwrap_or(0);
    let mut first = focus;
    let mut used = tall(focus);
    while first > 0 && focus - first + 1 < SHOWN && used + tall(first - 1) <= rect.height() {
        first -= 1;
        used += tall(first);
    }
    let mut shown = heapless::Vec::new();
    let mut top = rect.top;
    for (index, row) in menu.rows(list).enumerate().skip(first) {
        let bottom = top + height(row, at);
        if bottom > rect.bottom
            || shown
                .push((
                    index,
                    row,
                    Rect {
                        top,
                        bottom,
                        ..rect
                    },
                ))
                .is_err()
        {
            break;
        }
        top = bottom;
    }
    shown
}

pub(super) fn rule_under(out: &mut Canvas, at: &Scaled, theme: &Theme, rect: Rect) {
    out.shape(Shape::Bar {
        rect: Rect {
            top: rect.bottom - px(at, LAYOUT.space.rule),
            ..rect
        },
        radius: 0,
        color: theme.rule,
    });
}

pub(super) fn icon_at(out: &mut Canvas, icon: &'static Icon, left: usize, rect: Rect, color: u16) {
    let top = rect.top + (rect.height() - usize::from(icon.size)) / 2;
    out.shape(Shape::Icon {
        icon: StaticIcon(icon),
        left,
        top,
        color,
    });
}

fn right_edge(rect: Rect, at: &Scaled) -> usize {
    rect.right - px(at, LAYOUT.space.gutter) - px(at, LAYOUT.space.ring)
}

fn baselines(rect: Rect, name: &Face, under: &Face, at: &Scaled) -> (usize, usize) {
    let gap = px(at, LAYOUT.space.gap);
    let block = usize::from(name.cap) + gap + usize::from(under.cap);
    let first = rect.top + (rect.height() - block) / 2 + usize::from(name.cap);
    (first, first + gap + usize::from(under.cap))
}

fn reading_piece(menu: &Menu, sensor: Selected) -> Option<(Text<24>, Tone)> {
    if !sensor.live() {
        return None;
    }
    let kind = sensor.identity.device_type;
    let mut piece = Text::<24>::new();
    let tone = if matches!(kind, device_type::SHIFTING | device_type::SHIFTING_DI2) {
        match gear_text(menu.groupset(sensor.identity).and_then(|g| g.gears), false) {
            Some(gear) => {
                let _ = write!(piece, " · {}", gear.as_str());
                Tone::Text
            }
            None => {
                let _ = piece.push_str(" · --");
                Tone::Sub
            }
        }
    } else {
        let metric = reading(kind)?;
        let value = reading_text(metric, sensor.reading);
        if value.as_str().is_empty() {
            let _ = piece.push_str(" · --");
            Tone::Sub
        } else {
            let _ = write!(piece, " · {}", value.as_str());
            metric.tone
        }
    };
    Some((piece, tone))
}

struct RowInfo<'a> {
    icon: &'static Icon,
    icon_color: u16,
    name: &'a [u8],
    state: &'a str,
    state_tone: Tone,
    new: bool,
    reading: Option<(&'a [u8], Tone)>,
    charge: Charge,
    charge_color: u16,
    fill: u8,
    fill_color: u16,
    time_left: Option<&'a [u8]>,
}

struct Draw<'d> {
    at: &'d Scaled,
    theme: &'static Theme,
    menu: &'d Menu,
}

impl Draw<'_> {
    fn sensor_icon(&self, out: &mut Canvas, kind: u8, rect: Rect) -> usize {
        let sensor = super::sensor_icon(kind);
        let icon = self.at.art.sensor(sensor, Size::Small);
        let left = rect.left + px(self.at, LAYOUT.space.gutter);
        icon_at(out, icon, left, rect, self.theme.tone(sensor.tone()));
        left + usize::from(icon.size) + px(self.at, LAYOUT.space.pad)
    }

    fn device(&self, out: &mut Canvas, rect: Rect) {
        let at = self.at;
        let own = self.menu.own();
        let charge = Charge::of_percent(own.percent);
        let charge_color = self.theme.tone(charge.tone());
        let fill_color = if own.charging && own.percent.is_some() {
            self.theme.good
        } else {
            charge_color
        };
        let (state, state_tone) = if own.charging {
            ("Charging", Tone::Good)
        } else {
            ("", Tone::Sub)
        };
        let time = own
            .minutes_left
            .map(|minutes| list_time_left(u32::from(minutes)));
        let sensor = Sensor::Generic;
        let icon = at.art.sensor(sensor, Size::Small);
        let row = RowInfo {
            icon,
            icon_color: self.theme.tone(sensor.tone()),
            name: b"This device",
            state,
            state_tone,
            new: false,
            reading: None,
            charge,
            charge_color,
            fill: charge.fill(),
            fill_color,
            time_left: time.as_ref().map(|text| text.as_bytes()),
        };
        self.body(out, rect, row);
    }

    fn saved(&self, out: &mut Canvas, sensor: Selected, new: bool, rect: Rect) {
        let at = self.at;
        let kind = sensor.identity.device_type;
        let sensor_icon = super::sensor_icon(kind);
        let icon = at.art.sensor(sensor_icon, Size::Small);
        let charge = self.menu.charge(sensor);
        let known = charge != Charge::Unknown;
        let charge_color = if !sensor.live() && known {
            self.theme.sub
        } else {
            self.theme.tone(charge.tone())
        };
        let groupset = self.menu.groupset(sensor.identity);
        let time = groupset
            .and_then(|groupset| groupset.minutes_left)
            .map(list_time_left);
        let piece = reading_piece(self.menu, sensor);
        let name = self.menu.row_name(sensor);
        let (state, state_tone) = sensor.state();
        let row = RowInfo {
            icon,
            icon_color: self.theme.tone(sensor_icon.tone()),
            name: name.as_bytes(),
            state,
            state_tone,
            new,
            reading: piece.as_ref().map(|(text, tone)| (text.as_bytes(), *tone)),
            charge,
            charge_color,
            fill: charge.fill(),
            fill_color: charge_color,
            time_left: time.as_ref().map(|text| text.as_bytes()),
        };
        self.body(out, rect, row);
    }

    fn body(&self, out: &mut Canvas, rect: Rect, row: RowInfo) {
        let at = self.at;
        let face = &LAYOUT.face;
        let space = &LAYOUT.space;
        let (label, note) = (at.face(face.label), at.face(face.note));
        let left = rect.left + px(at, space.gutter);
        icon_at(out, row.icon, left, rect, row.icon_color);
        let text = left + usize::from(row.icon.size) + px(at, space.pad);
        let right = right_edge(rect, at);
        let (name_base, state_base) = baselines(rect, label, note, at);
        let gap = px(at, space.gap);
        let tight = px(at, space.tight);
        let charge = row.charge.text();
        let charge_bytes = charge.as_bytes();
        let charge_width = note.fit_width(charge_bytes);
        let glyph_width = small_width(at);
        let charge_group = glyph_width + tight + charge_width;
        let name = row.name;
        let name_room = right
            .saturating_sub(charge_group)
            .saturating_sub(text)
            .saturating_sub(gap);
        let name_fits = label.fit_width(name) <= name_room || note.fit_width(name) <= name_room;
        let time_width = row.time_left.map_or(0, |text| note.fit_width(text));
        let has_new = row.new;
        let has_time = row.time_left.is_some();
        let has_reading = row.reading.is_some();
        let choices = [
            (has_new, has_time, has_reading),
            (false, has_time, has_reading),
            (false, false, has_reading),
            (false, false, false),
        ];
        let state_room = |keep_time: bool| {
            let used = if keep_time { time_width + gap } else { 0 };
            right.saturating_sub(text).saturating_sub(used)
        };
        let mut chosen = None;
        for (keep_new, keep_time, keep_reading) in choices {
            let room = state_room(keep_time);
            let mut state = Text::<32>::new();
            if keep_new {
                let _ = state.push_str("New · ");
            }
            let _ = state.push_str(row.state);
            let mut line_width = note.fit_width(state.as_bytes());
            if keep_reading && let Some((reading, _)) = row.reading {
                line_width += note.width(reading);
            }
            if name_fits && line_width <= room {
                chosen = Some((keep_new, keep_time, keep_reading, room));
                break;
            }
        }
        let (keep_new, keep_time, keep_reading, room) =
            chosen.unwrap_or_else(|| (false, false, false, state_room(false)));
        let mut state_text = Text::<32>::new();
        if keep_new {
            let _ = state_text.push_str("New · ");
        }
        let _ = state_text.push_str(row.state);
        out.fit(
            &[label, note],
            name,
            name_room,
            text,
            name_base,
            Align::Left,
            self.theme.text,
        );
        let state_run = out.fit(
            &[note],
            state_text.as_bytes(),
            room,
            text,
            state_base,
            Align::Left,
            self.theme.tone(row.state_tone),
        );
        if keep_reading && let Some((reading, tone)) = row.reading {
            let after = state_run.left + note.width(state_text.as_bytes());
            out.fit(
                &[note],
                reading,
                right.saturating_sub(after),
                after,
                state_base,
                Align::Left,
                self.theme.tone(tone),
            );
        }
        let charge_run = out.fit(
            &[note],
            charge_bytes,
            right.saturating_sub(text),
            right,
            name_base,
            Align::Right,
            row.charge_color,
        );
        let glyph_right = charge_run.left.saturating_sub(tight);
        let middle = name_base.saturating_sub(usize::from(label.cap) / 2);
        small_glyph(
            out,
            at,
            self.theme,
            (glyph_right, middle),
            row.fill,
            row.fill_color,
        );
        if keep_time && let Some(time) = row.time_left {
            out.fit(
                &[note],
                time,
                right.saturating_sub(text),
                right,
                state_base,
                Align::Right,
                self.theme.sub,
            );
        }
    }

    fn add(&self, out: &mut Canvas, rect: Rect) {
        let at = self.at;
        let plus = at.art.plus;
        let left = rect.left + px(at, LAYOUT.space.gutter);
        let good = self.theme.good;
        icon_at(out, plus, left, rect, good);
        let text = left + usize::from(plus.size) + px(at, LAYOUT.space.pad);
        let label = self.at.face(LAYOUT.face.label);
        let base = rect.top + (rect.height() + usize::from(label.cap)) / 2;
        let room = rect.right.saturating_sub(text);
        out.fit(&[label], b"Add sensor", room, text, base, Align::Left, good);
    }

    fn added(&self, out: &mut Canvas, sensor: Selected, rect: Rect) {
        let at = self.at;
        let (label, note) = (
            self.at.face(LAYOUT.face.label),
            self.at.face(LAYOUT.face.note),
        );
        let text = self.sensor_icon(out, sensor.identity.device_type, rect);
        let mut right = right_edge(rect, at);
        let (state, tone) = sensor.state();
        if sensor.live() {
            let check = at.art.symbol(Symbol::CheckDisc);
            let left = right - usize::from(check.size);
            icon_at(out, check, left, rect, self.theme.good);
            right = left - px(at, LAYOUT.space.gap);
        }
        let middle = |face: &Face| rect.top + (rect.height() + usize::from(face.cap)) / 2;
        let shown = out.fit(
            &[note],
            state.as_bytes(),
            right - text,
            right,
            middle(note),
            Align::Right,
            self.theme.tone(tone),
        );
        let name = self.menu.row_name(sensor);
        let room = shown.left.saturating_sub(text + px(at, LAYOUT.space.gap));
        out.fit(
            &[label, note],
            name.as_bytes(),
            room,
            text,
            middle(label),
            Align::Left,
            self.theme.text,
        );
    }

    fn found(&self, out: &mut Canvas, identity: Identity, present: bool, bars: u8, rect: Rect) {
        let at = self.at;
        let (label, note) = (
            self.at.face(LAYOUT.face.label),
            self.at.face(LAYOUT.face.note),
        );
        let text = self.sensor_icon(out, identity.device_type, rect);
        let all = at.art.symbol(Symbol::Bars);
        let left = right_edge(rect, at) - usize::from(all.size);
        let lit = match bars {
            0 | 1 => Symbol::Bars1,
            2 => Symbol::Bars2,
            3 => Symbol::Bars3,
            _ => Symbol::Bars,
        };
        if lit != Symbol::Bars {
            icon_at(out, all, left, rect, self.theme.off);
        }
        icon_at(out, at.art.symbol(lit), left, rect, self.theme.text);
        let room = left.saturating_sub(text + px(at, LAYOUT.space.gap));
        let (name_base, under_base) = baselines(rect, label, note, at);
        let name = names(identity.device_type).short;
        out.fit(
            &[label, note],
            name.as_bytes(),
            room,
            text,
            name_base,
            Align::Left,
            self.theme.text,
        );
        let mut line = Text::<24>::new();
        if present {
            let id = self.menu.identity_label(identity);
            let _ = write!(line, "ID {} · ANT+", id.as_str());
        } else {
            let _ = line.push_str("Not seen");
        }
        out.fit(
            &[note, self.at.face(LAYOUT.face.tag)],
            line.as_bytes(),
            room,
            text,
            under_base,
            Align::Left,
            self.theme.sub,
        );
    }

    fn ring(&self, out: &mut Canvas, rect: Rect) {
        let (radius, ring) = (
            px(self.at, LAYOUT.radius.card),
            px(self.at, LAYOUT.space.ring),
        );
        out.shape(Shape::Panel {
            rect,
            radius,
            color: self.theme.focus,
        });
        out.shape(Shape::Panel {
            rect: rect.inset(ring),
            radius: radius - ring,
            color: self.theme.bg,
        });
    }
}

fn widest_saved(at: &Scaled) -> usize {
    let face = &LAYOUT.face;
    let space = &LAYOUT.space;
    let note = at.face(face.note);
    let names = crate::screens::sensors::NAMES
        .iter()
        .map(|names| names.short.as_bytes())
        .chain([b"This device".as_slice()]);
    let name_width = widest::of(note, names);
    let states = crate::screens::sensors::Connection::ALL
        .map(crate::screens::sensors::Connection::text)
        .into_iter()
        .map(str::as_bytes)
        .chain([b"Charging".as_slice()]);
    let state_width = widest::of(note, states);
    let charges = [
        b"100%".as_slice(),
        b"New".as_slice(),
        b"Good".as_slice(),
        b"OK".as_slice(),
        b"Low".as_slice(),
        b"Critical".as_slice(),
        b"--".as_slice(),
    ];
    let charge_width = widest::of(note, charges);
    let name_line =
        name_width + px(at, space.gap) + small_width(at) + px(at, space.tight) + charge_width;
    state_width.max(name_line)
}

impl Tile for SensorList {
    type Arg = List;
    const NAME: &'static str = "sensor list";

    fn forms(list: List, at: &Scaled) -> Forms {
        let face = &LAYOUT.face;
        let space = &LAYOUT.space;
        let (label, note) = (at.face(face.label), at.face(face.note));
        let icon = usize::from(at.art.sensor(Sensor::Generic, Size::Small).size);
        let row = match list {
            List::Sensors => widest_saved(at),
            List::Nearby => {
                let names = crate::screens::sensors::NAMES.map(|names| names.short.as_bytes());
                let name = widest::of(label, names);
                let tag = at.face(face.tag);
                let line = note
                    .fit_width(b"ID 65535 \xc2\xb7 ANT+")
                    .max(tag.fit_width(b"ID  \xc2\xb7 ANT+") + widest::identity(tag));
                let bars = usize::from(at.art.symbol(Symbol::Bars).size);
                name.max(line) + px(at, space.gap) + bars
            }
        };
        let width = 2 * px(at, space.gutter) + px(at, space.pad) + px(at, space.ring) + icon + row;
        let (shapes, runs) = match list {
            List::Sensors => (4 * SHOWN + 2, 5 * SHOWN),
            List::Nearby => (4 * SHOWN + 2, 2 * SHOWN),
        };
        forms(&[Form {
            width: width as u16,
            height: (px(at, space.rule) + px(at, space.item)) as u16,
            shapes: shapes as u8,
            runs: runs as u8,
        }])
    }

    fn prepare(list: List, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(menu) = data.sensors() else {
            return;
        };
        let theme = data.theme();
        let rect = placed.rect.rect();
        out.shape(Shape::Bar {
            rect: Rect {
                bottom: rect.top + px(at, LAYOUT.space.rule),
                ..rect
            },
            radius: 0,
            color: theme.rule,
        });
        let draw = Draw { at, theme, menu };
        let focus = menu.focus(list);
        for (index, row, area) in self::placed(menu, list, rect, at) {
            if focus == Some(index) {
                draw.ring(out, area);
            } else if row != Row::Add {
                rule_under(out, at, theme, area);
            }
            match row {
                Row::Device => draw.device(out, area),
                Row::Saved { sensor, new } => draw.saved(out, sensor, new, area),
                Row::Add => draw.add(out, area),
                Row::Added(sensor) => draw.added(out, sensor, area),
                Row::Found {
                    identity,
                    present,
                    bars,
                } => draw.found(out, identity, present, bars, area),
            }
        }
    }
}
