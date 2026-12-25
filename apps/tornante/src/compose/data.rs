use crate::app::Units;
use crate::screens::ride::{self, ClimbRoad as Road, Training};
use core::fmt::Write;
use tornante_draw::chrome::{Battery, CADENCE, GRADE, Gps, HEART, POWER, SECONDARY, SPEED, WHITE};
use tornante_draw::text::Text;
use tornante_draw::theme::{self, Theme, ZONE_PARTS};

/// The nearest vehicle a paired radar sees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vehicle {
    None,
    Behind { metres: u32, close: bool },
}

pub trait Data {
    /// The metric's value in its base unit (see [`Metric::write`]), or none
    /// without a reading.
    fn metric(&self, metric: Metric) -> Option<i32>;
    /// The rider's unit choice for values this data module renders.
    fn units(&self) -> Units {
        Units::Metric
    }
    /// The rider's temperature unit.
    fn temperature(&self) -> crate::app::Temperature {
        crate::app::Temperature::Celsius
    }
    /// A metric's value in the rider's chosen units.
    fn write_metric(&self, metric: Metric, value: Option<i32>, out: &mut Text<12>) {
        metric.write_units(value, out, self.units());
    }
    /// A metric's unit in the rider's chosen units.
    fn unit_metric(&self, metric: Metric) -> &'static str {
        metric.unit_units(self.units())
    }
    /// A metric's caption in the rider's chosen units.
    fn caption_metric(&self, metric: Metric) -> &'static str {
        metric.caption_units(self.units())
    }
    /// The zone, from 1, that the effort sits in.
    fn zone(&self, effort: Effort) -> Option<u8>;
    /// The sensor pages, while one shows.
    fn sensors(&self) -> Option<&crate::screens::sensors::Menu> {
        None
    }
    /// Where the effort's gliding reading sits on its zone gauge.
    fn gauge(&self, _: Effort) -> Option<OnGauge> {
        None
    }
    /// Where the effort's reading sits in its zones, as the number shows it.
    fn place(&self, _: Effort) -> Option<OnGauge> {
        None
    }
    /// Where the average power of the lap under way sits, while its page
    /// shows.
    fn lap_place(&self) -> Option<OnGauge> {
        None
    }
    /// Power and heart rate stand on a colour that blends from zone to zone.
    fn blends(&self) -> bool {
        false
    }
    /// The ride's time in each of the effort's zones, none before any.
    fn zone_time(&self, _: Effort) -> Option<Shares> {
        None
    }
    /// The ride paused itself and resumes when it moves.
    fn auto_paused(&self) -> bool {
        false
    }
    /// The range a workout step asks of the effort, on its gauge.
    fn target(&self, _: Effort) -> Option<[OnGauge; 2]> {
        None
    }
    /// The metric's reading `ago` seconds before this one, in its base
    /// unit; none where the ride has none.
    fn sample(&self, _metric: Metric, _ago: u16) -> Option<i32> {
        None
    }
    /// The road the climb page shows, and its chart for this frame.
    fn road(&self) -> Option<Road<'_>> {
        None
    }
    /// The laps the Lap page lists, while it shows.
    fn laps(&self) -> Option<&ride::LapSheet> {
        None
    }
    /// What the radar sees behind; none without one paired.
    fn vehicle(&self) -> Option<Vehicle> {
        None
    }
    /// A turn's sign shows on the page.
    fn turning(&self) -> bool {
        false
    }
    /// The power zone the lap under way averages in, while its page shows.
    fn lap_zone(&self) -> Option<u8> {
        None
    }
    /// The number of the climb near or under way, counting this ride's.
    fn climb_number(&self) -> Option<u16> {
        None
    }
    /// Metres before the map's climb starts; none once on it or without one.
    fn climb_starts_in(&self) -> Option<u32> {
        None
    }
    /// The ride has or had a power reading, or a power meter is saved: power
    /// can lead a page. A dropout does not change it.
    fn powered(&self) -> bool {
        false
    }
    /// The workout chosen or running.
    fn training(&self) -> Option<&Training> {
        None
    }
    /// The ride is recording, not ready or paused.
    fn recording(&self) -> bool {
        false
    }
    /// A number a static screen states, or none where it has none.
    fn count(&self, _: Count) -> Option<i32> {
        None
    }
    /// The map as last filled, on the map page.
    fn map(&self) -> Option<&ride::MapFrame> {
        None
    }
    /// What a static page shows besides numbers.
    fn page(&self) -> PageData<'_> {
        PageData::None
    }
    /// What Ride done shows, while it shows.
    fn done(&self) -> Option<&crate::screens::done::Done> {
        None
    }
    /// The last rides the journal keeps, while the history page shows.
    fn history(&self) -> Option<&crate::screens::history::History> {
        None
    }
    /// The stored bike profiles, while the bikes page shows.
    fn bikes(&self) -> Option<&crate::screens::bikes::Bikes> {
        None
    }
    /// The battery's age and log, while its page shows.
    fn battery_page(&self) -> Option<&crate::screens::battery::Battery> {
        None
    }
    /// The page settings, while they show.
    fn setup(&self) -> Option<&crate::screens::setup::Setup> {
        None
    }
    fn phone(&self) -> Option<crate::screens::phone::Shown> {
        None
    }
    /// The swipe-down sheet's brightness, look and sensors, while it shows.
    fn sheet(&self) -> Option<&crate::screens::sheet::Facts> {
        None
    }
    /// The look in force, whose colours a kit tile draws in.
    fn theme(&self) -> &'static Theme {
        &theme::DARK
    }
    /// The fix and the battery, as a ride page's top line shows them.
    fn status(&self) -> Status {
        Status::default()
    }
    fn clock(&self) -> &str {
        ""
    }
}

/// The fix and the battery.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub gps: Gps,
    pub battery: Option<Battery>,
}

/// What a tile reads, for a trace's shown line: a metric, a card's
/// or a strip's metrics, or whatever the workout step targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    Metric(Metric),
    Card(crate::compose::kit::facts::Card),
    Strip(crate::compose::kit::strip::Strip),
    Target,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Count {
    /// Rides the phone has not confirmed.
    Unsaved,
    /// What formatting takes, as its place in `format::Goes::ALL`.
    Goes,
    /// Seconds left before the idle warning turns Tornante off.
    Seconds,
    /// Thousandths of the way through the farewell.
    Farewell,
    /// The battery's charge in percent, none until it reports; how far the
    /// charging arc has climbed; 1 while it charges.
    Charge,
    ChargeFill,
    Charging,
}

/// A point on an effort's zone gauge: the zone it falls in, from 1, and
/// `within` of the zone's `range` past the zone's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnGauge {
    pub zone: u8,
    pub within: u32,
    pub range: u32,
}

