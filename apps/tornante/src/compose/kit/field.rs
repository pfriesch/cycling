//! A ride-grid field: a capital title that carries the unit, with an
//! optional symbol before it and the zone tag (`Z4`) at its right, over a
//! big number at the bottom left. A `%` sits on the number's baseline at
//! two-thirds its size. A field filled by its zone or steepness writes in
//! the fill's ink; one that only tags its zone sets it in a coloured pill.
//! Its looks keep room for its slot, the widest number it
//! shows at full size; a wider one takes the smaller digits.
use super::{pill, px, specs};
use crate::app::Units;
use crate::compose::data::{Data, Effort, Metric, Reads};
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use core::fmt::Write;
use firmware_shell::rendering::font::{Face, FaceRole, SPILL};
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::Align;
use tornante_draw::icons::{StaticIcon, Symbol};
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::{LAYOUT, Tone};

pub struct FieldTile;

/// What fills a field behind its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    None,
    /// The effort's current zone, with its tag beside the title.
    Zone(Effort),
    /// The grade's steepness band.
    Steep,
    /// No fill, but the effort's zone as a coloured tag: at the right of
    /// the title, or of the number where the title has no room.
    Tag(Effort),
    /// No fill, but the number in the zone's colour under a quiet title
    /// with the zone's tag at its right.
    Ink(Effort),
}

/// How the number reads. A number sheds precision or holds at an end
/// before it outgrows the narrowest box a field takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Digits {
    /// As `Metric::write` writes it.
    Metric,
    /// As `Metric::write` writes it, held at this reading at most.
    Upto(i32),
    /// Kilometres from metres with one decimal, up to 999.9.
    Km,
    /// A grade from tenths of a percent: one decimal under 10%, whole
    /// percent from there.
    Grade,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ladder {
    /// Power and heart rate where they are read at a glance beside a map
    /// or a climb.
    Huge,
    Large,
    Medium,
    /// The title and the least digits on one line, where a map takes most
    /// of the page.
    Line,
}

#[derive(Debug)]
pub struct Spec {
    /// Capitals naming the metric and its unit, `SPD KM/H`.
    pub title: &'static str,
    pub symbol: Option<Symbol>,
    pub metric: Metric,
    pub digits: Digits,
    pub tone: Tone,
    pub fill: Fill,
    /// The widest number the field shows in the full-size digits.
    pub slot: &'static str,
    pub ladder: Ladder,
}

impl Spec {
    /// The effort whose zones colour the field when they blend.
    pub(super) const fn effort(&self) -> Option<Effort> {
        match self.metric {
            Metric::Power => Some(Effort::Power),
            Metric::Heart => Some(Effort::Heart),
            _ => None,
        }
    }

    /// The effort whose zone the field names.
    pub(super) const fn zoned(&self) -> Option<Effort> {
        match self.fill {
            Fill::Zone(effort) | Fill::Tag(effort) | Fill::Ink(effort) => Some(effort),
            Fill::None | Fill::Steep => None,
        }
    }

    pub const fn label(&self) -> &'static str {
        self.title
    }

    /// The title over `value`: a reading whose sign is a way is named by it.
    pub(super) fn title_for(&self, value: Option<i32>, units: Units) -> &'static str {
        match (self.metric.ways(), value) {
            (Some([ahead, _]), Some(1..)) => ahead,
            (Some([_, behind]), Some(..=-1)) => behind,
            _ => self.title_units(units),
        }
    }

    /// The columns its widest title takes in `face`.
    pub(super) fn title_fit(&self, face: &Face) -> usize {
        let ways = self.metric.ways().into_iter().flatten();
        ways.chain([self.title])
            .map(|title| face.fit_width(title.as_bytes()))
            .max()
            .unwrap_or(0)
    }

    pub(super) fn write(&self, value: Option<i32>, units: Units, out: &mut Text<12>) {
        self.digits.write(self.metric, value, units, out);
    }

    fn title_units(&self, units: Units) -> &'static str {
        if units == Units::Metric {
            return self.title;
        }
        match self.metric {
            Metric::Speed if self.ladder == Ladder::Line => "MPH",
            Metric::Speed => "SPD MPH",
            Metric::AvgSpeed => "AVG MPH",
            Metric::MaxSpeed => "MAX MPH",
            Metric::Distance => "DIST MI",
            Metric::ClimbDistance => "LENGTH MI",
            Metric::ToTop => "TO TOP MI",
            Metric::Ascent => "CLIMB FT",
            Metric::Altitude => "ALTITUDE FT",
            Metric::ClimbGain => "HEIGHT FT",
            Metric::UpToGo => "TO TOP FT",
            _ => self.title,
        }
    }

    const fn percent(&self) -> bool {
        matches!(self.slot.as_bytes().last(), Some(b'%'))
    }
}

