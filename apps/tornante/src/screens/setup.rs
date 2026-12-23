//! What the settings show: what there is to set, the display's and the
//! controls' choices, the ride pages with what each is set to, or the
//! readings a field of the Ride page can take; and the routes to choose from. `app::setup` fills it.
use crate::compose::builtin::ScreenId;
use crate::compose::data::Metric;
use crate::compose::kit::field::Field;
use crate::compose::kit::lead::Lead;
use tornante_domain::kept::library::{COURSES, Entry};
use tornante_domain::ride::course::NAME;
use tornante_domain::ride::course::outline::Outline;

/// Rows the list shows at a time.
pub const ROWS: usize = 6;
/// The taller rows large targets show instead.
pub const LARGE_ROWS: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Title {
    #[default]
    Settings,
    Display,
    Controls,
    Pages,
    /// The bells to ring.
    Bells,
    Ride,
    /// The field being changed, from 1.
    Field(u8),
    Helpers,
    Pacer,
    Altitude,
    /// The route the ride follows.
    Route,
}

/// What stands at a row's right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Note {
    None,
    Fields(u8),
    Percent(u8),
    /// A choice of several, or why the row is shut.
    Word(&'static str),
    On,
    Off,
    /// The page comes and goes with what it shows.
    Auto,
    /// The reading the field has now.
    Chosen,
    /// Kilometres an hour, in tenths.
    Speed(u16),
    LastRide,
    Metres(i32),
    /// The row is the route at this index of `Setup::routes`.
    Route(u8),
}

/// A kept route as the list shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Route {
    name: [u8; NAME],
    name_len: u8,
    pub distance_m: u32,
    /// Metres climbed, 0 where the file has no elevations.
    pub ascent_m: u32,
    /// The course loaded now.
    pub loaded: bool,
    /// The route's shape, once its file has been read.
    pub outline: Option<Outline>,
}

impl Route {
    pub fn of(entry: &Entry, loaded: bool, outline: Option<Outline>) -> Self {
        Self::new(
            entry.name(),
            entry.distance_m,
            entry.ascent_m,
            loaded,
            outline,
        )
    }

    pub fn new(
        name: &str,
        distance_m: u32,
        ascent_m: u32,
        loaded: bool,
        outline: Option<Outline>,
    ) -> Self {
        let mut bytes = [0; NAME];
        let len = name.len().min(NAME);
        bytes[..len].copy_from_slice(&name.as_bytes()[..len]);
        Self {
            name: bytes,
            name_len: len as u8,
            distance_m,
            ascent_m,
            loaded,
            outline,
        }
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..usize::from(self.name_len)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Row {
    pub name: &'static str,
    pub note: Note,
    pub focused: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Setup {
    pub title: Title,
    /// The focused field of the Ride page, from 1, and how many it has.
    pub place: (u8, u8),
    pub rows: [Option<Row>; ROWS],
    /// The list shows `LARGE_ROWS`.
    pub large: bool,
    /// The routes kept, which `Note::Route` rows name.
    pub routes: [Option<Route>; COURSES],
}

impl Setup {
    pub const EMPTY: Self = Self {
        title: Title::Settings,
        place: (0, 0),
        rows: [None; ROWS],
        large: false,
        routes: [None; COURSES],
    };

    pub(crate) fn screen(&self) -> ScreenId {
        match self.title {
            Title::Ride => ScreenId::SetupRide,
            _ if self.large => ScreenId::SetupListLarge,
            _ => ScreenId::SetupList,
        }
    }
}

/// A reading the rider can put in a field of the Ride page.
#[derive(Debug)]
pub struct Choice {
    pub name: &'static str,
    /// In a grid under a filled band.
    pub under: Field,
    /// In a grid of its own, where a zone fills the field.
    pub alone: Field,
}

const fn choice(name: &'static str, field: Field) -> Choice {
    Choice {
        name,
        under: field,
        alone: field,
    }
}

pub const CHOICES: [Choice; 35] = [
    Choice {
        name: "Heart rate",
        under: Field::HeartTag,
        alone: Field::Heart,
    },
    choice("Average heart", Field::AvgHeart),
    choice("Cadence", Field::Cad),
    choice("Speed", Field::Spd),
    choice("Grade", Field::Grade),
    choice("Climbed", Field::Climb),
    choice("Distance", Field::Dist),
    Choice {
        name: "Power",
        under: Field::PwrTag,
        alone: Field::Pwr,
    },
    choice("Average power", Field::AvgPwr),
    choice("Normalized power", Field::Np),
    choice("L/R balance", Field::Balance),
    choice("Pedal smoothness", Field::Smoothness),
    choice("Torque effect.", Field::Effectiveness),
    choice("Heart rate power", Field::HrPower),
    choice("Average speed", Field::AvgSpd),
    choice("Front gear", Field::FrontGear),
    choice("Rear gear", Field::RearGear),
    choice("Gear ratio", Field::GearRatio),
    choice("Shift advice", Field::Shift),
    choice("Di2 battery", Field::ShiftBatt),
    choice("Sunrise", Field::Sunrise),
    choice("Sunset", Field::Sunset),
    choice("Time to sunset", Field::SunsetIn),
    choice("Last light", Field::LastLight),
    choice("Time to dark", Field::LastLightIn),
    choice("Climb rate", Field::Vam),
    choice("Vertical speed", Field::VertSpeed),
    choice("Descended", Field::Descent),
    choice("Pacer time", Field::PacerTime),
    choice("Pacer distance", Field::PacerGap),
    choice("Headwind", Field::Headwind),
    choice("Crosswind", Field::Crosswind),
    choice("Wind", Field::WindSpeed),
    choice("Gusts", Field::WindGust),
    choice("Lap time", Field::LapTime),
];

impl Choice {
    pub const fn metric(&self) -> Metric {
        self.alone.spec().metric
    }

    /// The band that leads with this reading in place of `band`; none for
    /// a reading no band shows.
    pub fn leading(&self, band: Lead) -> Option<Lead> {
        if !crate::compose::kit::lead::leads(self.alone) {
            return None;
        }
        Some(match (band, self.alone) {
            (Lead::Row(_), field) => Lead::Row(field),
            // Power leads as the page ships: speed without a power meter.
            (_, Field::Pwr) => Lead::Ride,
            (_, field) => Lead::Of(field),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reading_is_offered_once_and_all_but_the_lap_time_can_lead() {
        for (index, choice) in CHOICES.iter().enumerate() {
            let same = |other: &Choice| other.metric() == choice.metric();
            assert_eq!(CHOICES.iter().position(same), Some(index), "{choice:?}");
            assert_eq!(choice.under.spec().metric, choice.metric());
            let leads = choice.leading(Lead::Ride).is_some();
            assert_eq!(leads, choice.alone != Field::LapTime, "{choice:?}");
        }
    }
}