impl OnGauge {
    /// The fill of this place on a scale of `zones` zones, and the ink on it.
    pub fn blend(self, zones: u8, theme: &Theme) -> (u16, u16) {
        let past = (self.within * ZONE_PARTS).checked_div(self.range);
        let start = u32::from(self.zone.saturating_sub(1)) * ZONE_PARTS;
        theme.blend(zones, start + past.unwrap_or(0).min(ZONE_PARTS))
    }
}

/// Where each zone's share of a whole ends, in [`Shares::WHOLE`] parts
/// from its start: zone 1 first, the zones the effort lacks at the whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shares(pub [u16; 7]);

impl Shares {
    pub const WHOLE: u16 = 1000;
}

pub struct Nothing;

impl Data for Nothing {
    fn metric(&self, _: Metric) -> Option<i32> {
        None
    }

    fn zone(&self, _: Effort) -> Option<u8> {
        None
    }
}

/// Every number a page shows. The first nine are the readings the main
/// page's lower line offers, by the id the preference record stores.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Metric {
    /// Revolutions a minute.
    Cadence,
    /// Metres.
    Distance,
    /// Watts.
    NormalizedPower,
    /// Watts.
    AvgPower,
    /// Beats a minute.
    AvgHeart,
    /// Millimetres a second.
    AvgSpeed,
    Kcal,
    /// Kilojoules.
    Work,
    /// Metres.
    Ascent,
    /// Millimetres a second.
    Speed,
    /// Watts.
    Power,
    /// Beats a minute.
    Heart,
    /// Seconds.
    Elapsed,
    /// Tenths of a percent.
    Grade,
    /// Seconds moving.
    Moving,
    /// Millimetres a second.
    MaxSpeed,
    /// Hundredths of the intensity factor.
    Intensity,
    /// The training stress score.
    Stress,
    /// Seconds the ride has been paused.
    Paused,
    /// Metres above the sea.
    Altitude,
    /// Metres of the barometer's climb under way, so far.
    ClimbDistance,
    /// Metres gained on the barometer's climb under way.
    ClimbGain,
    /// Metres to the top of the map's climb.
    ToTop,
    /// Metres of height left to the top of the map's climb.
    UpToGo,
    /// The chainring in use, counted from 1 (the smallest).
    FrontGear,
    /// The sprocket in use, counted from 1 (the largest on Shimano).
    RearGear,
    /// The shifting system's battery, in percent.
    ShiftBattery,
    /// The bike computer's battery, in percent.
    Battery,
    /// Metres to the nearest radar target.
    Radar,
    /// Degrees Celsius from the barometer's ambient sensor.
    Temperature,
    /// Highest power recorded.
    MaxPower,
    /// Highest heart rate recorded.
    MaxHeart,
    /// Mean cadence while pedalling.
    AvgCadence,
    /// Metres of barometric descent.
    Descent,
    /// Average grade in tenths of a percent.
    AvgGrade,
    /// Metres of ascent per hour over moving time.
    Vam,
    /// Average power per kilogram in tenths.
    Wkg,
    /// Seconds per kilometre.
    Pace,
    /// Maximum power per kilogram in tenths.
    MaxWkg,
    /// Metres of descent per moving hour.
    DescentRate,
    /// Kilocalories per moving hour.
    KcalPerHour,
    /// Average pace in seconds per kilometre.
    AvgPace,
    /// Moving time as a percentage of elapsed time.
    MovingPercent,
    /// Ascent metres per kilometre.
    AscentPerKm,
    /// Descent metres per kilometre.
    DescentPerKm,
    /// Kilocalories per kilometre.
    KcalPerKm,
    /// Kilojoules of work per moving hour.
    WorkPerHour,
    /// Normalized power per kilogram in tenths.
    NpWkg,
    /// Training stress per moving hour.
    StressPerHour,
    /// Kilojoules of work per kilometre.
    WorkPerKm,
    /// Training stress per kilometre.
    StressPerKm,
    /// Kilocalories per moving minute.
    KcalPerMin,
    /// Kilojoules per moving minute.
    WorkPerMin,
    /// Average heart rate as a percentage of threshold.
    AvgHeartPercent,
    /// Maximum heart rate as a percentage of threshold.
    MaxHeartPercent,
    /// Average power as a percentage of FTP.
    AvgPowerFtpPercent,
    /// Kilojoules of work per kilogram of rider weight.
    WorkPerKg,
    /// Paused time as a percentage of elapsed time.
    PausedPercent,
    /// Average power divided by average heart rate, in hundredths.
    PowerPerHeart,
    /// Kilocalories per kilogram of rider weight.
    KcalPerKg,
    /// Metres travelled per kilocalorie.
    DistancePerKcal,
    /// Maximum power as a percentage of FTP.
    MaxPowerFtpPercent,
    /// Training stress per kilogram of rider weight.
    StressPerKg,
    /// Current power zone.
    PowerZone,
    /// Today's sunrise, as local minutes after midnight.
    Sunrise,
    /// Today's sunset, as local minutes after midnight.
    Sunset,
    /// Minutes until today's sunset, none once the sun is down.
    SunsetIn,
    /// Estimated watts from heart rate.
    VirtualPower,
    /// The current gear ratio in hundredths (front teeth / rear teeth * 100).
    GearRatio,
    /// Watts averaged over the lap under way.
    LapPower,
    /// Watts the lap under way averages over or under the one before it.
    LapDelta,
    /// Seconds of the lap under way.
    LapTime,
    /// Metres of the lap under way.
    LapDistance,
    /// Tenths of a percent over the next 500 m of the map's road.
    NextGrade,
    /// Seconds to the top of the map's climb at the last minute's climb rate.
    TopIn,
    /// Metres climbed in an hour at the last minute's rate.
    ClimbRate,
    /// Metres left on the course followed.
    ToGo,
    /// Metres of the map's whole climb.
    ClimbLength,
    /// Tenths of a percent over the map's whole climb.
    ClimbGrade,
    /// Metres of height over the map's whole climb.
    ClimbHeight,
    /// What the shift coach asks for: gears harder, or easier when negative,
    /// zero to stay. The other chainring counts as one; the toast names it.
    Shift,
    /// Metres an hour up or down, by the barometer.
    VerticalSpeed,
    /// The end of today's twilight, as local minutes after midnight.
    LastLight,
    /// Minutes until last light, none once it is dark.
    LastLightIn,
    /// Seconds ahead of the pacer, negative behind.
    PacerTime,
    /// Metres ahead of the pacer, negative behind.
    PacerGap,
    /// The right leg's percent of the power, written as `48/52`.
    Balance,
    /// Percent.
    Smoothness,
    /// Percent.
    Effectiveness,
    /// Km/h of forecast wind against the rider, negative with them.
    Headwind,
    /// Km/h of forecast wind across the road, from the right positive.
    Crosswind,
    /// Km/h of forecast wind, whichever way.
    WindSpeed,
    /// Km/h of its gusts.
    WindGust,
    /// Degrees the bike leans, either way.
    Lean,
    /// The furthest lean of the ride, either way.
    MaxLean,
    /// Hundredths of a g along the road; braking is negative.
    Acceleration,
    /// The hardest braking of the ride, in hundredths of a g.
    MaxBraking,
    /// How rough the road is, in hundredths of a g at 20 km/h.
    Roughness,
    /// Potholes crossed this ride.
    Potholes,
}