impl Digits {
    pub(super) fn write(
        self,
        metric: Metric,
        value: Option<i32>,
        units: Units,
        out: &mut Text<12>,
    ) {
        let _ = match (self, value) {
            (Digits::Upto(most), Some(value)) => {
                metric.write_units(Some(value.min(most)), out, units);
                Ok(())
            }
            (Digits::Km, Some(metres)) => {
                let miles = units == Units::Imperial
                    && matches!(
                        metric,
                        Metric::Distance | Metric::ClimbDistance | Metric::ToTop | Metric::ToGo
                    );
                let metres = metres.clamp(0, 999_949);
                let tenths = if miles {
                    ((i64::from(metres) * 10_000 + 804_672) / 1_609_344) as i32
                } else {
                    (metres + 50) / 100
                };
                write!(out, "{}.{}", tenths / 10, tenths % 10)
            }
            (Digits::Grade, Some(tenths)) if tenths.abs() >= 100 => {
                let percent = (tenths.clamp(-999, 999) + 5 * tenths.signum()) / 10;
                write!(out, "{percent}%")
            }
            _ => {
                metric.write_units(value, out, units);
                Ok(())
            }
        };
    }
}

specs! {
    /// A ride-grid field. Ids: Ride 0–31 and 104–127,
    /// Climb 32–63, Workout 64–95. The phone's own pages
    /// add 42–66, the map 67–70, handling and the road 140–145.
    pub enum Field: Spec {
        Pwr = 0 => Spec {
            title: "PWR 3S W",
            symbol: Some(Symbol::Power),
            metric: Metric::Power,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::Zone(Effort::Power),
            slot: "888",
            ladder: Ladder::Large,
        },
        Heart = 1 => Spec {
            title: "HEART BPM",
            symbol: Some(Symbol::Heart),
            metric: Metric::Heart,
            digits: Digits::Metric,
            tone: Tone::Heart,
            fill: Fill::Zone(Effort::Heart),
            slot: "188",
            ladder: Ladder::Large,
        },
        Spd = 2 => Spec {
            title: "SPD KM/H",
            symbol: None,
            metric: Metric::Speed,
            digits: Digits::Metric,
            tone: Tone::Speed,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Large,
        },
        Cad = 3 => Spec {
            title: "CAD RPM",
            symbol: None,
            metric: Metric::Cadence,
            digits: Digits::Metric,
            tone: Tone::Cadence,
            fill: Fill::None,
            slot: "188",
            ladder: Ladder::Large,
        },
        Grade = 4 => Spec {
            title: "GRADE",
            symbol: Some(Symbol::Ramp),
            metric: Metric::Grade,
            digits: Digits::Grade,
            tone: Tone::Grade,
            fill: Fill::None,
            slot: "8.8%",
            ladder: Ladder::Large,
        },
        Climb = 5 => Spec {
            title: "CLIMB M",
            symbol: Some(Symbol::Peak),
            metric: Metric::Ascent,
            digits: Digits::Upto(9_999),
            tone: Tone::Text,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Large,
        },
        Dist = 6 => Spec {
            title: "DIST KM",
            symbol: None,
            metric: Metric::Distance,
            digits: Digits::Km,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Large,
        },
        Np = 7 => Spec {
            title: "NP W",
            symbol: Some(Symbol::Power),
            metric: Metric::NormalizedPower,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Large,
        },
        FrontGear = 8 => Spec {
            title: "FRONT GEAR",
            symbol: None,
            metric: Metric::FrontGear,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "8",
            ladder: Ladder::Large,
        },
        RearGear = 9 => Spec {
            title: "REAR GEAR",
            symbol: None,
            metric: Metric::RearGear,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "18",
            ladder: Ladder::Large,
        },
        ShiftBatt = 10 => Spec {
            title: "DI2 BATT %",
            symbol: None,
            metric: Metric::ShiftBattery,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "188",
            ladder: Ladder::Medium,
        },
        Sunrise = 11 => Spec {
            title: "SUNRISE",
            symbol: None,
            metric: Metric::Sunrise,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88:88",
            ladder: Ladder::Large,
        },
        Sunset = 12 => Spec {
            title: "SUNSET",
            symbol: None,
            metric: Metric::Sunset,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88:88",
            ladder: Ladder::Large,
        },
        SunsetIn = 13 => Spec {
            title: "SUNSET IN",
            symbol: None,
            metric: Metric::SunsetIn,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88:88",
            ladder: Ladder::Large,
        },
        HrPower = 14 => Spec {
            title: "HR PWR W",
            symbol: Some(Symbol::Power),
            metric: Metric::VirtualPower,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Large,
        },
        GearRatio = 15 => Spec {
            title: "GEAR RATIO",
            symbol: None,
            metric: Metric::GearRatio,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "8.88",
            ladder: Ladder::Large,
        },
        HeartTag = 16 => Spec {
            title: "HEART",
            symbol: None,
            metric: Metric::Heart,
            digits: Digits::Metric,
            tone: Tone::Heart,
            fill: Fill::Tag(Effort::Heart),
            slot: "188",
            ladder: Ladder::Large,
        },
        PwrTag = 17 => Spec {
            title: "PWR 3S W",
            symbol: None,
            metric: Metric::Power,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::Tag(Effort::Power),
            slot: "888",
            ladder: Ladder::Large,
        },
        // Speed under a page that power leads; where speed leads instead,
        // the ride's climbing.
        SpdUnderPower = 18 => Spec {
            title: "SPD KM/H",
            symbol: None,
            metric: Metric::Speed,
            digits: Digits::Metric,
            tone: Tone::Speed,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Large,
        },
        LapTime = 19 => Spec {
            title: "LAP TIME",
            symbol: None,
            metric: Metric::LapTime,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88:88",
            ladder: Ladder::Medium,
        },
        LapDist = 20 => Spec {
            title: "LAP KM",
            symbol: None,
            metric: Metric::LapDistance,
            digits: Digits::Km,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Medium,
        },
        AvgHeart = 21 => Spec {
            title: "AVG BPM",
            symbol: None,
            metric: Metric::AvgHeart,
            digits: Digits::Metric,
            tone: Tone::Heart,
            fill: Fill::None,
            slot: "188",
            ladder: Ladder::Large,
        },
        AvgPwr = 22 => Spec {
            title: "AVG W",
            symbol: None,
            metric: Metric::AvgPower,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Large,
        },
        AvgSpd = 23 => Spec {
            title: "AVG KM/H",
            symbol: None,
            metric: Metric::AvgSpeed,
            digits: Digits::Metric,
            tone: Tone::Speed,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Large,
        },
        Vam = 24 => Spec {
            title: "VAM M/H",
            symbol: Some(Symbol::Up),
            metric: Metric::ClimbRate,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "8888",
            ladder: Ladder::Large,
        },
        VertSpeed = 25 => Spec {
            title: "VERT M/H",
            symbol: None,
            metric: Metric::VerticalSpeed,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "-888",
            ladder: Ladder::Large,
        },
        Descent = 26 => Spec {
            title: "DESCENT M",
            symbol: None,
            metric: Metric::Descent,
            digits: Digits::Upto(9_999),
            tone: Tone::Text,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Large,
        },
        LastLight = 27 => Spec {
            title: "LAST LIGHT",
            symbol: None,
            metric: Metric::LastLight,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88:88",
            ladder: Ladder::Large,
        },
        LastLightIn = 28 => Spec {
            title: "DARK IN",
            symbol: None,
            metric: Metric::LastLightIn,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88:88",
            ladder: Ladder::Large,
        },
        PacerTime = 29 => Spec {
            title: "PACER",
            symbol: None,
            metric: Metric::PacerTime,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "+8:88",
            ladder: Ladder::Large,
        },
        PacerGap = 30 => Spec {
            title: "PACER M",
            symbol: None,
            metric: Metric::PacerGap,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "+888",
            ladder: Ladder::Large,
        },
        Shift = 31 => Spec {
            title: "SHIFT",
            symbol: None,
            metric: Metric::Shift,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "+8",
            ladder: Ladder::Large,
        },
        ClimbGrade = 32 => Spec {
            title: "GRADE",
            symbol: Some(Symbol::Ramp),
            metric: Metric::Grade,
            digits: Digits::Grade,
            tone: Tone::Grade,
            fill: Fill::Steep,
            slot: "8.8%",
            ladder: Ladder::Medium,
        },
        ClimbPwr = 33 => Spec {
            title: "PWR 3S",
            symbol: None,
            metric: Metric::Power,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::Tag(Effort::Power),
            slot: "888",
            ladder: Ladder::Medium,
        },
        ClimbHeart = 34 => Spec {
            title: "HEART",
            symbol: None,
            metric: Metric::Heart,
            digits: Digits::Metric,
            tone: Tone::Heart,
            fill: Fill::Tag(Effort::Heart),
            slot: "188",
            ladder: Ladder::Medium,
        },
        ClimbCad = 35 => Spec {
            title: "CAD RPM",
            symbol: None,
            metric: Metric::Cadence,
            digits: Digits::Metric,
            tone: Tone::Cadence,
            fill: Fill::None,
            slot: "188",
            ladder: Ladder::Medium,
        },
        Altitude = 36 => Spec {
            title: "ALTITUDE M",
            symbol: Some(Symbol::Peak),
            metric: Metric::Altitude,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "8888",
            ladder: Ladder::Medium,
        },
        Ascent = 37 => Spec {
            title: "ASCENT M",
            symbol: Some(Symbol::Up),
            metric: Metric::Ascent,
            digits: Digits::Upto(9_999),
            tone: Tone::Text,
            fill: Fill::None,
            slot: "8888",
            ladder: Ladder::Medium,
        },
        ClimbDist = 38 => Spec {
            title: "LENGTH KM",
            symbol: Some(Symbol::Span),
            metric: Metric::ClimbDistance,
            digits: Digits::Km,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Medium,
        },
        ClimbElev = 39 => Spec {
            title: "HEIGHT M",
            symbol: Some(Symbol::Up),
            metric: Metric::ClimbGain,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "8888",
            ladder: Ladder::Medium,
        },
        ToTop = 40 => Spec {
            title: "TO TOP KM",
            symbol: Some(Symbol::Flag),
            metric: Metric::ToTop,
            digits: Digits::Km,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Medium,
        },
        UpToGo = 41 => Spec {
            title: "TO TOP M",
            symbol: Some(Symbol::Peak),
            metric: Metric::UpToGo,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "8888",
            ladder: Ladder::Medium,
        },
        Pace = 42 => Spec {
            title: "PACE /KM",
            symbol: None,
            metric: Metric::Pace,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88:88",
            ladder: Ladder::Medium,
        },
        AvgPace = 43 => Spec {
            title: "AVG PACE /KM",
            symbol: None,
            metric: Metric::AvgPace,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88:88",
            ladder: Ladder::Medium,
        },
        AvgVam = 44 => Spec {
            title: "AVG VAM M/H",
            symbol: Some(Symbol::Up),
            metric: Metric::Vam,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "8888",
            ladder: Ladder::Medium,
        },
        Wkg = 45 => Spec {
            title: "W/KG",
            symbol: None,
            metric: Metric::Wkg,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Medium,
        },
        AvgGrade = 46 => Spec {
            title: "AVG GRADE",
            symbol: Some(Symbol::Peak),
            metric: Metric::AvgGrade,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88.8%",
            ladder: Ladder::Medium,
        },
        DescentRate = 47 => Spec {
            title: "DESCENT M/H",
            symbol: None,
            metric: Metric::DescentRate,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "8888",
            ladder: Ladder::Medium,
        },
        KcalPerHour = 48 => Spec {
            title: "KCAL/H",
            symbol: None,
            metric: Metric::KcalPerHour,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "8888",
            ladder: Ladder::Medium,
        },
        MaxWkg = 49 => Spec {
            title: "MAX W/KG",
            symbol: None,
            metric: Metric::MaxWkg,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Medium,
        },
        AvgPower = 50 => Spec {
            title: "AVG W",
            symbol: None,
            metric: Metric::AvgPower,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Medium,
        },
        AvgHeartMedium = 51 => Spec {
            title: "AVG BPM",
            symbol: None,
            metric: Metric::AvgHeart,
            digits: Digits::Metric,
            tone: Tone::Heart,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Medium,
        },
        AvgSpeed = 52 => Spec {
            title: "AVG KM/H",
            symbol: None,
            metric: Metric::AvgSpeed,
            digits: Digits::Metric,
            tone: Tone::Speed,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Medium,
        },
        MaxPower = 53 => Spec {
            title: "MAX W",
            symbol: None,
            metric: Metric::MaxPower,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Medium,
        },
        MaxHeart = 54 => Spec {
            title: "MAX BPM",
            symbol: None,
            metric: Metric::MaxHeart,
            digits: Digits::Metric,
            tone: Tone::Heart,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Medium,
        },
        MaxSpeed = 55 => Spec {
            title: "MAX KM/H",
            symbol: None,
            metric: Metric::MaxSpeed,
            digits: Digits::Metric,
            tone: Tone::Speed,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Medium,
        },
        Intensity = 56 => Spec {
            title: "IF",
            symbol: None,
            metric: Metric::Intensity,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Medium,
        },
        Speed = 57 => Spec {
            title: "SPEED KM/H",
            symbol: None,
            metric: Metric::Speed,
            digits: Digits::Metric,
            tone: Tone::Speed,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Medium,
        },
        Power = 58 => Spec {
            title: "POWER W",
            symbol: None,
            metric: Metric::Power,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Medium,
        },
        HeartRate = 59 => Spec {
            title: "HEART BPM",
            symbol: None,
            metric: Metric::Heart,
            digits: Digits::Metric,
            tone: Tone::Heart,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Medium,
        },
        Temperature = 60 => Spec {
            title: "TEMP C",
            symbol: None,
            metric: Metric::Temperature,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88",
            ladder: Ladder::Medium,
        },
        Battery = 61 => Spec {
            title: "BATTERY %",
            symbol: None,
            metric: Metric::Battery,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "188",
            ladder: Ladder::Medium,
        },
        AvgPowerFtpPercent = 62 => Spec {
            title: "AVG FTP%",
            symbol: None,
            metric: Metric::AvgPowerFtpPercent,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Medium,
        },
        MaxPowerFtpPercent = 63 => Spec {
            title: "MAX FTP%",
            symbol: None,
            metric: Metric::MaxPowerFtpPercent,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Medium,
        },
        AvgHeartPercent = 64 => Spec {
            title: "AVG HR%",
            symbol: None,
            metric: Metric::AvgHeartPercent,
            digits: Digits::Metric,
            tone: Tone::Heart,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Medium,
        },
        MaxHeartPercent = 65 => Spec {
            title: "MAX HR%",
            symbol: None,
            metric: Metric::MaxHeartPercent,
            digits: Digits::Metric,
            tone: Tone::Heart,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Medium,
        },
        PowerPerHeart = 66 => Spec {
            title: "W/BPM",
            symbol: None,
            metric: Metric::PowerPerHeart,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "888",
            ladder: Ladder::Medium,
        },
        MapPwr = 67 => Spec {
            title: "PWR 3S",
            symbol: None,
            metric: Metric::Power,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::Ink(Effort::Power),
            slot: "888",
            ladder: Ladder::Huge,
        },
        MapHeart = 68 => Spec {
            title: "HEART",
            symbol: None,
            metric: Metric::Heart,
            digits: Digits::Metric,
            tone: Tone::Heart,
            fill: Fill::Ink(Effort::Heart),
            slot: "188",
            ladder: Ladder::Huge,
        },
        MapSpd = 69 => Spec {
            title: "KM/H",
            symbol: None,
            metric: Metric::Speed,
            digits: Digits::Metric,
            tone: Tone::Speed,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Line,
        },
        MapToGo = 70 => Spec {
            title: "TO GO",
            symbol: None,
            metric: Metric::ToGo,
            digits: Digits::Km,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88.8",
            ladder: Ladder::Line,
        },
        Headwind = 104 => Spec {
            title: "HEADWIND",
            symbol: None,
            metric: Metric::Headwind,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88",
            ladder: Ladder::Large,
        },
        Crosswind = 105 => Spec {
            title: "CROSSWIND",
            symbol: None,
            metric: Metric::Crosswind,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88",
            ladder: Ladder::Large,
        },
        WindSpeed = 106 => Spec {
            title: "WIND KM/H",
            symbol: None,
            metric: Metric::WindSpeed,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88",
            ladder: Ladder::Large,
        },
        WindGust = 107 => Spec {
            title: "GUST KM/H",
            symbol: None,
            metric: Metric::WindGust,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88",
            ladder: Ladder::Large,
        },
        Balance = 108 => Spec {
            title: "L/R %",
            symbol: None,
            metric: Metric::Balance,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "88/88",
            ladder: Ladder::Large,
        },
        Smoothness = 109 => Spec {
            title: "SMOOTH %",
            symbol: None,
            metric: Metric::Smoothness,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "88",
            ladder: Ladder::Large,
        },
        Effectiveness = 110 => Spec {
            title: "TORQ EFF %",
            symbol: None,
            metric: Metric::Effectiveness,
            digits: Digits::Metric,
            tone: Tone::Power,
            fill: Fill::None,
            slot: "188",
            ladder: Ladder::Large,
        },
        Lean = 140 => Spec {
            title: "LEAN DEG",
            symbol: None,
            metric: Metric::Lean,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88",
            ladder: Ladder::Medium,
        },
        MaxLean = 141 => Spec {
            title: "MAX LEAN",
            symbol: None,
            metric: Metric::MaxLean,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88",
            ladder: Ladder::Medium,
        },
        Acceleration = 142 => Spec {
            title: "ACCEL G",
            symbol: None,
            metric: Metric::Acceleration,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "-0.88",
            ladder: Ladder::Medium,
        },
        MaxBraking = 143 => Spec {
            title: "BRAKE MAX G",
            symbol: None,
            metric: Metric::MaxBraking,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "0.88",
            ladder: Ladder::Medium,
        },
        Roughness = 144 => Spec {
            title: "ROUGH G",
            symbol: None,
            metric: Metric::Roughness,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "0.88",
            ladder: Ladder::Medium,
        },
        Potholes = 145 => Spec {
            title: "POTHOLES",
            symbol: None,
            metric: Metric::Potholes,
            digits: Digits::Metric,
            tone: Tone::Text,
            fill: Fill::None,
            slot: "88",
            ladder: Ladder::Medium,
        },
    }
}

