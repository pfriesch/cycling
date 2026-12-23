//! One line of words or a number, in sentence case where its face has
//! lowercase: a fixed string, a metric as `Metric::write` writes it, words
//! before a metric, or one of two lines by whether the ride paused itself.
use super::specs;
use crate::compose::data::{Data, Metric, Reads};
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use crate::screens::done::{Kept, Picture};
use firmware_shell::rendering::font::{Face, FaceRole, SPILL};
use tornante_draw::canvas::Canvas;
use tornante_draw::chrome::Align;
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text as Written;
use tornante_draw::theme::{LAYOUT, Tone};

pub struct Text;

/// What a text says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Words {
    Fixed(&'static str),
    Metric(Metric),
    /// The words, then the metric: `for 4:12`.
    Before(&'static str, Metric),
    /// The first while the ride is auto-paused, else the second.
    Paused(&'static Words, &'static Words),
    /// The first while foreign settings keep the phone from pairing, else
    /// the second.
    Foreign(&'static Words, &'static Words),
    /// The title of Ride done's minutes in each power zone, while they show.
    Zoned(&'static str),
    /// Ride done's title: whether the ride is saved.
    Kept,
    /// One row of the ride history page.
    HistoryRow(u8),
    /// The selected ride's details.
    HistoryDetail,
    /// One bike profile row.
    BikesRow(u8),
    /// One line of the battery page.
    BatteryRow(u8),
}

fn number(metric: Metric, data: &dyn Data, out: &mut Written<24>) {
    let mut number = Written::<12>::new();
    metric.write_units(data.metric(metric), &mut number, data.units());
    let _ = out.push_str(number.as_str());
}

impl Words {
    fn write(&self, data: &dyn Data, out: &mut Written<24>) {
        match *self {
            Self::Fixed(words) => {
                let _ = out.push_str(words);
            }
            Self::Metric(metric) => number(metric, data, out),
            Self::Before(words, metric) => {
                let _ = out.push_str(words);
                number(metric, data, out);
            }
            Self::Paused(auto, manual) => {
                let words = if data.auto_paused() { auto } else { manual };
                words.write(data, out);
            }
            Self::Foreign(foreign, window) => {
                let foreign_shown = data.phone() == Some(crate::screens::phone::Shown::Foreign);
                let words = if foreign_shown { foreign } else { window };
                words.write(data, out);
            }
            Self::Zoned(title) => {
                if data.done().map(|done| done.picture()) == Some(Picture::Zones) {
                    let _ = out.push_str(title);
                }
            }
            Self::Kept => {
                let kept = data.done().map(|done| done.kept()).unwrap_or_default();
                let _ = out.push_str(kept.title());
            }
            Self::HistoryRow(index) => {
                if let Some(history) = data.history()
                    && let Some(row) = history.row(usize::from(index))
                {
                    let _ = out.push_str(row);
                }
            }
            Self::HistoryDetail => {
                if let Some(history) = data.history() {
                    let _ = out.push_str(history.detail());
                }
            }
            Self::BatteryRow(index) => {
                if let Some(battery) = data.battery_page()
                    && let Some(row) = battery.row(usize::from(index))
                {
                    let _ = out.push_str(row);
                }
            }
            Self::BikesRow(index) => {
                if let Some(bikes) = data.bikes()
                    && let Some(row) = bikes.row(usize::from(index))
                {
                    let _ = out.push_str(row);
                }
            }
        }
    }

    fn widest(&self, face: &Face) -> usize {
        let numbers = |metric: Metric| {
            metric
                .extremes()
                .iter()
                .map(|text| face.fit_width(text.as_bytes()))
                .max()
                .unwrap_or_default()
        };
        match *self {
            Self::Fixed(words) | Self::Zoned(words) => face.fit_width(words.as_bytes()),
            Self::Metric(metric) => numbers(metric),
            Self::Before(words, metric) => face.width(words.as_bytes()) + numbers(metric),
            Self::Paused(auto, manual) => auto.widest(face).max(manual.widest(face)),
            Self::Foreign(foreign, window) => foreign.widest(face).max(window.widest(face)),
            Self::Kept => Kept::TITLES
                .iter()
                .map(|title| face.fit_width(title.as_bytes()))
                .max()
                .unwrap_or(0),
            Self::HistoryRow(_) => face.fit_width(b"Wed 30 Dec 999.9km 99:59"),
            Self::HistoryDetail => face.fit_width(b"Ride 9999 HR 188 CAD 188"),
            Self::BatteryRow(_) => face.fit_width(crate::screens::battery::WIDEST),
            Self::BikesRow(_) => face.fit_width(b"Bike 5 * 9999mm 10S"),
        }
    }

    const fn metric(&self) -> Option<Metric> {
        match *self {
            Self::Metric(metric) | Self::Before(_, metric) => Some(metric),
            Self::Paused(_, manual) => manual.metric(),
            Self::Foreign(_, window) => window.metric(),
            Self::Fixed(_)
            | Self::Zoned(_)
            | Self::Kept
            | Self::HistoryRow(_)
            | Self::HistoryDetail
            | Self::BikesRow(_)
            | Self::BatteryRow(_) => None,
        }
    }
}

/// Which of the layout's faces a text takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Heading,
    Label,
    Note,
    Tag,
}

impl Style {
    pub const fn role(self) -> FaceRole {
        let face = &LAYOUT.face;
        match self {
            Self::Heading => face.heading,
            Self::Label => face.label,
            Self::Note => face.note,
            Self::Tag => face.tag,
        }
    }
}

#[derive(Debug)]
pub struct Spec {
    pub name: &'static str,
    pub words: Words,
    pub style: Style,
    pub tone: Tone,
    pub align: Align,
}

impl Spec {
    pub const fn label(&self) -> &'static str {
        self.name
    }
}