/// The C706-style data-item categories.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Speed,
    Distance,
    Time,
    Power,
    Heart,
    Cadence,
    Elevation,
    Temperature,
    Navigation,
    Gears,
    Battery,
    Radar,
    Workout,
    Training,
    Handling,
    Road,
}

// A metric's id is its place in the list: the phone and stored screens keep it.
const _: () = {
    let mut id = 0;
    while id < Metric::COUNT {
        assert!(Metric::ALL[id] as usize == id);
        id += 1;
    }
};

impl Metric {
    pub const COUNT: usize = 99;

    pub const ALL: [Self; Self::COUNT] = [
        Self::Cadence,
        Self::Distance,
        Self::NormalizedPower,
        Self::AvgPower,
        Self::AvgHeart,
        Self::AvgSpeed,
        Self::Kcal,
        Self::Work,
        Self::Ascent,
        Self::Speed,
        Self::Power,
        Self::Heart,
        Self::Elapsed,
        Self::Grade,
        Self::Moving,
        Self::MaxSpeed,
        Self::Intensity,
        Self::Stress,
        Self::Paused,
        Self::Altitude,
        Self::ClimbDistance,
        Self::ClimbGain,
        Self::ToTop,
        Self::UpToGo,
        Self::FrontGear,
        Self::RearGear,
        Self::ShiftBattery,
        Self::Battery,
        Self::Radar,
        Self::Temperature,
        Self::MaxPower,
        Self::MaxHeart,
        Self::AvgCadence,
        Self::Descent,
        Self::AvgGrade,
        Self::Vam,
        Self::Wkg,
        Self::Pace,
        Self::MaxWkg,
        Self::DescentRate,
        Self::KcalPerHour,
        Self::AvgPace,
        Self::MovingPercent,
        Self::AscentPerKm,
        Self::DescentPerKm,
        Self::KcalPerKm,
        Self::WorkPerHour,
        Self::NpWkg,
        Self::StressPerHour,
        Self::WorkPerKm,
        Self::StressPerKm,
        Self::KcalPerMin,
        Self::WorkPerMin,
        Self::AvgHeartPercent,
        Self::MaxHeartPercent,
        Self::AvgPowerFtpPercent,
        Self::WorkPerKg,
        Self::PausedPercent,
        Self::PowerPerHeart,
        Self::KcalPerKg,
        Self::DistancePerKcal,
        Self::MaxPowerFtpPercent,
        Self::StressPerKg,
        Self::PowerZone,
        Self::Sunrise,
        Self::Sunset,
        Self::SunsetIn,
        Self::VirtualPower,
        Self::GearRatio,
        Self::LapPower,
        Self::LapDelta,
        Self::LapTime,
        Self::LapDistance,
        Self::NextGrade,
        Self::TopIn,
        Self::ClimbRate,
        Self::ToGo,
        Self::ClimbLength,
        Self::ClimbGrade,
        Self::ClimbHeight,
        Self::Shift,
        Self::VerticalSpeed,
        Self::LastLight,
        Self::LastLightIn,
        Self::PacerTime,
        Self::PacerGap,
        Self::Balance,
        Self::Smoothness,
        Self::Effectiveness,
        Self::Headwind,
        Self::Crosswind,
        Self::WindSpeed,
        Self::WindGust,
        Self::Lean,
        Self::MaxLean,
        Self::Acceleration,
        Self::MaxBraking,
        Self::Roughness,
        Self::Potholes,
    ];

    pub const fn from_id(id: u8) -> Option<Self> {
        if (id as usize) < Self::COUNT {
            Some(Self::ALL[id as usize])
        } else {
            None
        }
    }

    pub const fn id(self) -> u8 {
        self as u8
    }

