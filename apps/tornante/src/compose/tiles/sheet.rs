use crate::compose::data::Data;
use crate::compose::input::{Action, SheetAct};
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use crate::screens::sheet::{PhoneRow, SENSORS};
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::{Align, Rect};
use tornante_draw::icons::{Icon, Size, StaticIcon, Symbol};
use tornante_draw::scaled::Scaled;
use tornante_draw::theme::{Base, LAYOUT};

const BAR_RADIUS: usize = 14;
const TILE_RADIUS: usize = 18;
const PAD: usize = 10;
const SUN_INSET: usize = 12;
const ICON_GAP: usize = 8;
const WORD_GAP: usize = 2;
const ICON_INK: usize = 16;
const WORD_ROOM: usize = 30;
const DOT: usize = 6;
const STACK_GAP: usize = 5;

fn icon_at(out: &mut Canvas, icon: &'static Icon, (left, top): (usize, usize), color: u16) {
    let ink = icon.ink(0, 0);
    out.shape(Shape::Icon {
        icon: StaticIcon(icon),
        left: left - ink.left,
        top: top - ink.top,
        color,
    });
}

fn icon_centred(
    out: &mut Canvas,
    icon: &'static Icon,
    (left, middle): (usize, usize),
    color: u16,
) -> Rect {
    let ink = icon.ink(0, 0);
    let top = middle - ink.height() / 2;
    icon_at(out, icon, (left, top), color);
    icon.ink(left - ink.left, top - ink.top)
}

/// The focus, for a rider who steps through the tiles with MOVE.
fn ring(placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
    out.shape(Shape::Frame {
        rect: placed.rect.rect(),
        radius: at.unit(TILE_RADIUS),
        width: at.unit(usize::from(LAYOUT.space.ring)) as u8,
        color: data.theme().text,
    });
}

pub struct Level;

impl Tile for Level {
    type Arg = ();
    const NAME: &'static str = "level";

    fn forms((): (), at: &Scaled) -> Forms {
        forms(&[Form {
            width: at.unit(120) as u16,
            height: at.unit(36) as u16,
            shapes: 3,
            runs: 1,
        }])
    }