#[derive(Clone, Copy)]
struct Look {
    digits: FaceRole,
    percent: FaceRole,
    symbol: bool,
    margins: Margins,
}

/// A field's margins: the page's gutter, or a tight left margin and the
/// box's right edge less the ink a glyph spills, so a long title keeps its
/// words beside a radar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Margins {
    Wide,
    Tight,
}

const fn looks(digits: FaceRole, percent: FaceRole) -> [Look; 5] {
    const fn look(digits: FaceRole, percent: FaceRole, symbol: bool, margins: Margins) -> Look {
        Look {
            digits,
            percent,
            symbol,
            margins,
        }
    }
    let small = LAYOUT.face.digits_small;
    [
        look(digits, percent, true, Margins::Wide),
        look(digits, percent, false, Margins::Wide),
        look(digits, percent, false, Margins::Tight),
        look(small, small, false, Margins::Wide),
        look(small, small, false, Margins::Tight),
    ]
}

const LARGE: [Look; 5] = looks(LAYOUT.face.digits, LAYOUT.face.digits_small);
const MEDIUM: [Look; 5] = looks(LAYOUT.face.digits_mid, LAYOUT.face.percent_mid);
const LEAST: Look = LARGE[LARGE.len() - 1];

const HUGE: [Look; 5] = {
    let [_, large_wide, large_tight, small_wide, small_tight] = LARGE;
    let digits = LAYOUT.face.hero_narrow;
    [
        Look {
            digits,
            ..large_wide
        },
        Look {
            digits,
            ..large_tight
        },
        large_tight,
        small_wide,
        small_tight,
    ]
};
const LINE: [Look; 3] = [
    LARGE[3],
    LARGE[4],
    Look {
        digits: LAYOUT.face.summary,
        ..LARGE[4]
    },
];