    /// What a caption calls it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Cadence => "CADENCE",
            Self::Distance => "DISTANCE",
            Self::NormalizedPower => "NP",
            Self::AvgPower => "AVG POWER",
            Self::AvgHeart => "AVG HR",
            Self::AvgSpeed => "AVG SPEED",
            Self::Kcal => "KCAL",
            Self::Work => "WORK",
            Self::Ascent => "ASCENT",
            Self::Speed => "SPEED",
            Self::Power => "POWER",
            Self::Heart => "HEART",
            Self::Elapsed => "TIME",
            Self::Grade => "GRADE",
            Self::Moving => "MOVING",
            Self::MaxSpeed => "MAX SPEED",
            Self::Intensity => "IF",
            Self::Stress => "TSS",
            Self::Paused => "PAUSED",
            Self::Altitude => "ALTITUDE",
            Self::ClimbDistance => "CLIMB DIST",
            Self::ClimbGain => "CLIMB ELEV",
            Self::ToTop => "DIST TO TOP",
            Self::UpToGo => "ELEV TO TOP",
            Self::FrontGear => "FRONT GEAR",
            Self::RearGear => "REAR GEAR",
            Self::ShiftBattery => "DI2 BATT",
            Self::Battery => "BATTERY",
            Self::Radar => "RADAR",
            Self::Temperature => "TEMP",
            Self::MaxPower => "MAX POWER",
            Self::MaxHeart => "MAX HEART",
            Self::AvgCadence => "AVG CAD",
            Self::Descent => "DESCENT",
            Self::AvgGrade => "AVG GRADE",
            Self::Vam => "VAM",
            Self::Wkg => "W/KG",
            Self::Pace => "PACE",
            Self::MaxWkg => "MAX W/KG",
            Self::DescentRate => "DESCENT RATE",
            Self::KcalPerHour => "KCAL/H",
            Self::AvgPace => "AVG PACE",
            Self::MovingPercent => "MOVING",
            Self::AscentPerKm => "ASCENT/KM",
            Self::DescentPerKm => "DESCENT/KM",
            Self::KcalPerKm => "KCAL/KM",
            Self::WorkPerHour => "KJ/H",
            Self::NpWkg => "NP W/KG",
            Self::StressPerHour => "TSS/H",
            Self::WorkPerKm => "KJ/KM",
            Self::StressPerKm => "TSS/KM",
            Self::KcalPerMin => "KCAL/MIN",
            Self::WorkPerMin => "KJ/MIN",
            Self::AvgHeartPercent => "AVG HR%",
            Self::MaxHeartPercent => "MAX HR%",
            Self::AvgPowerFtpPercent => "AVG FTP%",
            Self::WorkPerKg => "KJ/KG",
            Self::PausedPercent => "PAUSED",
            Self::PowerPerHeart => "W/BPM",
            Self::KcalPerKg => "KCAL/KG",
            Self::DistancePerKcal => "M/KCAL",
            Self::MaxPowerFtpPercent => "MAX FTP%",
            Self::StressPerKg => "TSS/KG",
            Self::PowerZone => "POWER ZONE",
            Self::Sunrise => "SUNRISE",
            Self::Sunset => "SUNSET",
            Self::SunsetIn => "SUNSET IN",
            Self::VirtualPower => "HR POWER",
            Self::GearRatio => "GEAR RATIO",
            Self::LapPower => "LAP POWER",
            Self::LapDelta => "VS LAST LAP",
            Self::LapTime => "LAP TIME",
            Self::LapDistance => "LAP DIST",
            Self::NextGrade => "NEXT 500 M",
            Self::TopIn => "TOP IN",
            Self::ClimbRate => "CLIMB RATE",
            Self::ToGo => "TO GO",
            Self::ClimbLength => "CLIMB LENGTH",
            Self::ClimbGrade => "CLIMB AVG",
            Self::ClimbHeight => "CLIMB HEIGHT",
            Self::Shift => "SHIFT",
            Self::VerticalSpeed => "VERT SPEED",
            Self::LastLight => "LAST LIGHT",
            Self::LastLightIn => "DARK IN",
            Self::PacerTime => "PACER TIME",
            Self::PacerGap => "PACER GAP",
            Self::Balance => "L/R BALANCE",
            Self::Smoothness => "SMOOTHNESS",
            Self::Effectiveness => "TORQUE EFF",
            Self::Headwind => "HEADWIND",
            Self::Crosswind => "CROSSWIND",
            Self::WindSpeed => "WIND",
            Self::WindGust => "GUSTS",
            Self::Lean => "LEAN",
            Self::MaxLean => "MAX LEAN",
            Self::Acceleration => "ACCEL",
            Self::MaxBraking => "MAX BRAKE",
            Self::Roughness => "ROUGHNESS",
            Self::Potholes => "POTHOLES",
        }
    }

    /// The C706-style category this metric belongs to.
    pub const fn category(self) -> Category {
        match self {
            Self::Speed | Self::AvgSpeed | Self::MaxSpeed | Self::Pace | Self::AvgPace => {
                Category::Speed
            }
            Self::Distance | Self::LapDistance | Self::ToGo | Self::PacerGap => Category::Distance,
            Self::Elapsed
            | Self::Moving
            | Self::Paused
            | Self::MovingPercent
            | Self::PausedPercent
            | Self::Sunrise
            | Self::Sunset
            | Self::SunsetIn
            | Self::LastLight
            | Self::LastLightIn
            | Self::LapTime
            | Self::TopIn
            | Self::PacerTime => Category::Time,
            Self::NormalizedPower
            | Self::AvgPower
            | Self::Power
            | Self::MaxPower
            | Self::Wkg
            | Self::MaxWkg
            | Self::NpWkg
            | Self::AvgPowerFtpPercent
            | Self::PowerPerHeart
            | Self::MaxPowerFtpPercent
            | Self::PowerZone
            | Self::VirtualPower
            | Self::LapPower
            | Self::LapDelta
            | Self::Balance
            | Self::Smoothness
            | Self::Effectiveness => Category::Power,
            Self::AvgHeart
            | Self::Heart
            | Self::MaxHeart
            | Self::AvgHeartPercent
            | Self::MaxHeartPercent => Category::Heart,
            Self::Cadence | Self::AvgCadence | Self::FrontGear | Self::RearGear => {
                Category::Cadence
            }
            Self::ClimbDistance
            | Self::ClimbGain
            | Self::ToTop
            | Self::UpToGo
            | Self::Ascent
            | Self::Altitude
            | Self::Descent
            | Self::AvgGrade
            | Self::Vam
            | Self::DescentRate
            | Self::AscentPerKm
            | Self::DescentPerKm
            | Self::NextGrade
            | Self::ClimbRate
            | Self::ClimbLength
            | Self::ClimbGrade
            | Self::ClimbHeight
            | Self::VerticalSpeed => Category::Elevation,
            Self::Temperature => Category::Temperature,
            Self::Grade | Self::Headwind | Self::Crosswind | Self::WindSpeed | Self::WindGust => {
                Category::Navigation
            }
            Self::ShiftBattery | Self::GearRatio | Self::Shift => Category::Gears,
            Self::Battery => Category::Battery,
            Self::Radar => Category::Radar,
            Self::Kcal
            | Self::Work
            | Self::KcalPerHour
            | Self::KcalPerKm
            | Self::WorkPerHour
            | Self::WorkPerKm
            | Self::KcalPerMin
            | Self::WorkPerMin
            | Self::WorkPerKg
            | Self::KcalPerKg
            | Self::DistancePerKcal => Category::Workout,
            Self::Intensity
            | Self::Stress
            | Self::StressPerHour
            | Self::StressPerKm
            | Self::StressPerKg => Category::Training,
            Self::Lean | Self::MaxLean | Self::Acceleration | Self::MaxBraking => {
                Category::Handling
            }
            Self::Roughness | Self::Potholes => Category::Road,
        }
    }

    /// The caption over the value where a page names it, as the arrival
    /// totals do. Each names the unit or needs none beside the value, but
    /// the distance, whose unit follows the value.
    pub const fn caption(self) -> &'static str {
        match self {
            Self::Elapsed => "RIDE TIME",
            Self::AvgSpeed => "AVG KM/H",
            Self::AvgPower => "AVG W",
            Self::AvgHeart => "AVG BPM",
            _ => self.name(),
        }
    }

    /// The titles of a reading whose sign says which way, positive first.
    pub const fn ways(self) -> Option<[&'static str; 2]> {
        match self {
            Self::Headwind => Some(["HEADWIND", "TAILWIND"]),
            Self::Crosswind => Some(["RIGHT WIND", "LEFT WIND"]),
            _ => None,
        }
    }

    /// The unit written beside the value. The three averages share one,
    /// and their colour says which reading it is: the half-width slot has
    /// no room for more.
    pub const fn unit(self) -> &'static str {
        match self {
            Self::Cadence => "RPM",
            Self::Distance => "KM",
            Self::NormalizedPower => "NP",
            Self::AvgPower | Self::AvgHeart | Self::AvgSpeed => "AVG",
            Self::Kcal => "KCAL",
            Self::Work => "KJ",
            Self::Ascent | Self::Altitude | Self::ClimbGain | Self::UpToGo | Self::ClimbHeight => {
                "M"
            }
            Self::ClimbDistance
            | Self::ToTop
            | Self::LapDistance
            | Self::ToGo
            | Self::ClimbLength => "KM",
            Self::ClimbRate | Self::VerticalSpeed => "M/H",
            Self::Descent | Self::PacerGap => "M",
            Self::Speed => "KM/H",
            Self::Power => "W",
            Self::Heart => "BPM",
            Self::MaxSpeed
            | Self::Headwind
            | Self::Crosswind
            | Self::WindSpeed
            | Self::WindGust => "KM/H",
            Self::Stress => "TSS",
            Self::ShiftBattery
            | Self::Battery
            | Self::Balance
            | Self::Smoothness
            | Self::Effectiveness => "%",
            Self::VirtualPower | Self::LapPower | Self::LapDelta => "W",
            Self::Radar => "M",
            Self::Temperature => "°C",
            Self::MaxPower => "W",
            Self::MaxHeart => "BPM",
            Self::AvgCadence => "RPM",
            Self::Vam => "M/H",
            Self::Wkg | Self::MaxWkg => "W/KG",
            Self::Pace => "/KM",
            Self::DescentRate => "M/H",
            Self::KcalPerHour => "KCAL/H",
            Self::AvgPace => "/KM",
            Self::MovingPercent => "%",
            Self::AscentPerKm | Self::DescentPerKm => "M/KM",
            Self::KcalPerKm => "KCAL/KM",
            Self::WorkPerHour => "KJ/H",
            Self::NpWkg => "W/KG",
            Self::StressPerHour => "TSS/H",
            Self::WorkPerKm => "KJ/KM",
            Self::StressPerKm => "TSS/KM",
            Self::KcalPerMin => "KCAL/MIN",
            Self::WorkPerMin => "KJ/MIN",
            Self::AvgHeartPercent => "%",
            Self::MaxHeartPercent => "%",
            Self::AvgPowerFtpPercent => "%",
            Self::WorkPerKg => "KJ/KG",
            Self::PausedPercent => "%",
            Self::PowerPerHeart => "W/BPM",
            Self::KcalPerKg => "KCAL/KG",
            Self::DistancePerKcal => "M/KCAL",
            Self::MaxPowerFtpPercent => "%",
            Self::StressPerKg => "TSS/KG",
            Self::PowerZone => "ZONE",
            Self::Lean | Self::MaxLean => "DEG",
            Self::Acceleration | Self::MaxBraking | Self::Roughness => "G",
            Self::Elapsed
            | Self::Grade
            | Self::AvgGrade
            | Self::Moving
            | Self::Intensity
            | Self::Paused
            | Self::FrontGear
            | Self::RearGear
            | Self::Potholes
            | Self::Sunrise
            | Self::Sunset
            | Self::SunsetIn
            | Self::GearRatio
            | Self::LapTime
            | Self::NextGrade
            | Self::TopIn
            | Self::ClimbGrade
            | Self::LastLight
            | Self::LastLightIn
            | Self::PacerTime
            | Self::Shift => "",
        }
    }

    /// The unit beside a captioned value: only where the caption does not
    /// name it.
    pub const fn captioned_unit(self) -> &'static str {
        match self {
            Self::Distance => self.unit(),
            _ => "",
        }
    }

    /// The caption in the rider's chosen units.
    pub const fn caption_units(self, units: Units) -> &'static str {
        match (self, units) {
            (Self::AvgSpeed, Units::Imperial) => "AVG MPH",
            _ => self.caption(),
        }
    }

    /// The unit beside the value in the rider's chosen units.
    pub const fn unit_units(self, units: Units) -> &'static str {
        match (self, units) {
            (Self::Distance | Self::ClimbDistance | Self::ToTop | Self::ToGo, Units::Imperial) => {
                "MI"
            }
            (Self::Speed | Self::MaxSpeed, Units::Imperial) => "MPH",
            (Self::Ascent | Self::Altitude | Self::ClimbGain | Self::UpToGo, Units::Imperial) => {
                "FT"
            }
            _ => self.unit(),
        }
    }

    pub const fn captioned_unit_units(self, units: Units) -> &'static str {
        match self {
            Self::Distance => self.unit_units(units),
            _ => "",
        }
    }

    pub const fn color(self) -> u16 {
        match self {
            Self::Cadence => CADENCE,
            Self::Distance
            | Self::Kcal
            | Self::Work
            | Self::Elapsed
            | Self::Moving
            | Self::Altitude
            | Self::ClimbDistance
            | Self::ClimbGain
            | Self::ToTop
            | Self::UpToGo
            | Self::FrontGear
            | Self::RearGear
            | Self::ShiftBattery
            | Self::Sunrise
            | Self::Sunset
            | Self::SunsetIn
            | Self::GearRatio
            | Self::LapTime
            | Self::LapDistance
            | Self::TopIn
            | Self::ClimbRate
            | Self::ToGo
            | Self::ClimbLength
            | Self::ClimbHeight
            | Self::LastLight
            | Self::LastLightIn
            | Self::PacerTime
            | Self::PacerGap
            | Self::Shift
            | Self::Headwind
            | Self::Crosswind
            | Self::WindSpeed
            | Self::WindGust
            | Self::Battery
            | Self::Radar
            | Self::Temperature
            | Self::MaxPower
            | Self::MaxHeart
            | Self::AvgCadence
            | Self::AvgGrade
            | Self::Vam
            | Self::Wkg
            | Self::MaxWkg
            | Self::Pace
            | Self::DescentRate
            | Self::KcalPerHour
            | Self::AvgPace
            | Self::MovingPercent
            | Self::AscentPerKm
            | Self::DescentPerKm
            | Self::KcalPerKm
            | Self::WorkPerHour
            | Self::NpWkg
            | Self::StressPerHour
            | Self::WorkPerKm
            | Self::StressPerKm
            | Self::KcalPerMin
            | Self::WorkPerMin
            | Self::AvgHeartPercent
            | Self::MaxHeartPercent
            | Self::AvgPowerFtpPercent
            | Self::WorkPerKg
            | Self::PausedPercent
            | Self::KcalPerKg
            | Self::DistancePerKcal
            | Self::MaxPowerFtpPercent
            | Self::StressPerKg
            | Self::PowerZone
            | Self::Lean
            | Self::MaxLean
            | Self::Acceleration
            | Self::MaxBraking
            | Self::Roughness
            | Self::Potholes => WHITE,
            Self::NormalizedPower
            | Self::AvgPower
            | Self::Power
            | Self::VirtualPower
            | Self::Intensity
            | Self::PowerPerHeart
            | Self::Stress
            | Self::LapPower
            | Self::LapDelta
            | Self::Balance
            | Self::Smoothness
            | Self::Effectiveness => POWER,
            Self::AvgHeart | Self::Heart => HEART,
            Self::AvgSpeed | Self::Speed | Self::MaxSpeed => SPEED,
            Self::Ascent
            | Self::Descent
            | Self::VerticalSpeed
            | Self::Grade
            | Self::NextGrade
            | Self::ClimbGrade => GRADE,
            Self::Paused => SECONDARY,
        }
    }

    /// The reading's name in a trace's shown line, if it has one there.
    pub const fn shown(self) -> Option<&'static str> {
        match self {
            Self::Cadence => Some("cad"),
            Self::Distance => Some("dist"),
            Self::Speed => Some("speed"),
            Self::Power => Some("power"),
            Self::Heart => Some("hr"),
            Self::Elapsed => Some("time"),
            Self::Grade => Some("grade"),
            _ => None,
        }
    }

    /// The lowest and highest reading `write` shows, in the reading's own
    /// unit. A reading past either end shows as that end. A reading sheds
    /// precision before it needs a wider look (see `turn`); one with none
    /// to shed, as whole watts past 999, has its looks measured on its end.
    pub(crate) const fn ends(self) -> (i32, i32) {
        match self {
            Self::Speed | Self::AvgSpeed | Self::MaxSpeed => {
                (0, tornante_domain::ride::gps_speed::MAX_SPEED_MM_S as i32)
            }
            Self::Power | Self::AvgPower | Self::NormalizedPower | Self::Stress => (0, 9999),
            Self::Heart | Self::AvgHeart | Self::Cadence => (0, 999),
            Self::Distance => (0, 9_999_900),
            Self::ClimbDistance | Self::ToTop => (0, 999_900),
            Self::Altitude => (-999, 9999),
            Self::ClimbGain | Self::UpToGo => (0, 9999),
            Self::Elapsed | Self::Moving | Self::Paused => (0, 99 * 3600 + 59 * 60 + 59),
            Self::Grade => (-999, 999),
            Self::Intensity => (0, 999),
            Self::Kcal => (0, 999_499),
            Self::Work | Self::Ascent => (0, 99_999),
            Self::FrontGear | Self::RearGear => (1, 13),
            Self::ShiftBattery
            | Self::Battery
            | Self::Balance
            | Self::Smoothness
            | Self::Effectiveness => (0, 100),
            Self::Sunrise | Self::Sunset | Self::SunsetIn => (0, 1439),
            Self::VirtualPower => (0, 9999),
            Self::GearRatio => (0, 999),
            Self::LapPower | Self::ClimbHeight | Self::ClimbRate => (0, 9999),
            Self::LapDelta => (-999, 999),
            // A lap past ten hours stays at its last second.
            Self::LapTime | Self::TopIn => (0, 10 * 3600 - 1),
            Self::LapDistance | Self::ToGo | Self::ClimbLength => (0, 999_900),
            Self::NextGrade | Self::ClimbGrade => (-999, 999),
            Self::Shift => (-3, 3),
            Self::VerticalSpeed => (-9999, 9999),
            Self::Descent => (0, 99_999),
            Self::LastLight | Self::LastLightIn => (0, 1439),
            Self::PacerTime => (-(99 * 60 + 59), 99 * 60 + 59),
            Self::PacerGap => (-9999, 9999),
            // A forecast hour holds no more in a byte.
            Self::Headwind | Self::Crosswind => (-255, 255),
            Self::WindSpeed | Self::WindGust => (0, 255),
            Self::Radar => (0, 999),
            Self::Temperature => (-99, 99),
            Self::MaxPower | Self::MaxHeart | Self::AvgCadence => (0, 999),
            Self::AvgGrade => (-999, 999),
            Self::Vam => (0, 9999),
            Self::Wkg | Self::MaxWkg => (0, 999),
            Self::Pace => (0, 9999),
            Self::DescentRate | Self::KcalPerHour => (0, 99_999),
            Self::AvgPace => (0, 9999),
            Self::MovingPercent => (0, 100),
            Self::AscentPerKm | Self::DescentPerKm => (0, 9999),
            Self::KcalPerKm => (0, 99_999),
            Self::WorkPerHour => (0, 99_999),
            Self::NpWkg => (0, 999),
            Self::StressPerHour => (0, 9999),
            Self::WorkPerKm | Self::StressPerKm => (0, 99_999),
            Self::KcalPerMin | Self::WorkPerMin => (0, 999),
            Self::AvgHeartPercent | Self::MaxHeartPercent | Self::AvgPowerFtpPercent => (0, 999),
            Self::WorkPerKg => (0, 99_999),
            Self::PausedPercent => (0, 100),
            Self::PowerPerHeart | Self::MaxPowerFtpPercent => (0, 999),
            Self::KcalPerKg | Self::DistancePerKcal | Self::StressPerKg => (0, 99_999),
            Self::PowerZone => (0, 9),
            Self::Lean | Self::MaxLean => (0, 90),
            Self::Acceleration => (-128, 127),
            Self::MaxBraking => (0, 128),
            Self::Roughness | Self::Potholes => (0, 999),
        }
    }

    /// The last reading `write` shows in its first format, for a reading
    /// that changes format before its high end: speed sheds its decimal
    /// from 100 km/h, the distance one of its two from 100 km, and the kcal
    /// count goes to thousands past 9999.
    pub(crate) const fn turn(self) -> Option<i32> {
        match self {
            Self::Speed | Self::AvgSpeed | Self::MaxSpeed => Some(SPEED_TENTHS_MOST),
            Self::Distance => Some(99_994),
            Self::Kcal => Some(WHOLE),
            _ => None,
        }
    }

    /// The texts that bound what `write` shows: the dash of no reading,
    /// the two ends, and the last reading before a change of format. Every
    /// digit has one advance in every face, so no reading draws wider than
    /// the widest of them.
    pub fn extremes(self) -> [Text<12>; 4] {
        let (low, high) = self.ends();
        let mut texts = [Text::new(), Text::new(), Text::new(), Text::new()];
        self.write(None, &mut texts[0]);
        self.write(Some(low), &mut texts[1]);
        self.write(Some(high), &mut texts[2]);
        self.write(Some(self.turn().unwrap_or(high)), &mut texts[3]);
        texts
    }

    /// `write` in the rider's chosen units.
    pub fn write_units(self, value: Option<i32>, out: &mut Text<12>, units: Units) {
        if units == Units::Metric {
            self.write(value, out);
            return;
        }
        let (low, high) = self.ends();
        let value = value.map(|value| value.clamp(low, high));
        match self {
            Self::Temperature => ride::whole(out, value),
            Self::Speed | Self::AvgSpeed | Self::MaxSpeed => match value.filter(|v| *v >= 0) {
                Some(mm_s) => {
                    let tenths = (u64::from(mm_s as u32) * 36_000 + 804_672) / 1_609_344;
                    if tenths >= 1000 {
                        let _ = write!(out, "{}", tenths / 10);
                    } else {
                        let _ = write!(out, "{}.{}", tenths / 10, tenths % 10);
                    }
                }
                None => {
                    let _ = out.push_str("--");
                }
            },
            Self::Distance => miles(out, value.map_or(0, |v| v.max(0) as u64)),
            Self::ClimbDistance | Self::ToTop | Self::ToGo => match value.filter(|v| *v >= 0) {
                Some(metres) => miles(out, metres as u64),
                None => {
                    let _ = out.push_str("--");
                }
            },
            Self::Ascent | Self::Altitude | Self::ClimbGain | Self::UpToGo => match value {
                Some(metres) => {
                    let sign = if metres < 0 { "-" } else { "" };
                    let feet = (i64::from(metres.unsigned_abs()) * 328_084 + 50_000) / 100_000;
                    let _ = write!(out, "{sign}{feet}");
                }
                None => {
                    let _ = out.push_str("--");
                }
            },
            _ => self.write(value, out),
        }
    }

    pub fn write(self, value: Option<i32>, out: &mut Text<12>) {
        let (low, high) = self.ends();
        let value = value.map(|value| value.clamp(low, high));
        let whole = |out: &mut Text<12>| ride::whole(out, value);
        let unsigned = value.map(|value| value.max(0) as u32);
        match self {
            Self::Speed | Self::AvgSpeed | Self::MaxSpeed => match unsigned {
                Some(mm_s) if mm_s > SPEED_TENTHS_MOST as u32 => {
                    let _ = write!(out, "{}", u64::from(mm_s) * 36 / 10_000);
                }
                _ => ride::speed(out, unsigned),
            },
            Self::Distance => ride::kilometres(out, u64::from(unsigned.unwrap_or(0)) * 1000),
            Self::ClimbDistance
            | Self::ToTop
            | Self::LapDistance
            | Self::ToGo
            | Self::ClimbLength => match unsigned {
                Some(metres) => ride::kilometres(out, u64::from(metres) * 1000),
                None => whole(out),
            },
            Self::Elapsed => ride::elapsed(out, u64::from(unsigned.unwrap_or(0))),
            Self::LapTime | Self::TopIn => match unsigned {
                Some(seconds) => ride::workout::clock(out, seconds),
                None => whole(out),
            },
            Self::Moving | Self::Paused => match unsigned {
                Some(seconds) => ride::lap_time(out, u64::from(seconds)),
                None => whole(out),
            },
            Self::Grade | Self::AvgGrade | Self::NextGrade | Self::ClimbGrade => {
                ride::grade(out, value)
            }
            Self::LapDelta | Self::Shift | Self::PacerGap | Self::VerticalSpeed => {
                signed(out, value)
            }
            Self::PacerTime => signed_clock(out, value),
            Self::Wkg | Self::MaxWkg | Self::NpWkg => match value {
                Some(wkg) => {
                    let _ = write!(out, "{}.{}", wkg / 10, wkg % 10);
                }
                None => {
                    let _ = out.push_str("--");
                }
            },
            Self::Pace | Self::AvgPace => match value {
                Some(seconds) => ride::lap_time(out, seconds.max(0) as u64),
                None => {
                    let _ = out.push_str("--");
                }
            },
            Self::Intensity | Self::PowerPerHeart | Self::MaxBraking | Self::Roughness => {
                hundredths(out, unsigned)
            }
            Self::Acceleration => {
                if value.is_some_and(|value| value < 0) {
                    let _ = out.push_str("-");
                }
                hundredths(out, value.map(i32::unsigned_abs));
            }
            Self::Kcal => thousands(out, unsigned),
            Self::Sunrise | Self::Sunset | Self::LastLight => minutes_of_day(out, unsigned),
            Self::SunsetIn | Self::LastLightIn => remaining_minutes(out, unsigned),
            Self::GearRatio => gear_ratio(out, unsigned),
            Self::Balance => sides(out, unsigned),
            Self::Cadence
            | Self::NormalizedPower
            | Self::AvgPower
            | Self::AvgHeart
            | Self::Work
            | Self::Ascent
            | Self::Power
            | Self::Heart
            | Self::Stress
            | Self::Altitude
            | Self::ClimbGain
            | Self::UpToGo
            | Self::FrontGear
            | Self::RearGear
            | Self::ShiftBattery
            | Self::VirtualPower
            | Self::LapPower
            | Self::ClimbRate
            | Self::Descent
            | Self::Smoothness
            | Self::Effectiveness
            | Self::WindSpeed
            | Self::WindGust
            | Self::ClimbHeight
            | Self::Battery
            | Self::Radar
            | Self::Temperature
            | Self::MaxPower
            | Self::MaxHeart
            | Self::AvgCadence
            | Self::Vam
            | Self::DescentRate
            | Self::KcalPerHour
            | Self::MovingPercent
            | Self::AscentPerKm
            | Self::DescentPerKm
            | Self::KcalPerKm
            | Self::WorkPerHour
            | Self::StressPerHour
            | Self::WorkPerKm
            | Self::StressPerKm
            | Self::KcalPerMin
            | Self::WorkPerMin
            | Self::AvgHeartPercent
            | Self::MaxHeartPercent
            | Self::AvgPowerFtpPercent
            | Self::WorkPerKg
            | Self::PausedPercent
            | Self::KcalPerKg
            | Self::DistancePerKcal
            | Self::MaxPowerFtpPercent
            | Self::StressPerKg
            | Self::PowerZone
            | Self::Lean
            | Self::MaxLean
            | Self::Potholes => whole(out),
            // The title says which way it blows.
            Self::Headwind | Self::Crosswind => ride::whole(out, value.map(i32::abs)),
        }
    }
}