    fn prepare((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(facts) = data.sheet() else {
            return;
        };
        let theme = data.theme();
        let rect = placed.rect.rect();
        let split = rect.left + rect.width() * usize::from(facts.level.min(100)) / 100;
        out.shape(Shape::Split {
            rect,
            radius: at.unit(BAR_RADIUS),
            split,
            colors: [theme.info, theme.raised],
        });
        let middle = (rect.top + rect.bottom) / 2;
        let pad = at.unit(SUN_INSET);
        let small = at.art.symbol(Symbol::SunSmall);
        icon_centred(out, small, (rect.left + pad, middle), theme.text);
        let large = at.art.symbol(Symbol::SunLarge);
        let width = large.ink(0, 0).width();
        icon_centred(out, large, (rect.right - pad - width, middle), theme.text);
        if facts.follows {
            let label = at.face(LAYOUT.face.label);
            out.fit(
                &[label],
                b"Auto",
                rect.width() / 2,
                rect.center_x(),
                middle + usize::from(label.cap) / 2,
                Align::Center,
                theme.text,
            );
        }
    }

    fn focused((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        Self::prepare((), placed, at, data, out);
        ring(placed, at, data, out);
    }

    fn action((): ()) -> Option<Action> {
        Some(Action::Sheet(SheetAct::Level))
    }
}

pub struct Sensors;

impl Tile for Sensors {
    type Arg = ();
    const NAME: &'static str = "sheet sensors";

    fn forms((): (), at: &Scaled) -> Forms {
        let word = at.unit(WORD_ROOM);
        let chevron = at.art.symbol(Symbol::ChevronRight).ink(0, 0).width();
        let icons = SENSORS * at.unit(ICON_INK + ICON_GAP);
        forms(&[Form {
            width: (2 * at.unit(PAD) + icons + at.unit(WORD_GAP) + word + chevron) as u16,
            height: at.unit(40) as u16,
            shapes: 2 + 2 * SENSORS as u8,
            runs: 1,
        }])
    }

    fn prepare((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(facts) = data.sheet() else {
            return;
        };
        let theme = data.theme();
        let rect = placed.rect.rect();
        out.shape(Shape::Panel {
            rect,
            radius: at.unit(TILE_RADIUS),
            color: theme.raised,
        });
        let middle = (rect.top + rect.bottom) / 2;
        let mut x = rect.left + at.unit(PAD);
        for glance in &facts.sensors {
            let icon = at.art.sensor(super::sensor_icon(glance.kind), Size::Small);
            let (ink, dot) = super::home::sensor_colors(theme, glance);
            let drawn = icon_centred(out, icon, (x, middle), ink);
            out.shape(Shape::Disc {
                cx: (4 * drawn.right) as i32,
                cy: (4 * drawn.top) as i32,
                radius: (2 * at.unit(DOT)) as i32,
                color: dot,
            });
            x = drawn.right + at.unit(ICON_GAP);
        }
        let chevron = at.art.symbol(Symbol::ChevronRight);
        let right = rect.right - at.unit(PAD) - chevron.ink(0, 0).width();
        icon_centred(out, chevron, (right, middle), theme.sub);
        let faces = [at.face(LAYOUT.face.label), at.face(LAYOUT.face.note)];
        let left = x + if facts.sensors.is_empty() {
            0
        } else {
            at.unit(WORD_GAP)
        };
        let base = middle + usize::from(faces[0].cap) / 2;
        let width = right.saturating_sub(left);
        out.fit(
            &faces,
            b"Sensors",
            width,
            left,
            base,
            Align::Left,
            theme.text,
        );
    }

    fn focused((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        Self::prepare((), placed, at, data, out);
        ring(placed, at, data, out);
    }

    fn action((): ()) -> Option<Action> {
        Some(Action::Sheet(SheetAct::Sensors))
    }
}

/// The paired phone: a dot while it is connected, dim while a ride records.
pub struct Phone;

impl Tile for Phone {
    type Arg = ();
    const NAME: &'static str = "sheet phone";

    fn forms((): (), at: &Scaled) -> Forms {
        let note = at.face(LAYOUT.face.note);
        forms(&[Form {
            width: (2 * at.unit(PAD) + at.unit(ICON_INK + ICON_GAP) + note.fit_width(b"Phone"))
                as u16,
            height: at.unit(40) as u16,
            shapes: 3,
            runs: 1,
        }])
    }

    fn prepare((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(facts) = data.sheet() else {
            return;
        };
        let theme = data.theme();
        let rect = placed.rect.rect();
        out.shape(Shape::Panel {
            rect,
            radius: at.unit(TILE_RADIUS),
            color: theme.raised,
        });
        let ink = if facts.recording {
            theme.sub
        } else {
            theme.text
        };
        let middle = (rect.top + rect.bottom) / 2;
        let icon = at.art.symbol(Symbol::Phone);
        let drawn = icon_centred(out, icon, (rect.left + at.unit(PAD), middle), ink);
        if facts.phone == PhoneRow::Connected {
            out.shape(Shape::Disc {
                cx: (4 * drawn.right) as i32,
                cy: (4 * drawn.top) as i32,
                radius: (2 * at.unit(DOT)) as i32,
                color: theme.good,
            });
        }
        let right = rect.right - at.unit(PAD);
        let faces = [at.face(LAYOUT.face.label), at.face(LAYOUT.face.note)];
        let left = drawn.right + at.unit(ICON_GAP);
        out.fit(
            &faces,
            b"Phone",
            right.saturating_sub(left),
            left,
            middle + usize::from(faces[0].cap) / 2,
            Align::Left,
            ink,
        );
    }

    fn focused((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        Self::prepare((), placed, at, data, out);
        ring(placed, at, data, out);
    }

    fn action((): ()) -> Option<Action> {
        Some(Action::Sheet(SheetAct::Phone))
    }
}

/// An entry that opens a page: its name and a chevron.
fn entry_forms(name: &[u8], at: &Scaled) -> Forms {
    let chevron = at.art.symbol(Symbol::ChevronRight).ink(0, 0).width();
    let label = at.face(LAYOUT.face.label);
    forms(&[Form {
        width: (2 * at.unit(PAD) + label.fit_width(name) + at.unit(ICON_GAP) + chevron) as u16,
        height: at.unit(40) as u16,
        shapes: 2,
        runs: 1,
    }])
}

fn entry(name: &[u8], placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
    let theme = data.theme();
    let rect = placed.rect.rect();
    out.shape(Shape::Panel {
        rect,
        radius: at.unit(TILE_RADIUS),
        color: theme.raised,
    });
    let middle = (rect.top + rect.bottom) / 2;
    let chevron = at.art.symbol(Symbol::ChevronRight);
    let right = rect.right - at.unit(PAD) - chevron.ink(0, 0).width();
    icon_centred(out, chevron, (right, middle), theme.sub);
    let label = at.face(LAYOUT.face.label);
    let left = rect.left + at.unit(PAD);
    let base = middle + usize::from(label.cap) / 2;
    let room = right.saturating_sub(left);
    out.fit(&[label], name, room, left, base, Align::Left, theme.text);
}

pub struct History;

impl Tile for History {
    type Arg = ();
    const NAME: &'static str = "sheet history";

    fn forms((): (), at: &Scaled) -> Forms {
        entry_forms(b"Rides", at)
    }

    fn prepare((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        entry(b"Rides", placed, at, data, out);
    }

    fn focused((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        Self::prepare((), placed, at, data, out);
        ring(placed, at, data, out);
    }

    fn action((): ()) -> Option<Action> {
        Some(Action::Sheet(SheetAct::History))
    }
}

pub struct Settings;

impl Tile for Settings {
    type Arg = ();
    const NAME: &'static str = "sheet settings";

    fn forms((): (), at: &Scaled) -> Forms {
        entry_forms(b"Settings", at)
    }

    fn prepare((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        entry(b"Settings", placed, at, data, out);
    }

    fn focused((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        Self::prepare((), placed, at, data, out);
        ring(placed, at, data, out);
    }

    fn action((): ()) -> Option<Action> {
        Some(Action::Sheet(SheetAct::Settings))
    }
}

/// The bells to ring, on a ride too.
pub struct Bells;

impl Tile for Bells {
    type Arg = ();
    const NAME: &'static str = "sheet bells";

    fn forms((): (), at: &Scaled) -> Forms {
        entry_forms(b"Bell", at)
    }

    fn prepare((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        entry(b"Bell", placed, at, data, out);
    }

    fn focused((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        Self::prepare((), placed, at, data, out);
        ring(placed, at, data, out);
    }

    fn action((): ()) -> Option<Action> {
        Some(Action::Sheet(SheetAct::Bells))
    }
}

/// The routes to choose from, on a ride too. Like Phone beside it, it has no
/// chevron: over a full page the sheet has no shape to spare for one.
pub struct Routes;

impl Tile for Routes {
    type Arg = ();
    const NAME: &'static str = "sheet routes";

    fn forms((): (), at: &Scaled) -> Forms {
        let label = at.face(LAYOUT.face.label);
        forms(&[Form {
            width: (2 * at.unit(PAD) + label.fit_width(b"Route")) as u16,
            height: at.unit(40) as u16,
            shapes: 1,
            runs: 1,
        }])
    }

    fn prepare((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let theme = data.theme();
        let rect = placed.rect.rect();
        out.shape(Shape::Panel {
            rect,
            radius: at.unit(TILE_RADIUS),
            color: theme.raised,
        });
        let label = at.face(LAYOUT.face.label);
        let left = rect.left + at.unit(PAD);
        out.fit(
            &[label],
            b"Route",
            rect.right - at.unit(PAD) - left,
            left,
            usize::midpoint(rect.top, rect.bottom) + usize::from(label.cap) / 2,
            Align::Left,
            theme.text,
        );
    }

    fn focused((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        Self::prepare((), placed, at, data, out);
        ring(placed, at, data, out);
    }

    fn action((): ()) -> Option<Action> {
        Some(Action::Sheet(SheetAct::Routes))
    }
}

/// Navigation by ear: a switch that names its state.
pub struct AudioNav;

const AUDIO_NAV: &[u8] = b"By ear";

impl Tile for AudioNav {
    type Arg = ();
    const NAME: &'static str = "sheet audio nav";

    fn forms((): (), at: &Scaled) -> Forms {
        let (label, note) = (at.face(LAYOUT.face.label), at.face(LAYOUT.face.note));
        let words = label.fit_width(AUDIO_NAV) + at.unit(WORD_GAP) + note.fit_width(b"Off");
        forms(&[Form {
            width: (2 * at.unit(PAD) + words) as u16,
            height: at.unit(40) as u16,
            shapes: 1,
            runs: 2,
        }])
    }

    fn prepare((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(facts) = data.sheet() else {
            return;
        };
        let theme = data.theme();
        let rect = placed.rect.rect();
        out.shape(Shape::Panel {
            rect,
            radius: at.unit(TILE_RADIUS),
            color: theme.raised,
        });
        let middle = usize::midpoint(rect.top, rect.bottom);
        let (label, note) = (at.face(LAYOUT.face.label), at.face(LAYOUT.face.note));
        let (left, right) = (rect.left + at.unit(PAD), rect.right - at.unit(PAD));
        let (state, ink): (&[u8], _) = match facts.audio_nav {
            true => (b"On", theme.good),
            false => (b"Off", theme.sub),
        };
        let base = middle + usize::from(note.cap) / 2;
        let state = out.fit(&[note], state, right - left, right, base, Align::Right, ink);
        let room = state.left.saturating_sub(left + at.unit(WORD_GAP));
        let base = middle + usize::from(label.cap) / 2;
        out.fit(
            &[label],
            AUDIO_NAV,
            room,
            left,
            base,
            Align::Left,
            theme.text,
        );
    }

    fn focused((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        Self::prepare((), placed, at, data, out);
        ring(placed, at, data, out);
    }

    fn action((): ()) -> Option<Action> {
        Some(Action::Sheet(SheetAct::AudioNav))
    }
}

pub struct DayNight;

impl Tile for DayNight {
    type Arg = ();
    const NAME: &'static str = "day night";

    fn forms((): (), at: &Scaled) -> Forms {
        forms(&[Form {
            width: at.unit(40) as u16,
            height: at.unit(40) as u16,
            shapes: 2,
            runs: 1,
        }])
    }

    fn prepare((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let Some(facts) = data.sheet() else {
            return;
        };
        let theme = data.theme();
        let rect = placed.rect.rect();
        out.shape(Shape::Panel {
            rect,
            radius: at.unit(TILE_RADIUS),
            color: theme.raised,
        });
        let (symbol, word): (_, &[u8]) = match facts.style.base() {
            Base::Day => (Symbol::Sun, b"Day"),
            Base::Night => (Symbol::Moon, b"Night"),
            Base::Red => (Symbol::Moon, b"Red"),
        };
        let word = if facts.auto_theme { &b"Auto"[..] } else { word };
        let icon = at.art.symbol(symbol);
        let ink = icon.ink(0, 0);
        let note = at.face(LAYOUT.face.note);
        let block = ink.height() + at.unit(STACK_GAP) + usize::from(note.cap);
        let top = rect.top + rect.height().saturating_sub(block) / 2;
        let centre = rect.center_x();
        icon_at(out, icon, (centre - ink.width() / 2, top), theme.text);
        let base = top + block;
        out.fit(
            &[note],
            word,
            rect.width(),
            centre,
            base,
            Align::Center,
            theme.sub,
        );
    }

    fn focused((): (), placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        Self::prepare((), placed, at, data, out);
        ring(placed, at, data, out);
    }

    fn action((): ()) -> Option<Action> {
        Some(Action::Sheet(SheetAct::DayNight))
    }
}