impl Ladder {
    const fn looks(self) -> &'static [Look] {
        match self {
            Self::Huge => &HUGE,
            Self::Large => &LARGE,
            Self::Medium => &MEDIUM,
            Self::Line => &LINE,
        }
    }

    /// The look whose height a field asks for: a large field grows with
    /// its grid, a medium one leaves the rest of the page to a chart.
    const fn asks(self) -> Look {
        match self {
            Self::Huge => HUGE[0],
            Self::Large => LEAST,
            Self::Medium => MEDIUM[0],
            Self::Line => LINE[0],
        }
    }

    /// The width every field of the ladder asks for, so fields that share
    /// a row or a column share it evenly and a grid's rules line up.
    fn width(self, at: &Scaled) -> usize {
        Field::ALL
            .iter()
            .map(|field| field.spec())
            .filter(|spec| spec.ladder == self)
            .map(|spec| size(spec, *self.looks().last().unwrap_or(&LEAST), at).0)
            .max()
            .unwrap_or(0)
    }
}

/// The zone tag the field shows beside its title.
pub(super) fn tag(zone: u8) -> Text<4> {
    let mut text = Text::new();
    let _ = write!(text, "Z{zone}");
    text
}

/// The fill behind an effort's reading for a rider who has the zones blend,
/// and the ink on it.
pub(super) fn blend(effort: Effort, data: &dyn Data) -> Option<(u16, u16)> {
    let place = data.place(effort).filter(|_| data.blends())?;
    Some(place.blend(effort.zones(), data.theme()))
}