fn miles(out: &mut Text<12>, metres: u64) {
    let hundredths = (metres * 100_000 + 804_672) / 1_609_344;
    let _ = if hundredths < 10_000 {
        write!(out, "{}.{:02}", hundredths / 100, hundredths % 100)
    } else {
        write!(out, "{}.{}", hundredths / 100, hundredths % 100 / 10)
    };
}

const WHOLE: i32 = 9_999;

/// The fastest speed, in mm/s, shown with its tenth: 99.9 km/h. From
/// 100 km/h speed reads in whole km/h, so it never needs a wider look.
const SPEED_TENTHS_MOST: i32 = (1_000_000 - 1) / 36;

fn hundredths(out: &mut Text<12>, value: Option<u32>) {
    let _ = match value {
        Some(v) => write!(out, "{}.{:02}", v / 100, v % 100),
        None => out.push_str("--"),
    };
}

/// A difference with its sign: `+5`, `-12`, `0`.
fn signed(out: &mut Text<12>, value: Option<i32>) {
    let _ = match value {
        Some(0) => out.push_str("0"),
        Some(value) => write!(out, "{value:+}"),
        None => out.push_str("--"),
    };
}

/// Minutes and seconds with their sign: `+0:45`, `-12:05`.
fn signed_clock(out: &mut Text<12>, seconds: Option<i32>) {
    let _ = match seconds {
        Some(seconds) => {
            let sign = match seconds {
                0 => "",
                1.. => "+",
                _ => "-",
            };
            let seconds = seconds.unsigned_abs();
            write!(out, "{sign}{}:{:02}", seconds / 60, seconds % 60)
        }
        None => out.push_str("--"),
    };
}