specs! {
    /// A line of text. Ids: home and sheet 0–63, pause, end and done
    /// 64–127, sensors 128–191, phone 192–255.
    pub enum Say: Spec {
        Paused = 64 => Spec {
            name: "PAUSED",
            words: Words::Paused(&Words::Fixed("Auto paused"), &Words::Fixed("Paused")),
            style: Style::Heading,
            tone: Tone::Warn,
            align: Align::Center,
        },
        PausedFor = 65 => Spec {
            name: "PAUSED FOR",
            words: Words::Paused(
                &Words::Fixed("Ride on to resume"),
                &Words::Before("for ", Metric::Paused),
            ),
            style: Style::Note,
            tone: Tone::Sub,
            align: Align::Center,
        },
        EndRide = 66 => Spec {
            name: "END RIDE",
            words: Words::Fixed("End ride?"),
            style: Style::Heading,
            tone: Tone::Text,
            align: Align::Center,
        },
        WillSave = 67 => Spec {
            name: "WILL SAVE",
            words: Words::Fixed("It will be saved"),
            style: Style::Note,
            tone: Tone::Sub,
            align: Align::Center,
        },
        RideSaved = 68 => Spec {
            name: "RIDE SAVED",
            words: Words::Kept,
            style: Style::Heading,
            tone: Tone::Text,
            align: Align::Left,
        },
        ZoneMinutes = 69 => Spec {
            name: "ZONE MINUTES",
            words: Words::Zoned("MIN IN POWER ZONE"),
            style: Style::Tag,
            tone: Tone::Sub,
            align: Align::Left,
        },
        OpenApp = 192 => Spec {
            name: "OPEN APP",
            words: Words::Foreign(
                &Words::Fixed("Can't pair now"),
                &Words::Fixed("Open Tornante app"),
            ),
            style: Style::Heading,
            tone: Tone::Text,
            align: Align::Center,
        },
        HoldClose = 196 => Spec {
            name: "HOLD CLOSE",
            words: Words::Foreign(
                &Words::Fixed("Run FORMAT FOREIGN"),
                &Words::Fixed("Hold it close to pair"),
            ),
            style: Style::Note,
            tone: Tone::Sub,
            align: Align::Center,
        },
        ConfirmOnIphone = 197 => Spec {
            name: "CONFIRM ON IPHONE",
            words: Words::Fixed("Confirm on the iPhone"),
            style: Style::Note,
            tone: Tone::Sub,
            align: Align::Center,
        },
        PhonePaired = 193 => Spec {
            name: "PHONE PAIRED",
            words: Words::Fixed("iPhone paired"),
            style: Style::Heading,
            tone: Tone::Text,
            align: Align::Center,
        },
        ForgetPhone = 194 => Spec {
            name: "FORGET PHONE",
            words: Words::Fixed("Forget iPhone?"),
            style: Style::Heading,
            tone: Tone::Text,
            align: Align::Center,
        },
        StopsConnecting = 195 => Spec {
            name: "STOPS CONNECTING",
            words: Words::Fixed("It stops connecting"),
            style: Style::Note,
            tone: Tone::Sub,
            align: Align::Center,
        },
        AlsoForgetDevice = 198 => Spec {
            name: "ALSO FORGET DEVICE",
            words: Words::Fixed("Also forget Tornante"),
            style: Style::Note,
            tone: Tone::Sub,
            align: Align::Center,
        },
        InIosSettings = 199 => Spec {
            name: "IN IOS SETTINGS",
            words: Words::Fixed("in iOS Settings"),
            style: Style::Note,
            tone: Tone::Sub,
            align: Align::Center,
        },
        HistoryTitle = 70 => Spec {
            name: "RIDES",
            words: Words::Fixed("Rides"),
            style: Style::Heading,
            tone: Tone::Text,
            align: Align::Left,
        },
        HistoryRow0 = 71 => Spec {
            name: "HISTORY ROW 0",
            words: Words::HistoryRow(0),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        HistoryRow1 = 72 => Spec {
            name: "HISTORY ROW 1",
            words: Words::HistoryRow(1),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        HistoryRow2 = 73 => Spec {
            name: "HISTORY ROW 2",
            words: Words::HistoryRow(2),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        HistoryRow3 = 74 => Spec {
            name: "HISTORY ROW 3",
            words: Words::HistoryRow(3),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        HistoryDetail = 75 => Spec {
            name: "HISTORY DETAIL",
            words: Words::HistoryDetail,
            style: Style::Note,
            tone: Tone::Sub,
            align: Align::Left,
        },
        BikesTitle = 76 => Spec {
            name: "BIKES",
            words: Words::Fixed("Bikes"),
            style: Style::Heading,
            tone: Tone::Text,
            align: Align::Left,
        },
        BikesRow0 = 77 => Spec {
            name: "BIKES ROW 0",
            words: Words::BikesRow(0),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        BikesRow1 = 78 => Spec {
            name: "BIKES ROW 1",
            words: Words::BikesRow(1),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        BikesRow2 = 79 => Spec {
            name: "BIKES ROW 2",
            words: Words::BikesRow(2),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        BikesRow3 = 80 => Spec {
            name: "BIKES ROW 3",
            words: Words::BikesRow(3),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        BikesRow4 = 81 => Spec {
            name: "BIKES ROW 4",
            words: Words::BikesRow(4),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        BatteryTitle = 82 => Spec {
            name: "BATTERY",
            words: Words::Fixed("Battery"),
            style: Style::Heading,
            tone: Tone::Text,
            align: Align::Left,
        },
        BatteryRow0 = 83 => Spec {
            name: "BATTERY ROW 0",
            words: Words::BatteryRow(0),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        BatteryRow1 = 84 => Spec {
            name: "BATTERY ROW 1",
            words: Words::BatteryRow(1),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        BatteryRow2 = 85 => Spec {
            name: "BATTERY ROW 2",
            words: Words::BatteryRow(2),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        BatteryRow3 = 86 => Spec {
            name: "BATTERY ROW 3",
            words: Words::BatteryRow(3),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        BatteryRow4 = 87 => Spec {
            name: "BATTERY ROW 4",
            words: Words::BatteryRow(4),
            style: Style::Note,
            tone: Tone::Text,
            align: Align::Left,
        },
        BatteryRow5 = 88 => Spec {
            name: "BATTERY ROW 5",
            words: Words::BatteryRow(5),
            style: Style::Note,
            tone: Tone::Sub,
            align: Align::Left,
        },
    }
}

impl Tile for Text {
    type Arg = Say;
    const NAME: &'static str = "text";

    fn reads(text: Say) -> Option<Reads> {
        text.spec().words.metric().map(Reads::Metric)
    }

    fn forms(text: Say, at: &Scaled) -> Forms {
        let spec = text.spec();
        let face = at.face(spec.style.role());
        forms(&[Form {
            width: spec.words.widest(face) as u16,
            height: face.fit_height() as u16,
            shapes: 0,
            runs: 1,
        }])
    }

    fn prepare(text: Say, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let spec = text.spec();
        let face = at.face(spec.style.role());
        let rect = placed.rect.rect();
        let mut words = Written::<24>::new();
        spec.words.write(data, &mut words);
        let advance = rect.width().saturating_sub(SPILL);
        let x = match spec.align {
            Align::Left => rect.left,
            Align::Center => rect.left + advance / 2,
            Align::Right => rect.left + advance,
        };
        let color = data.theme().tone(spec.tone);
        out.fit(
            &[face],
            words.as_bytes(),
            rect.width(),
            x,
            rect.bottom,
            spec.align,
            color,
        );
    }
}