/// A number split from its trailing `%`.
fn split(text: &[u8]) -> (&[u8], bool) {
    match text.split_last() {
        Some((b'%', number)) => (number, true),
        _ => (text, false),
    }
}

/// The columns left of the words, and right of them.
fn insets(look: Look, at: &Scaled) -> (usize, usize) {
    let space = &LAYOUT.space;
    match look.margins {
        Margins::Wide => (px(at, space.gutter), px(at, space.gap)),
        Margins::Tight => (px(at, space.tight), SPILL),
    }
}

fn title_width(spec: &Spec, look: Look, at: &Scaled) -> usize {
    let tag_face = at.face(LAYOUT.face.tag);
    let symbol = match spec.symbol.filter(|_| look.symbol) {
        Some(symbol) => at.art.symbol(symbol).ink(0, 0).width() + px(at, LAYOUT.space.tight),
        None => 0,
    };
    let zone = match (spec.fill, look.margins) {
        (Fill::Zone(_), Margins::Wide) => px(at, LAYOUT.space.tight) + tag_face.fit_width(b"Z7"),
        (Fill::Tag(_), Margins::Wide) | (Fill::Ink(_), _) => {
            px(at, LAYOUT.space.tight) + pill::width(at)
        }
        _ => 0,
    };
    symbol + spec.title_fit(tag_face) + zone
}