/// A count that must fit four digits: whole up to 9999, then to the nearest
/// thousand ("10K") so a long ride never shows a cut-off number.
fn thousands(value: &mut Text<12>, reading: Option<u32>) {
    match reading {
        Some(count) if count > WHOLE as u32 => {
            let _ = write!(value, "{}K", count.saturating_add(500) / 1000);
        }
        _ => ride::whole(value, reading),
    }
}

/// A local time of day in twelve-hour form, as the clock writes it.
fn minutes_of_day(out: &mut Text<12>, minutes: Option<u32>) {
    match minutes {
        Some(minutes) => {
            let minutes = minutes.min(1439);
            let hour = minutes / 60;
            let _ = write!(out, "{}:{:02}", (hour + 11) % 12 + 1, minutes % 60);
        }
        None => {
            let _ = out.push_str("--");
        }
    }
}

/// Hours and minutes left, at most four digits plus a colon.
fn remaining_minutes(out: &mut Text<12>, minutes: Option<u32>) {
    match minutes {
        Some(minutes) => {
            let _ = write!(out, "{}:{:02}", minutes / 60, minutes % 60);
        }
        None => {
            let _ = out.push_str("--");
        }
    }
}

/// The left and the right leg's percent, as `48/52`.
fn sides(out: &mut Text<12>, right: Option<u32>) {
    let _ = match right {
        Some(right) => write!(out, "{}/{right}", 100u32.saturating_sub(right)),
        None => out.push_str("--"),
    };
}