fn zone_beside_number(spec: &Spec, look: Look, at: &Scaled) -> usize {
    match (spec.fill, look.margins) {
        (Fill::Zone(_), Margins::Tight) => {
            px(at, LAYOUT.space.tight) + at.face(LAYOUT.face.tag).fit_width(b"Z7")
        }
        (Fill::Tag(_), Margins::Tight) => px(at, LAYOUT.space.tight) + pill::width(at),
        _ => 0,
    }
}

fn number_width(spec: &Spec, look: Look, at: &Scaled) -> usize {
    let width = |digits: FaceRole, text: &[u8]| {
        let (number, percent) = split(text);
        let sign = at.face(look.percent);
        at.face(digits).fit_width(number) + if percent { sign.fit_width(b"%") } else { 0 }
    };
    let slot = width(look.digits, spec.slot.as_bytes());
    let least = match spec.ladder {
        Ladder::Line => LAYOUT.face.summary,
        _ => LAYOUT.face.digits_small,
    };
    let (low, high) = spec.metric.ends();
    [None, Some(low), Some(high), spec.metric.turn()]
        .into_iter()
        .map(|value| {
            let mut text = Text::<12>::new();
            spec.write(value, Units::Metric, &mut text);
            width(least, text.as_bytes())
        })
        .fold(slot, usize::max)
        + zone_beside_number(spec, look, at)
}

/// The box `look` of `spec` needs: its width and height.
fn size(spec: &Spec, look: Look, at: &Scaled) -> (usize, usize) {
    let space = &LAYOUT.space;
    let digits = at.face(look.digits);
    let (left, right) = insets(look, at);
    let (title, number) = (title_width(spec, look, at), number_width(spec, look, at));
    if spec.ladder == Ladder::Line {
        return (
            left + title + px(at, space.tight) + number + right,
            2 * px(at, space.gap) + digits.fit_height(),
        );
    }
    let inner = title.max(number);
    let height = 2 * px(at, space.pad)
        + at.face(LAYOUT.face.tag).fit_height()
        + px(at, space.gap)
        + digits.fit_height();
    (left + inner + right, height)
}

impl Tile for FieldTile {
    type Arg = Field;
    const NAME: &'static str = "field";

    fn reads(field: Field) -> Option<Reads> {
        Some(Reads::Metric(field.spec().metric))
    }

    fn forms(field: Field, at: &Scaled) -> Forms {
        let spec = field.spec();
        let shown = |shows: bool| u8::from(shows);
        forms(&[Form {
            width: spec.ladder.width(at) as u16,
            height: size(spec, spec.ladder.asks(), at).1 as u16,
            shapes: shown(!matches!(spec.fill, Fill::None) || spec.effort().is_some())
                + shown(spec.symbol.is_some()),
            runs: 2 + shown(spec.zoned().is_some()) + shown(spec.percent()),
        }])
    }