/// A gear ratio with two decimals, as `2.50`.
fn gear_ratio(out: &mut Text<12>, hundredths: Option<u32>) {
    match hundredths {
        Some(hundredths) => {
            let _ = write!(out, "{}.{:02}", hundredths / 100, hundredths % 100);
        }
        None => {
            let _ = out.push_str("--");
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Effort {
    Power,
    Heart,
}

impl Effort {
    pub const fn from_id(id: u8) -> Option<Self> {
        match id {
            0 => Some(Self::Power),
            1 => Some(Self::Heart),
            _ => None,
        }
    }

    pub const fn id(self) -> u8 {
        self as u8
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Power => "POWER",
            Self::Heart => "HEART",
        }
    }

    pub const fn zones(self) -> u8 {
        match self {
            Self::Power => 7,
            Self::Heart => 5,
        }
    }

    pub const fn color(self) -> u16 {
        match self {
            Self::Power => POWER,
            Self::Heart => HEART,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firmware_shell::rendering::font::{Face, FaceRole};
    use std::vec::Vec;
    use tornante_draw::panels::ALL;

    /// Every reading across each metric's whole range draws no wider, in
    /// any face a reading takes on any panel, than the widest of the texts
    /// its looks are measured on.
    #[test]
    fn imperial_units_convert_speed_distance_and_height() {
        let mut text = Text::<12>::new();
        Metric::Speed.write_units(Some(2778), &mut text, Units::Imperial);
        assert_eq!(text.as_str(), "6.2");
        let mut text = Text::<12>::new();
        Metric::Distance.write_units(Some(1609), &mut text, Units::Imperial);
        assert_eq!(text.as_str(), "1.00");
        let mut text = Text::<12>::new();
        Metric::Ascent.write_units(Some(100), &mut text, Units::Imperial);
        assert_eq!(text.as_str(), "328");
        assert_eq!(Metric::Speed.unit_units(Units::Imperial), "MPH");
        assert_eq!(Metric::Distance.unit_units(Units::Imperial), "MI");
        assert_eq!(Metric::Ascent.unit_units(Units::Imperial), "FT");
        assert_eq!(Metric::AvgSpeed.caption_units(Units::Imperial), "AVG MPH");
        let mut text = Text::<12>::new();
        Metric::Speed.write_units(Some(2778), &mut text, Units::Metric);
        assert_eq!(text.as_str(), "10.0");
    }

    #[test]
    fn battery_and_radar_fields_format_their_percent_and_metres() {
        let mut text = Text::<12>::new();
        Metric::Battery.write(Some(87), &mut text);
        assert_eq!(text.as_str(), "87");
        assert_eq!(Metric::Battery.unit_units(Units::Imperial), "%");
        let mut text = Text::<12>::new();
        Metric::Radar.write(Some(42), &mut text);
        assert_eq!(text.as_str(), "42");
        assert_eq!(Metric::Radar.unit_units(Units::Metric), "M");
    }

    #[test]
    fn no_reading_draws_wider_than_its_extremes() {
        let roles = [
            FaceRole::Hero,
            FaceRole::Large,
            FaceRole::Value,
            FaceRole::Body,
            FaceRole::Caption,
        ];
        let mut faces: Vec<&'static Face> = Vec::new();
        for device in ALL {
            for role in roles {
                let face = device.scaled.face(role);
                if !faces.iter().any(|seen| core::ptr::eq(*seen, face)) {
                    faces.push(face);
                }
            }
        }
        for metric in Metric::ALL {
            let extremes = metric.extremes();
            let bounds: Vec<usize> = faces
                .iter()
                .map(|face| {
                    let widths = extremes.iter().map(|text| face.width(text.as_bytes()));
                    widths.max().unwrap()
                })
                .collect();
            let (low, high) = metric.ends();
            for value in low..=high {
                let mut text = Text::<12>::new();
                metric.write(Some(value), &mut text);
                for (face, &bound) in faces.iter().zip(&bounds) {
                    let width = face.width(text.as_bytes());
                    assert!(
                        width <= bound,
                        "{metric:?} {value} reads {:?}, {width} px past {bound}",
                        text.as_str()
                    );
                }
            }
        }
    }

    #[test]
    fn the_new_fields_format_their_own_reading() {
        let written = |metric: Metric, value: Option<i32>| {
            let mut text = Text::<12>::new();
            metric.write(value, &mut text);
            std::string::String::from(text.as_str())
        };
        assert_eq!(written(Metric::Sunrise, Some(430)), "7:10");
        assert_eq!(written(Metric::Sunset, Some(1075)), "5:55");
        assert_eq!(written(Metric::SunsetIn, Some(90)), "1:30");
        assert_eq!(written(Metric::Sunrise, None), "--");
        assert_eq!(written(Metric::VirtualPower, Some(213)), "213");
        assert_eq!(written(Metric::GearRatio, Some(250)), "2.50");
        assert_eq!(written(Metric::GearRatio, None), "--");
    }
}

/// A static page's words and state, as the runtime prepared them for the
/// frame.
#[derive(Clone, Copy)]
pub enum PageData<'a> {
    None,
    Home(&'a crate::screens::home::Home),
    /// The reveal's progress, in thousandths.
    Brand(u16),
}