    fn prepare(field: Field, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let field = match field {
            Field::SpdUnderPower if !data.powered() => Field::Climb,
            field => field,
        };
        let spec = field.spec();
        let rect = placed.rect.rect();
        let look = spec
            .ladder
            .looks()
            .iter()
            .copied()
            .find(|&look| {
                let fits = |spec| {
                    let (width, height) = size(spec, look, at);
                    width <= rect.width() && height <= rect.height()
                };
                // The fields of one line read in one size.
                match spec.ladder {
                    Ladder::Line => (Field::ALL.iter().map(|field| field.spec()))
                        .filter(|spec| spec.ladder == Ladder::Line)
                        .all(fits),
                    _ => fits(spec),
                }
            })
            .unwrap_or(LEAST);
        let theme = data.theme();
        let space = &LAYOUT.space;
        let blended = spec.effort().and_then(|effort| blend(effort, data));
        let zone = spec.zoned().and_then(|effort| data.zone(effort));
        let filled = blended.or_else(|| match spec.fill {
            Fill::None | Fill::Tag(_) | Fill::Ink(_) => None,
            Fill::Zone(effort) => zone.and_then(|zone| theme.fill(effort.zones(), zone)),
            Fill::Steep => data.metric(spec.metric).map(|tenths| theme.steep(tenths)),
        });
        let ink = match filled {
            Some((fill, ink)) => {
                out.shape(Shape::Panel {
                    rect,
                    radius: 0,
                    color: fill,
                });
                ink
            }
            None => theme.tone(spec.tone),
        };
        let (ink, number_ink) = match spec.fill {
            Fill::Ink(_) if filled.is_none() => (theme.sub, theme.ink(zone)),
            _ => (ink, ink),
        };
        let (left, right) = insets(look, at);
        let (left, right) = (rect.left + left, rect.right - right);
        let tag_face = at.face(LAYOUT.face.tag);
        if spec.ladder == Ladder::Line {
            let base = rect.bottom - px(at, space.gap);
            let mut text = Text::<12>::new();
            spec.write(data.metric(spec.metric), data.units(), &mut text);
            let faces = [at.face(look.digits), at.face(LAYOUT.face.summary)];
            let title = spec.title_units(data.units()).as_bytes();
            let room = right - left - tag_face.fit_width(title) - px(at, space.tight);
            out.fit(
                &faces,
                text.as_bytes(),
                room,
                right,
                base,
                Align::Right,
                ink,
            );
            out.fit(
                &[tag_face],
                title,
                right - left,
                left,
                base,
                Align::Left,
                ink,
            );
            return;
        }
        let base = rect.top + px(at, space.pad) + tag_face.fit_height();
        let mut x = left;
        if let Some(symbol) = spec.symbol.filter(|_| look.symbol) {
            let icon = at.art.symbol(symbol);
            let ink_box = icon.ink(0, 0);
            let middle = base - tag_face.cap as usize / 2;
            out.shape(Shape::Icon {
                icon: StaticIcon(icon),
                left: x.saturating_sub(ink_box.left),
                top: middle.saturating_sub(ink_box.top + ink_box.height() / 2),
                color: ink,
            });
            x += ink_box.width() + px(at, space.tight);
        }
        let mut title_right = right;
        let mut number_right = right;
        let title = spec
            .title_for(data.metric(spec.metric), data.units())
            .as_bytes();
        let beside = tag_face.width(title) + px(at, space.tight);
        if let Some(zone) = zone.filter(|_| filled.is_some()) {
            let tag = tag(zone);
            let above = x + beside + tag_face.fit_width(tag.as_bytes()) <= right;
            let line = if above {
                base
            } else {
                rect.bottom - px(at, space.pad)
            };
            let run = out.fit(
                &[tag_face],
                tag.as_bytes(),
                right - x,
                right,
                line,
                Align::Right,
                ink,
            );
            let left_of = run.left.saturating_sub(px(at, space.tight));
            if above {
                title_right = left_of;
            } else {
                number_right = left_of;
            }
        }
        if let Fill::Tag(effort) | Fill::Ink(effort) = spec.fill
            && let Some(zone) = zone.filter(|_| filled.is_none())
        {
            let above = matches!(spec.fill, Fill::Ink(_))
                || matches!(look.margins, Margins::Wide) && x + beside + pill::width(at) <= right;
            let line = if above {
                base
            } else {
                rect.bottom - px(at, space.pad)
            };
            let pill = pill::draw(effort.zones(), zone, (right, line), at, theme, out);
            let left_of = pill.saturating_sub(px(at, space.tight));
            if above {
                title_right = left_of;
            } else {
                number_right = left_of;
            }
        }
        out.fit(
            &[tag_face],
            title,
            title_right.saturating_sub(x),
            x,
            base,
            Align::Left,
            ink,
        );
        number(
            spec,
            look,
            at,
            data,
            (left, number_right, rect.bottom),
            number_ink,
            out,
        );
    }
}

/// The field's number at the bottom left, its `%` beside it. A number wider
/// than the look's slot takes smaller digits where the box is too narrow.
fn number(
    spec: &Spec,
    look: Look,
    at: &Scaled,
    data: &dyn Data,
    (left, right, bottom): (usize, usize, usize),
    ink: u16,
    out: &mut Canvas,
) {
    let mut text = Text::<12>::new();
    spec.write(data.metric(spec.metric), data.units(), &mut text);
    let (number, percent) = split(text.as_bytes());
    let small = at.face(LAYOUT.face.digits_small);
    let sign = at.face(look.percent);
    let percent_width = if percent { sign.fit_width(b"%") } else { 0 };
    let base = bottom - px(at, LAYOUT.space.pad);
    let faces = [at.face(look.digits), at.face(LAYOUT.face.digits), small];
    let width = (right - left).saturating_sub(percent_width);
    let run = out.fit(&faces, number, width, left, base, Align::Left, ink);
    if percent {
        let after = run.left + run.line.face().ink_width(run.line.text());
        out.fit(
            &[sign],
            b"%",
            right.saturating_sub(after),
            after,
            base,
            Align::Left,
            ink,
        );
    }
}
