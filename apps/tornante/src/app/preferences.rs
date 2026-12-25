use super::Runtime;
use super::looks::{self, Controls, Looks};
use super::mode::DisplayMode;
use crate::clock::Zone;
use crate::screens::ride::RidePage;
use device_api::display::Display;
use device_api::input::InputSource;
use device_api::power::Power;
use device_api::storage::OwnedFlash;
use firmware_shell::preferences::{AppPreferences, Settings, Source};
use firmware_shell::shell::Shell;
use terrain::route::{Preferences as Routing, Surface, Traffic};
use tornante_domain::kept::RETRY_MS;
use tornante_domain::ride::laps::AutoLap;
use tornante_domain::ride::rider::{self, Rider};
use tornante_domain::ride::wheel_size::PLAUSIBLE_MM;
use tornante_domain::ride::zones::TrainingProfile;
use tornante_domain::sensors::saved::{FIELD_CAPACITY, Saved};

const VERSION: u8 = 21;
/// The circumference assumed until one is set or learned.
pub const DEFAULT_WHEEL_MM: u16 = tornante_domain::ride::metrics::WHEEL_MM as u16;
const PROFILE_LENGTH: usize = 5;
const ALERTS_LENGTH: usize = 9;
const WHEEL_LENGTH: usize = 3;
const ZONE_LENGTH: usize = 2;
const DRIVETRAIN_FRONT: usize = 3;
const DRIVETRAIN_REAR: usize = 13;
const DRIVETRAIN_LENGTH: usize = DRIVETRAIN_FRONT + DRIVETRAIN_REAR;
const OPTIONS_LENGTH: usize =
    2 + ALERTS_LENGTH + 1 + ZONE_LENGTH + WHEEL_LENGTH + rider::LENGTH + 1 + DRIVETRAIN_LENGTH;
const SETTINGS_LENGTH: usize = 19;
const RECORD_CAPACITY: usize = PROFILE_LENGTH + FIELD_CAPACITY + OPTIONS_LENGTH + SETTINGS_LENGTH;
// A full sensor list still fits what the shell stores.
const _: () = assert!(RECORD_CAPACITY <= firmware_shell::preferences::APP_CAPACITY);
/// Edits settle this long before a flash write, so a run of presses saves once.
const DEBOUNCE_MS: u64 = 2_000;
const AUTO_PAUSE: u8 = 1 << 0;
const SOUNDS: u8 = 1 << 1;
/// Zero in every record older builds wrote, so those read as off.
const AUDIO_NAV: u8 = 1 << 6;
/// The first of the bits that turn a ride page off, one each in
/// `RidePage::OPTIONAL`'s order. A record from before there were any has
/// them clear, so every page shows.
const PAGES_OFF_SHIFT: u32 = 2;
const PAGES_OFF: u8 = ((1 << RidePage::OPTIONAL.len()) - 1) << PAGES_OFF_SHIFT;
/// The shift coach's toasts are off. A record from before the coach has it
/// clear, so the coach speaks.
const SHIFT_COACH_OFF: u8 = 1 << 7;
// Every bit has one owner, so no flags byte is foreign.
const _: () = assert!(
    AUTO_PAUSE as u32
        + SOUNDS as u32
        + PAGES_OFF as u32
        + AUDIO_NAV as u32
        + SHIFT_COACH_OFF as u32
        == 0xff
);
/// The longest automatic lap a record may hold.
pub const AUTO_LAP_MAX_KM: u8 = 100;
const AUTO_LAP_AT_START: u8 = 255;
const AUTO_LAP_FIRST_UNUSED: u8 = AUTO_LAP_MAX_KM + 1;

/// The bike's chainring and cassette teeth, in gear order: front gear 1 is
/// the smallest chainring, rear gear 1 the largest sprocket, as the shifting
/// sensors number them. Zero is unset. Gear ratio needs both gears' teeth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drivetrain {
    front: [u8; DRIVETRAIN_FRONT],
    rear: [u8; DRIVETRAIN_REAR],
}

impl Drivetrain {
    pub const FRONT_TEETH: core::ops::RangeInclusive<u8> = 20..=60;
    pub const REAR_TEETH: core::ops::RangeInclusive<u8> = 10..=60;

    pub const fn new() -> Self {
        Self {
            front: [0; DRIVETRAIN_FRONT],
            rear: [0; DRIVETRAIN_REAR],
        }
    }

    pub fn front(&self) -> &[u8] {
        &self.front
    }

    pub fn rear(&self) -> &[u8] {
        &self.rear
    }

    /// Set the chainring teeth in gear order; false for a count or value out
    /// of range, leaving the old teeth in place.
    pub fn set_front(&mut self, teeth: &[u8]) -> bool {
        let Some(front) = Self::fill::<DRIVETRAIN_FRONT>(teeth, &Self::FRONT_TEETH) else {
            return false;
        };
        self.front = front;
        true
    }

    /// Set the cassette teeth in gear order; false for a count or value out
    /// of range, leaving the old teeth in place.
    pub fn set_rear(&mut self, teeth: &[u8]) -> bool {
        let Some(rear) = Self::fill::<DRIVETRAIN_REAR>(teeth, &Self::REAR_TEETH) else {
            return false;
        };
        self.rear = rear;
        true
    }

    fn fill<const N: usize>(
        teeth: &[u8],
        range: &core::ops::RangeInclusive<u8>,
    ) -> Option<[u8; N]> {
        if teeth.is_empty() || teeth.len() > N || !teeth.iter().all(|&t| range.contains(&t)) {
            return None;
        }
        let mut out = [0; N];
        out[..teeth.len()].copy_from_slice(teeth);
        Some(out)
    }

    /// The gear ratio in hundredths (front teeth / rear teeth * 100), once
    /// both gears' teeth are set.
    pub fn ratio_hundredths(&self, front: u8, rear: u8) -> Option<i32> {
        let front = *self.front.get(usize::from(front.checked_sub(1)?))?;
        let rear = *self.rear.get(usize::from(rear.checked_sub(1)?))?;
        if front == 0 || rear == 0 {
            return None;
        }
        let hundredths = (u32::from(front) * 100 + u32::from(rear) / 2) / u32::from(rear);
        Some(hundredths as i32)
    }

    pub(super) fn encode(self) -> [u8; DRIVETRAIN_LENGTH] {
        let mut bytes = [0; DRIVETRAIN_LENGTH];
        bytes[..DRIVETRAIN_FRONT].copy_from_slice(&self.front);
        bytes[DRIVETRAIN_FRONT..].copy_from_slice(&self.rear);
        bytes
    }

    pub(super) fn decode(bytes: &[u8; DRIVETRAIN_LENGTH]) -> Option<Self> {
        let front: [u8; DRIVETRAIN_FRONT] = bytes[..DRIVETRAIN_FRONT].try_into().ok()?;
        let rear: [u8; DRIVETRAIN_REAR] = bytes[DRIVETRAIN_FRONT..].try_into().ok()?;
        let valid = |teeth: &[u8], range: &core::ops::RangeInclusive<u8>| {
            teeth.iter().all(|&t| t == 0 || range.contains(&t))
        };
        (valid(&front, &Self::FRONT_TEETH) && valid(&rear, &Self::REAR_TEETH))
            .then_some(Self { front, rear })
    }
}

/// Ride alerts as stored: heart low and high (bpm), power low and high (W,
/// little-endian), cadence low (rpm), fuel reminder (minutes) and radar
/// (1 on), with 0 for off. The record carries them whole; the alerts
/// decode and check them. All off but the radar.
pub const ALERTS_DEFAULT: [u8; ALERTS_LENGTH] = [0, 0, 0, 0, 0, 0, 0, 0, 1];

/// The wheel circumference speed and distance are measured with, and who
/// chose it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wheel {
    /// The size in mm; none until the rider or the calibration sets one.
    pub mm: Option<u16>,
    /// The rider chose the size: the calibration leaves it alone.
    pub manual: bool,
}

impl Wheel {
    pub const fn new() -> Self {
        Self {
            mm: None,
            manual: false,
        }
    }

    /// The circumference in force: the one set, else the default.
    pub fn size_mm(self) -> u16 {
        self.mm.unwrap_or(DEFAULT_WHEEL_MM)
    }

    pub(super) fn encode(self) -> [u8; WHEEL_LENGTH] {
        let [low, high] = self.mm.unwrap_or(0).to_le_bytes();
        [low, high, u8::from(self.manual)]
    }

    pub(super) fn decode([low, high, manual]: [u8; WHEEL_LENGTH]) -> Option<Self> {
        let mm = match u16::from_le_bytes([low, high]) {
            0 => None,
            mm if PLAUSIBLE_MM.contains(&mm) => Some(mm),
            _ => return None,
        };
        let manual = match manual {
            0 => false,
            1 => true,
            _ => return None,
        };
        Some(Self { mm, manual })
    }
}

const fn auto_lap_byte(auto_lap: AutoLap) -> u8 {
    match auto_lap {
        AutoLap::Off => 0,
        AutoLap::Every(km) => km,
        AutoLap::AtStart => AUTO_LAP_AT_START,
    }
}

const fn auto_lap_from_byte(byte: u8) -> Option<AutoLap> {
    match byte {
        0 => Some(AutoLap::Off),
        1..=AUTO_LAP_MAX_KM => Some(AutoLap::Every(byte)),
        AUTO_LAP_AT_START => Some(AutoLap::AtStart),
        AUTO_LAP_FIRST_UNUSED..AUTO_LAP_AT_START => None,
    }
}

/// Which language the rider reads. Only English is rendered today; the
/// record holds where translations will branch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
}

impl Language {
    const fn byte(self) -> u8 {
        match self {
            Self::English => 0,
        }
    }

    const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::English),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Units {
    #[default]
    Metric,
    Imperial,
}

impl Units {
    const fn byte(self) -> u8 {
        match self {
            Self::Metric => 0,
            Self::Imperial => 1,
        }
    }

    const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Metric),
            1 => Some(Self::Imperial),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clock {
    #[default]
    TwelveHour,
    TwentyFourHour,
}

impl Clock {
    const fn byte(self) -> u8 {
        match self {
            Self::TwelveHour => 0,
            Self::TwentyFourHour => 1,
        }
    }

    const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::TwelveHour),
            1 => Some(Self::TwentyFourHour),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Temperature {
    #[default]
    Celsius,
    Fahrenheit,
}

impl Temperature {
    const fn byte(self) -> u8 {
        match self {
            Self::Celsius => 0,
            Self::Fahrenheit => 1,
        }
    }

    const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Celsius),
            1 => Some(Self::Fahrenheit),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientation {
    #[default]
    HeadingUp,
    NorthUp,
}

impl Orientation {
    const fn byte(self) -> u8 {
        match self {
            Self::HeadingUp => 0,
            Self::NorthUp => 1,
        }
    }

    const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::HeadingUp),
            1 => Some(Self::NorthUp),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CueStyle {
    #[default]
    Full,
    Minimal,
}

impl CueStyle {
    const fn byte(self) -> u8 {
        match self {
            Self::Full => 0,
            Self::Minimal => 1,
        }
    }

    const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Full),
            1 => Some(Self::Minimal),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModeColor {
    #[default]
    Blue,
    Green,
    Orange,
    Purple,
    Red,
}

impl ModeColor {
    const fn byte(self) -> u8 {
        match self {
            Self::Blue => 0,
            Self::Green => 1,
            Self::Orange => 2,
            Self::Purple => 3,
            Self::Red => 4,
        }
    }

    const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Blue),
            1 => Some(Self::Green),
            2 => Some(Self::Orange),
            3 => Some(Self::Purple),
            4 => Some(Self::Red),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Orange => "orange",
            Self::Purple => "purple",
            Self::Red => "red",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModeIcon {
    #[default]
    Road,
    Mountain,
    Trail,
    Indoor,
    Commute,
}

impl ModeIcon {
    const fn byte(self) -> u8 {
        match self {
            Self::Road => 0,
            Self::Mountain => 1,
            Self::Trail => 2,
            Self::Indoor => 3,
            Self::Commute => 4,
        }
    }

    const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Road),
            1 => Some(Self::Mountain),
            2 => Some(Self::Trail),
            3 => Some(Self::Indoor),
            4 => Some(Self::Commute),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Road => "road",
            Self::Mountain => "mountain",
            Self::Trail => "trail",
            Self::Indoor => "indoor",
            Self::Commute => "commute",
        }
    }
}

/// The map-water byte: bit 0 is the water, bits 1 to 4 the routing. The
/// record of a full sensor list fills the shell's area, so the routing has no bytes
/// of its own; its defaults are all zero, as every record before it reads.
const fn map_byte(water: bool, routing: Routing) -> u8 {
    let surface = match routing.surface {
        Surface::Paved => 0,
        Surface::Gravel => 1,
        Surface::Any => 2,
    };
    let any_traffic = matches!(routing.traffic, Traffic::Any);
    water as u8 | surface << 1 | (any_traffic as u8) << 3 | (routing.cycleways as u8) << 4
}

const fn map_from_byte(byte: u8) -> Option<(bool, Routing)> {
    if byte >> 5 != 0 {
        return None;
    }
    let routing = Routing {
        surface: match byte >> 1 & 0b11 {
            0 => Surface::Paved,
            1 => Surface::Gravel,
            2 => Surface::Any,
            _ => return None,
        },
        traffic: match byte & 1 << 3 {
            0 => Traffic::Quiet,
            _ => Traffic::Any,
        },
        cycleways: byte & 1 << 4 != 0,
    };
    Some((byte & 1 != 0, routing))
}

/// The companion app's settings: what the rider picks on the phone and the
/// bike stores and reports. The existing ride options (theme, display mode,
/// wheel, rider and alerts) stay in `Options`, where their editors are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub language: Language,
    pub units: Units,
    pub clock: Clock,
    pub temperature: Temperature,
    pub orientation: Orientation,
    pub cues: CueStyle,
    /// The map paints water; false leaves water as background.
    pub water: bool,
    /// Drivetrain gear counts used when a shifting sensor has not reported
    /// its own.
    pub chainrings: u8,
    pub sprockets: u8,
    /// The active app-side riding mode, kept so the bike remembers the choice.
    pub mode_name: [u8; 8],
    pub mode_color: ModeColor,
    pub mode_icon: ModeIcon,
    /// Which roads a planned route prefers.
    pub routing: Routing,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self::new()
    }
}

impl AppSettings {
    pub const fn new() -> Self {
        Self {
            language: Language::English,
            units: Units::Metric,
            clock: Clock::TwelveHour,
            temperature: Temperature::Celsius,
            orientation: Orientation::HeadingUp,
            cues: CueStyle::Full,
            water: true,
            chainrings: 2,
            sprockets: 12,
            mode_name: [0; 8],
            mode_color: ModeColor::Blue,
            mode_icon: ModeIcon::Road,
            routing: Routing {
                surface: Surface::Paved,
                traffic: Traffic::Quiet,
                cycleways: false,
            },
        }
    }

    pub fn mode_name(&self) -> &str {
        let len = self
            .mode_name
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(self.mode_name.len());
        core::str::from_utf8(&self.mode_name[..len]).unwrap_or("")
    }

    pub fn set_mode_name(&mut self, name: &str) -> bool {
        let bytes = name.as_bytes();
        if bytes.len() > self.mode_name.len() || bytes.contains(&0) {
            return false;
        }
        self.mode_name = [0; 8];
        self.mode_name[..bytes.len()].copy_from_slice(bytes);
        true
    }

    fn encode(self) -> [u8; SETTINGS_LENGTH] {
        let mut out = [0; SETTINGS_LENGTH];
        out[..9].copy_from_slice(&[
            self.language.byte(),
            self.units.byte(),
            self.clock.byte(),
            self.temperature.byte(),
            self.orientation.byte(),
            self.cues.byte(),
            map_byte(self.water, self.routing),
            self.chainrings,
            self.sprockets,
        ]);
        out[9..17].copy_from_slice(&self.mode_name);
        out[17] = self.mode_color.byte();
        out[18] = self.mode_icon.byte();
        out
    }

    fn decode(bytes: &[u8; SETTINGS_LENGTH]) -> Option<Self> {
        let [
            language,
            units,
            clock,
            temperature,
            orientation,
            cues,
            map,
            chainrings,
            sprockets,
        ] = bytes[..9].try_into().ok()?;
        if !(1..=3).contains(&chainrings) || !(1..=13).contains(&sprockets) {
            return None;
        }
        let mut mode_name = [0; 8];
        mode_name.copy_from_slice(&bytes[9..17]);
        let mode_name_len = mode_name.iter().position(|byte| *byte == 0).unwrap_or(8);
        if mode_name[mode_name_len..].iter().any(|byte| *byte != 0)
            || core::str::from_utf8(&mode_name[..mode_name_len]).is_err()
        {
            return None;
        }
        let (water, routing) = map_from_byte(map)?;
        Some(Self {
            language: Language::from_byte(language)?,
            units: Units::from_byte(units)?,
            clock: Clock::from_byte(clock)?,
            temperature: Temperature::from_byte(temperature)?,
            orientation: Orientation::from_byte(orientation)?,
            cues: CueStyle::from_byte(cues)?,
            water,
            chainrings,
            sprockets,
            mode_name,
            mode_color: ModeColor::from_byte(bytes[17])?,
            mode_icon: ModeIcon::from_byte(bytes[18])?,
            routing,
        })
    }
}

/// Ride, display and sound choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Pause and resume the ride from wheel speed.
    pub auto_pause: bool,
    /// Ride cues and battery warnings sound; safety alerts always do.
    pub sounds: bool,
    /// The shift coach says when to shift, as a toast on the ride pages.
    pub shift_coach: bool,
    /// Navigate by ear: while a ride follows a course the screen rests
    /// dark, and its turns sound with `sounds` off too.
    pub audio_nav: bool,
    pub auto_lap: AutoLap,
    pub looks: Looks,
    pub zone: Zone,
    pub wheel: Wheel,
    /// Weight, age and sex, for heart-rate calories and W/kg.
    pub rider: Rider,
    /// Ride alert settings, carried for `ride::alerts`.
    pub alerts: [u8; ALERTS_LENGTH],
    pub mode: DisplayMode,
    /// Speed, heart rate, power and radar in a strip on every ride page.
    pub strip: bool,
    pub controls: Controls,
    pub drivetrain: Drivetrain,
    pub pages_off: PagesOff,
}

/// The ride pages the rider turned off, in `RidePage::bit`s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PagesOff(u16);

impl PagesOff {
    pub const NONE: Self = Self(0);

    pub const fn contains(self, page: RidePage) -> bool {
        self.0 & page.bit() != 0
    }

    /// Turn `page` on or off; the main and the workout page stay on.
    pub fn set(&mut self, page: RidePage, off: bool) {
        if !RidePage::OPTIONAL.contains(&page) {
            return;
        }
        self.0 = self.0 & !page.bit() | if off { page.bit() } else { 0 };
    }

    fn flags(self) -> u8 {
        (RidePage::OPTIONAL.iter().enumerate())
            .filter(|(_, page)| self.contains(**page))
            .fold(0, |bits, (at, _)| bits | 1 << at)
            << PAGES_OFF_SHIFT
    }

    fn from_flags(flags: u8) -> Self {
        let mut off = Self::NONE;
        for (at, page) in RidePage::OPTIONAL.into_iter().enumerate() {
            off.set(page, flags >> PAGES_OFF_SHIFT & 1 << at != 0);
        }
        off
    }
}

impl Default for Options {
    fn default() -> Self {
        Self::new()
    }
}

impl Options {
    pub const fn new() -> Self {
        Self {
            auto_pause: true,
            sounds: true,
            shift_coach: true,
            audio_nav: false,
            auto_lap: AutoLap::Every(5),
            looks: Looks::new(),
            zone: Zone::Berlin,
            wheel: Wheel::new(),
            rider: Rider::new(),
            alerts: ALERTS_DEFAULT,
            mode: DisplayMode::new(),
            strip: false,
            controls: Controls {
                large: false,
                dwell: false,
                buttons_only: false,
            },
            drivetrain: Drivetrain::new(),
            pages_off: PagesOff::NONE,
        }
    }

    fn encode(self) -> [u8; OPTIONS_LENGTH] {
        let mut flags = self.pages_off.flags();
        if self.auto_pause {
            flags |= AUTO_PAUSE;
        }
        if self.sounds {
            flags |= SOUNDS;
        }
        if !self.shift_coach {
            flags |= SHIFT_COACH_OFF;
        }
        if self.audio_nav {
            flags |= AUDIO_NAV;
        }
        let mut bytes = [0; OPTIONS_LENGTH];
        let mut at = 0;
        for field in [
            &[flags, auto_lap_byte(self.auto_lap)][..],
            &self.alerts,
            &[self.looks.byte()],
            &self.zone.encode(),
            &self.wheel.encode(),
            &self.rider.encode(),
            &self.drivetrain.encode(),
            &[looks::mode_byte(self.mode, self.strip, self.controls)],
        ] {
            bytes[at..at + field.len()].copy_from_slice(field);
            at += field.len();
        }
        bytes
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let bytes: &[u8; OPTIONS_LENGTH] = bytes.try_into().ok()?;
        let (&[flags, auto_lap], rest) = bytes.split_first_chunk()?;
        let (&alerts, rest) = rest.split_first_chunk::<ALERTS_LENGTH>()?;
        let (&theme, rest) = rest.split_first()?;
        let (&zone, rest) = rest.split_first_chunk()?;
        let (&wheel, rest) = rest.split_first_chunk()?;
        let (&rider, rest) = rest.split_first_chunk()?;
        let (drivetrain, rest) = rest.split_first_chunk::<DRIVETRAIN_LENGTH>()?;
        let (&mode, rest) = rest.split_first()?;
        if !rest.is_empty() {
            return None;
        }
        let (mode, strip, controls) = looks::from_mode_byte(mode)?;
        Some(Self {
            auto_pause: flags & AUTO_PAUSE != 0,
            sounds: flags & SOUNDS != 0,
            shift_coach: flags & SHIFT_COACH_OFF == 0,
            audio_nav: flags & AUDIO_NAV != 0,
            auto_lap: auto_lap_from_byte(auto_lap)?,
            looks: Looks::from_byte(theme)?,
            zone: Zone::decode(zone)?,
            wheel: Wheel::decode(wheel)?,
            rider: Rider::decode(rider)?,
            alerts,
            mode,
            strip,
            controls,
            drivetrain: Drivetrain::decode(drivetrain)?,
            pages_off: PagesOff::from_flags(flags),
        })
    }
}

/// Everything the record holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub profile: TrainingProfile,
    pub sensors: Saved,
    pub options: Options,
    pub app: AppSettings,
}

/// What the stored record held when Tornante read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    Missing,
    /// Exactly what this firmware would write.
    Current,
    /// An older version, replaced by the defaults.
    Outdated,
    /// Anything else: a newer version, or damaged. Kept, never overwritten
    /// unasked.
    Foreign,
}

impl Stored {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Current => "current",
            Self::Outdated => "outdated",
            Self::Foreign => "foreign",
        }
    }
}

/// Whether the profile in force is the one stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Persistence {
    Saved,
    Pending,
    Failed,
    /// Unreadable stored data is kept; edits apply until power-off only.
    Locked,
}

impl Persistence {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Saved => "saved",
            Self::Pending => "pending",
            Self::Failed => "failed",
            Self::Locked => "locked",
        }
    }
}

pub fn encode(record: &Record) -> heapless::Vec<u8, RECORD_CAPACITY> {
    let [ftp_low, ftp_high] = record.profile.ftp_watts.to_le_bytes();
    let [lthr_low, lthr_high] = record.profile.lthr_bpm.to_le_bytes();
    let mut bytes = heapless::Vec::new();
    // Cannot fail: the capacity covers the profile, every sensor slot and
    // the options.
    let _ = bytes.extend_from_slice(&[VERSION, ftp_low, ftp_high, lthr_low, lthr_high]);
    let _ = bytes.extend_from_slice(&record.sensors.encode());
    let _ = bytes.extend_from_slice(&record.options.encode());
    let _ = bytes.extend_from_slice(&record.app.encode());
    bytes
}

pub fn decode(bytes: &[u8]) -> (Record, Stored) {
    if bytes.is_empty() {
        return (Record::default(), Stored::Missing);
    }
    match decode_current(bytes) {
        Some(record) if encode(&record)[..] == *bytes => (record, Stored::Current),
        _ if bytes[0] < VERSION => (Record::default(), Stored::Outdated),
        _ => (Record::default(), Stored::Foreign),
    }
}

fn decode_current(bytes: &[u8]) -> Option<Record> {
    let [VERSION, ftp_low, ftp_high, lthr_low, lthr_high, rest @ ..] = bytes else {
        return None;
    };
    let profile = TrainingProfile::new(
        u16::from_le_bytes([*ftp_low, *ftp_high]),
        u16::from_le_bytes([*lthr_low, *lthr_high]),
    )?;
    let (sensors, rest) = Saved::decode(rest).ok()?;
    let (options, app) = rest.split_at_checked(OPTIONS_LENGTH)?;
    let app: &[u8; SETTINGS_LENGTH] = app.try_into().ok()?;
    let app = AppSettings::decode(app)?;
    let options = Options::decode(options)?;
    Some(Record {
        profile,
        sensors,
        options,
        app,
    })
}

/// The shell's backlight choices. The shell owns and stores them; Tornante only
/// asks it to change them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayChoice {
    pub brightness: u8,
    /// Seconds without input before the backlight dims; 0 never dims.
    pub dim_secs: u16,
}

impl DisplayChoice {
    pub const fn new() -> Self {
        Self {
            brightness: firmware_shell::preferences::DEFAULT_BRIGHTNESS,
            dim_secs: firmware_shell::preferences::DEFAULT_DIM_TIMEOUT_SECS,
        }
    }
}

/// A backlight edit waiting for the shell to apply and store it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DisplayEdit {
    changed_at: u64,
    applied: bool,
    /// The shell refused to store it; it retries.
    failed: bool,
}

/// The profile in force and how it relates to the stored record.
pub(super) struct Preferences {
    pub(super) profile: TrainingProfile,
    /// Saved ANT sensors as last selected, in tile order.
    pub(super) sensors: Saved,
    pub(super) options: Options,
    /// Phone-synced app and navigation settings.
    pub(super) app: AppSettings,
    /// The shell's backlight choices, as last seen or edited.
    pub(super) display: DisplayChoice,
    display_edit: Option<DisplayEdit>,
    pub(super) stored: Stored,
    changed_at: Option<u64>,
    retry_at: u64,
    failed: bool,
    /// Counts edits this boot, so a warning about one edit is not taken for
    /// a later one.
    edit: u32,
}

state!(Preferences {
    profile,
    sensors,
    options,
    app,
    display,
    display_edit,
    stored,
    changed_at,
    retry_at,
    failed,
    edit,
});

impl Default for Preferences {
    fn default() -> Self {
        Self::new()
    }
}

impl Preferences {
    pub(super) const fn new() -> Self {
        Self {
            profile: TrainingProfile::DEFAULT,
            sensors: Saved::new(),
            options: Options::new(),
            app: AppSettings::new(),
            display: DisplayChoice::new(),
            display_edit: None,
            stored: Stored::Missing,
            changed_at: None,
            retry_at: 0,
            failed: false,
            edit: 0,
        }
    }

    fn load(bytes: &[u8], settings: Source) -> Self {
        let (record, stored) = decode(bytes);
        let stored = if settings == Source::Foreign {
            Stored::Foreign
        } else {
            stored
        };
        Self {
            profile: record.profile,
            sensors: record.sensors,
            options: record.options,
            app: record.app,
            stored,
            changed_at: (stored == Stored::Outdated).then_some(0),
            ..Self::default()
        }
    }

    /// A save that the flash refused, as `save_preferences` records it.
    #[cfg(test)]
    pub(super) fn save_failed(&mut self, now: u64) {
        self.failed = true;
        self.retry_at = now.saturating_add(RETRY_MS);
    }

    /// Unreadable stored data is kept, so edits do not persist.
    pub(super) fn locked(&self) -> bool {
        self.stored == Stored::Foreign
    }

    pub(super) fn persistence(&self) -> Persistence {
        let display = self.display_edit;
        if self.locked() {
            Persistence::Locked
        } else if self.failed || display.is_some_and(|edit| edit.failed) {
            Persistence::Failed
        } else if self.changed_at.is_some() || display.is_some() {
            Persistence::Pending
        } else {
            Persistence::Saved
        }
    }

    /// Use `profile` from now on and save it once edits settle.
    pub(super) fn set(&mut self, profile: TrainingProfile, now: u64) {
        if profile == self.profile && self.changed_at.is_none() {
            return;
        }
        self.profile = profile;
        if !self.locked() {
            self.changed_at = Some(now);
            self.edit = self.edit.wrapping_add(1);
        }
    }

    /// Use these options from now on and save them once edits settle.
    pub(super) fn set_options(&mut self, options: Options, now: u64) {
        if options == self.options && self.changed_at.is_none() {
            return;
        }
        self.options = options;
        if !self.locked() {
            self.changed_at = Some(now);
            self.edit = self.edit.wrapping_add(1);
        }
    }

    /// Use these app settings from now on and save them once edits settle.
    pub(super) fn set_app(&mut self, app: AppSettings, now: u64) {
        if app == self.app && self.changed_at.is_none() {
            return;
        }
        self.app = app;
        if !self.locked() {
            self.changed_at = Some(now);
            self.edit = self.edit.wrapping_add(1);
        }
    }

    /// The record as it would be saved now.
    pub(super) fn record(&self) -> Record {
        Record {
            profile: self.profile,
            sensors: self.sensors,
            options: self.options,
            app: self.app,
        }
    }

    /// Use these saved sensors from now on. A deliberate selection change is
    /// saved without waiting for edits to settle.
    pub(super) fn set_sensors(&mut self, sensors: Saved, now: u64) {
        if sensors == self.sensors {
            return;
        }
        self.sensors = sensors;
        if !self.locked() {
            self.changed_at = Some(now.saturating_sub(DEBOUNCE_MS));
            self.edit = self.edit.wrapping_add(1);
        }
    }

    /// The edit waiting for its write, if any.
    pub(super) fn unsaved_edit(&self) -> Option<u32> {
        (self.pending() || self.display_edit.is_some()).then_some(self.edit)
    }

    /// An edit is waiting for its write.
    fn pending(&self) -> bool {
        self.changed_at.is_some() && !self.locked()
    }

    fn due(&self, now: u64) -> bool {
        self.changed_at
            .is_some_and(|at| now >= at.saturating_add(DEBOUNCE_MS) && now >= self.retry_at)
    }
}

impl Runtime {
    /// Adopt the preferences and the phone's bond the shell loaded at
    /// startup, before the first pass hands the bond to the phone's
    /// transport.
    pub fn load_preferences(&mut self, settings: &Settings, source: Source) {
        self.preferences = Preferences::load(settings.app.bytes(), source);
        self.phone.bonding.follow(settings.bond, source);
        self.settle_wheel(0);
    }

    /// Use these options from now on; they are saved once edits settle.
    pub(super) fn set_options(&mut self, options: Options, now: u64) {
        self.preferences.set_options(options, now);
    }

    /// The companion app's settings, from the preferences record.
    pub fn app_settings(&self) -> AppSettings {
        self.preferences.app
    }

    /// Use these app settings from now on; they are saved once edits settle.
    pub fn set_app_settings(&mut self, app: AppSettings, now: u64) {
        self.preferences.set_app(app, now);
    }

    /// Ask the shell for these backlight choices: they apply at once and
    /// are stored once edits settle.
    pub(super) fn set_display(&mut self, display: DisplayChoice, now: u64) {
        let preferences = &mut self.preferences;
        preferences.display = display;
        preferences.display_edit = Some(DisplayEdit {
            changed_at: now,
            applied: false,
            failed: false,
        });
        preferences.edit = preferences.edit.wrapping_add(1);
    }

    /// Write settled preference edits through the shell. Call once per loop;
    /// it does flash work only when an edit is due.
    pub fn save_preferences<D: Display, I: InputSource, P: Power, B: OwnedFlash>(
        &mut self,
        system: &mut Shell<D, I, P, B>,
        now: u64,
    ) {
        if self.preferences.due(now) {
            self.write_preferences(system, now);
        }
        self.save_display(system, now, false);
        self.save_bond(system);
    }

    /// Apply a backlight edit, and store it once settled or when `flush`.
    /// Without an edit, follow the shell's own choices (the terminal can
    /// change them). Returns whether nothing is left unsaved.
    fn save_display<D: Display, I: InputSource, P: Power, B: OwnedFlash>(
        &mut self,
        system: &mut Shell<D, I, P, B>,
        now: u64,
        flush: bool,
    ) -> bool {
        let preferences = &mut self.preferences;
        let Some(edit) = &mut preferences.display_edit else {
            preferences.display = DisplayChoice {
                brightness: system.settings.brightness,
                dim_secs: system.settings.dim_timeout_secs,
            };
            return true;
        };
        if !edit.applied {
            edit.applied = true;
            let wanted = preferences.display;
            if let Some(settings) =
                system
                    .settings
                    .with_brightness(wanted.brightness)
                    .and_then(|settings| {
                        settings.with_idle_preferences(wanted.dim_secs, settings.dim_brightness)
                    })
            {
                system.settings = settings;
            }
        }
        if !flush && now < edit.changed_at.saturating_add(DEBOUNCE_MS) {
            return false;
        }
        let saved = system.save();
        if saved {
            preferences.display_edit = None;
        } else {
            edit.failed = true;
            edit.changed_at = now.saturating_add(RETRY_MS - DEBOUNCE_MS);
        }
        self.display.redraw();
        saved
    }

    /// Write a pending edit now, without waiting for it to settle, as before
    /// turning off. Returns whether nothing is left unsaved.
    pub(super) fn flush_preferences<D: Display, I: InputSource, P: Power, B: OwnedFlash>(
        &mut self,
        system: &mut Shell<D, I, P, B>,
        now: u64,
    ) -> bool {
        let display = self.save_display(system, now, true);
        (!self.preferences.pending() || self.write_preferences(system, now)) && display
    }

    fn write_preferences<D: Display, I: InputSource, P: Power, B: OwnedFlash>(
        &mut self,
        system: &mut Shell<D, I, P, B>,
        now: u64,
    ) -> bool {
        let preferences = &mut self.preferences;
        // The record always fits the application area.
        let Some(app) = AppPreferences::new(&encode(&preferences.record())) else {
            return false;
        };
        let saved = system.save_app_preferences(app);
        if saved {
            preferences.changed_at = None;
            preferences.failed = false;
            preferences.stored = Stored::Current;
        } else {
            preferences.failed = true;
            preferences.retry_at = now.saturating_add(RETRY_MS);
        }
        self.display.redraw();
        saved
    }

    /// The training profile zones use.
    pub fn training_profile(&self) -> TrainingProfile {
        self.preferences.profile
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::looks::{PALETTES, Theme};

    fn sensor(device_type: u8, device_number: u16) -> device_api::ant::Identity {
        device_api::ant::Identity {
            device_type,
            device_number,
            transmission_type: 1,
        }
    }

    fn record(profile: TrainingProfile, sensors: Saved, options: Options) -> Record {
        Record {
            profile,
            sensors,
            options,
            app: AppSettings::default(),
        }
    }

    #[test]
    fn the_layout_is_pinned() {
        let profile = TrainingProfile::new(0x0102, 170).unwrap();
        let none = Saved::default();
        let defaults = record(profile, none, Options::default());
        assert_eq!(
            encode(&defaults).as_slice(),
            [
                21, 2, 1, 170, 0, 0, 0b11, 5, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0,
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 12, 0,
                0, 0, 0, 0, 0, 0, 0, 0, 0,
            ]
        );
        assert_eq!(decode(&encode(&defaults)), (defaults, Stored::Current));
        let mut sensors = Saved::default();
        sensors.add(sensor(120, 0x1234));
        sensors.add(device_api::ant::Identity {
            device_type: 40,
            device_number: 7,
            transmission_type: 5,
        });
        let options = Options {
            auto_pause: false,
            sounds: true,
            shift_coach: false,
            audio_nav: true,
            pages_off: PagesOff(RidePage::Lap.bit() | RidePage::Map.bit()),
            auto_lap: AutoLap::Every(10),
            looks: Looks {
                theme: Theme::Day,
                ..Looks::new()
            },
            zone: Zone::utc(-3),
            wheel: Wheel {
                mm: Some(2105),
                manual: true,
            },
            rider: Rider::decode([72, 41, 2]).unwrap(),
            alerts: [50, 180, 100, 0, 0x2c, 1, 70, 30, 0],
            mode: DisplayMode::from_byte(1).unwrap(),
            strip: true,
            controls: Controls {
                large: true,
                dwell: false,
                buttons_only: false,
            },
            drivetrain: Drivetrain::new(),
        };
        let chosen = record(profile, sensors, options);
        let bytes = encode(&chosen);
        assert_eq!(
            bytes.as_slice(),
            [
                21,
                2,
                1,
                170,
                0,
                2,
                120,
                0x34,
                0x12,
                1,
                1,
                40,
                7,
                0,
                5,
                0,
                0b1111_0010,
                10,
                50,
                180,
                100,
                0,
                0x2c,
                1,
                70,
                30,
                0,
                1,
                1,
                0xf4,
                0x39,
                0x08,
                1,
                72,
                41,
                2,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0b111,
                0,
                0,
                0,
                0,
                0,
                0,
                1,
                2,
                12,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ]
        );
        assert_eq!(decode(&bytes), (chosen, Stored::Current));
        // Ten sensors fit the shell application area.
        let mut full = Saved::default();
        for kind in 1..=10 {
            full.add(sensor(kind, u16::from(kind)));
        }
        let full = record(profile, full, options);
        let bytes = encode(&full);
        assert_eq!(bytes.len(), 112);
        assert!(AppPreferences::new(&bytes).is_some());
        assert_eq!(decode(&bytes), (full, Stored::Current));
    }

    #[test]
    fn the_companion_settings_round_trip_and_unknown_bytes_are_damage() {
        let mut chosen = Record {
            app: AppSettings {
                language: Language::English,
                units: Units::Imperial,
                clock: Clock::TwentyFourHour,
                temperature: Temperature::Fahrenheit,
                orientation: Orientation::NorthUp,
                cues: CueStyle::Minimal,
                water: false,
                chainrings: 3,
                sprockets: 11,
                mode_name: [0; 8],
                mode_color: ModeColor::Orange,
                mode_icon: ModeIcon::Trail,
                routing: Routing {
                    surface: Surface::Gravel,
                    traffic: Traffic::Any,
                    cycleways: true,
                },
            },
            ..Default::default()
        };
        chosen.app.set_mode_name("Gravel");
        let bytes = encode(&chosen);
        assert_eq!(decode(&bytes), (chosen, Stored::Current));
        let at = bytes.len() - SETTINGS_LENGTH;
        for (offset, bad) in [
            (0, 1),
            (1, 2),
            (2, 2),
            (3, 2),
            (4, 2),
            (5, 2),
            (6, 0b110),
            (6, 1 << 5),
            (7, 0),
            (7, 4),
            (8, 0),
            (8, 14),
        ] {
            let mut damaged = bytes.to_vec();
            damaged[at + offset] = bad;
            assert_eq!(
                decode(&damaged),
                (Record::default(), Stored::Foreign),
                "byte {offset} = {bad}"
            );
        }
    }

    #[test]
    fn a_stored_mode_round_trips_and_an_unknown_row_is_damage() {
        let mut chosen = Record::default();
        chosen.options.mode = DisplayMode::from_byte(1).unwrap();
        let bytes = encode(&chosen);
        let mode_at = bytes.len() - SETTINGS_LENGTH - 1;
        assert_eq!(bytes[mode_at], 1);
        assert_eq!(decode(&bytes), (chosen, Stored::Current));
        for row in [32, 64, 255] {
            let mut damaged = bytes.to_vec();
            damaged[mode_at] = row;
            assert_eq!(
                decode(&damaged),
                (Record::default(), Stored::Foreign),
                "{row}"
            );
        }
    }

    /// The rider's body is stored whole and a damaged one is never trusted.
    #[test]
    fn a_stored_body_round_trips_and_a_damaged_one_is_refused() {
        let mut chosen = Record::default();
        chosen.options.rider = Rider::decode([72, 41, 2]).unwrap();
        let bytes = encode(&chosen);
        let at = bytes.len() - SETTINGS_LENGTH - 20;
        assert_eq!(bytes[at..at + 3], [72, 41, 2]);
        assert_eq!(decode(&bytes), (chosen, Stored::Current));
        for tail in [
            [29, 41, 2],
            [201, 41, 2],
            [72, 9, 2],
            [72, 100, 2],
            [72, 41, 3],
        ] {
            let mut damaged = bytes.to_vec();
            damaged[at..at + 3].copy_from_slice(&tail);
            assert_eq!(
                decode(&damaged),
                (Record::default(), Stored::Foreign),
                "{tail:?}"
            );
        }
    }

    #[test]
    fn a_learned_wheel_is_stored_and_a_damaged_one_is_not_trusted() {
        let mut learned = Record::default();
        learned.options.wheel = Wheel {
            mm: Some(2200),
            manual: false,
        };
        let bytes = encode(&learned);
        let wheel_at = bytes.len() - SETTINGS_LENGTH - 23;
        assert_eq!(&bytes[wheel_at..wheel_at + 3], [0x98, 0x08, 0]);
        assert_eq!(decode(&bytes), (learned, Stored::Current));
        assert_eq!(learned.options.wheel.size_mm(), 2200);
        for tail in [
            [0xdb, 0x05, 0],
            [0x61, 0x09, 0],
            [1, 0, 0],
            [0, 0, 2],
            [0x98, 0x08, 255],
        ] {
            let mut damaged = bytes.to_vec();
            damaged[wheel_at..wheel_at + 3].copy_from_slice(&tail);
            assert_eq!(
                decode(&damaged),
                (Record::default(), Stored::Foreign),
                "{tail:?}"
            );
        }
        for mm in [1500u16, 2400] {
            let mut edge = bytes.to_vec();
            let at = wheel_at;
            edge[at..at + 2].copy_from_slice(&mm.to_le_bytes());
            assert_eq!(decode(&edge).0.options.wheel.mm, Some(mm));
        }
    }

    #[test]
    fn the_auto_lap_choice_round_trips_and_an_unused_byte_is_damage() {
        for auto_lap in [
            AutoLap::Off,
            AutoLap::Every(1),
            AutoLap::Every(AUTO_LAP_MAX_KM),
            AutoLap::AtStart,
        ] {
            let options = Options {
                auto_lap,
                ..Options::default()
            };
            assert_eq!(Options::decode(&options.encode()), Some(options));
        }
        let at_start = Options {
            auto_lap: AutoLap::AtStart,
            ..Options::default()
        };
        assert_eq!(at_start.encode()[1], 255);
        for byte in AUTO_LAP_MAX_KM + 1..255 {
            assert_eq!(auto_lap_from_byte(byte), None, "{byte}");
        }
        let record = Record {
            options: at_start,
            ..Record::default()
        };
        assert_eq!(decode(&encode(&record)), (record, Stored::Current));
    }

    #[test]
    fn gearing_stores_teeth_and_gives_the_ratio() {
        let mut drivetrain = Drivetrain::new();
        assert_eq!(drivetrain.ratio_hundredths(2, 1), None);
        assert!(drivetrain.set_front(&[34, 50]));
        assert!(drivetrain.set_rear(&[34, 30, 12]));
        assert_eq!(drivetrain.front(), &[34, 50, 0]);
        assert_eq!(drivetrain.rear()[..4], [34, 30, 12, 0]);
        assert_eq!(drivetrain.ratio_hundredths(2, 1), Some(147));
        assert_eq!(drivetrain.ratio_hundredths(2, 3), Some(417));
        assert_eq!(drivetrain.ratio_hundredths(3, 1), None, "unset chainring");
        assert_eq!(drivetrain.ratio_hundredths(2, 4), None, "unset sprocket");
        assert_eq!(
            drivetrain.ratio_hundredths(0, 1),
            None,
            "gears count from 1"
        );
        assert!(!drivetrain.set_front(&[]));
        assert!(!drivetrain.set_front(&[19]));
        assert!(!drivetrain.set_front(&[50, 34, 24, 22]));
        assert!(!drivetrain.set_rear(&[34, 9]));
        assert_eq!(
            drivetrain.front(),
            &[34, 50, 0],
            "a refused edit keeps the teeth"
        );

        let encoded = drivetrain.encode();
        assert_eq!(Drivetrain::decode(&encoded), Some(drivetrain));
        let mut damaged = encoded;
        damaged[0] = 19;
        assert_eq!(Drivetrain::decode(&damaged), None);
        let mut damaged = encoded;
        damaged[DRIVETRAIN_FRONT] = 9;
        assert_eq!(Drivetrain::decode(&damaged), None);
    }

    #[test]
    fn missing_unknown_and_damaged_records_use_defaults() {
        let defaults = Record::default();
        assert_eq!(decode(&[]), (defaults, Stored::Missing));
        let current = encode(&defaults);
        for (version, stored) in [
            (0, Stored::Outdated),
            (VERSION - 1, Stored::Outdated),
            (VERSION + 1, Stored::Foreign),
            (0xff, Stored::Foreign),
        ] {
            let mut other = current.to_vec();
            other[0] = version;
            assert_eq!(decode(&other), (defaults, stored), "{version}");
        }
        assert_eq!(decode(&[0xff]), (defaults, Stored::Foreign));
        for damaged in [
            &[VERSION][..],
            &[VERSION, 250, 0, 170],
            &[VERSION, 250, 0, 170, 0],
            &[VERSION, 250, 0, 170, 0, 0],
            // A sensor count that runs past the record.
            &[VERSION, 250, 0, 170, 0, 2, 120, 1, 0, 1],
        ] {
            assert_eq!(decode(damaged), (defaults, Stored::Foreign), "{damaged:?}");
        }
        for older in [&[0, 250, 0, 170, 0][..], &[VERSION - 1, 250, 0, 170, 0, 0]] {
            assert_eq!(decode(older), (defaults, Stored::Outdated), "{older:?}");
        }
        assert_eq!(Options::default().encode()[0], AUTO_PAUSE | SOUNDS);
        const AUTO_LAP: usize = 1;
        const THEME: usize = 2 + ALERTS_LENGTH;
        const ZONE: usize = THEME + 1;
        const WHEEL: usize = ZONE + ZONE_LENGTH;
        const WHEEL_MANUAL: usize = WHEEL + 2;
        const RIDER: usize = WHEEL + WHEEL_LENGTH;
        const MODE: usize = OPTIONS_LENGTH - 1;
        const FTP: [u8; 2] = [250, 0];
        let good = Options::default().encode();
        let with = |at: usize, value: u8| {
            let mut options = good;
            options[at] = value;
            options.to_vec()
        };
        for (case, profile, options) in [
            ("one byte short", FTP, good[..OPTIONS_LENGTH - 1].to_vec()),
            ("one byte long", FTP, [&good[..], &[0]].concat()),
            ("lap too long", FTP, with(AUTO_LAP, AUTO_LAP_FIRST_UNUSED)),
            ("unknown theme", FTP, with(THEME, 5)),
            ("unknown palette", FTP, with(THEME, 3 << 4)),
            ("unknown zone", FTP, with(ZONE, 2)),
            ("implausible wheel", FTP, with(WHEEL, 0xdb)),
            ("unknown wheel source", FTP, with(WHEEL_MANUAL, 2)),
            ("rider weight out of range", FTP, with(RIDER, 29)),
            ("rider age out of range", FTP, with(RIDER + 1, 100)),
            ("unknown display mode", FTP, with(MODE, 1 << 5)),
            ("impossible FTP", [0, 0], good.to_vec()),
        ] {
            let damaged = [&[VERSION, profile[0], profile[1], 170, 0, 0][..], &options].concat();
            assert_eq!(decode(&damaged), (defaults, Stored::Foreign), "{case}");
        }
    }

    #[test]
    fn sensor_changes_save_at_once_and_locked_records_keep_them_in_memory() {
        let mut sensors = Saved::default();
        sensors.add(sensor(120, 1));
        let mut preferences = Preferences::load(&encode(&Record::default()), Source::Current);
        assert_eq!(preferences.stored, Stored::Current);
        preferences.set_sensors(sensors, 10_000);
        assert!(preferences.due(10_000));
        let mut locked = Preferences::load(&[VERSION + 1, 9], Source::Current);
        locked.set_sensors(sensors, 10_000);
        assert_eq!(locked.sensors, sensors);
        assert!(!locked.due(60_000));
    }

    #[test]
    fn edits_settle_before_saving_and_a_foreign_record_is_never_replaced() {
        let mut preferences = Preferences::load(&[], Source::Missing);
        assert_eq!(preferences.persistence(), Persistence::Saved);
        let stronger = TrainingProfile::new(250, 185).unwrap();
        preferences.set(stronger, 1_000);
        assert_eq!(preferences.persistence(), Persistence::Pending);
        assert!(!preferences.due(2_999));
        assert!(preferences.due(3_000));

        let mut locked = Preferences::load(&[VERSION + 1, 9], Source::Current);
        assert_eq!(locked.stored, Stored::Foreign);
        assert_eq!(locked.persistence(), Persistence::Locked);
        locked.set(stronger, 1_000);
        assert_eq!(locked.profile, stronger, "edits still apply");
        assert!(!locked.due(60_000), "unreadable data is never replaced");
        let mut shell = Preferences::load(&[], Source::Foreign);
        assert_eq!(shell.persistence(), Persistence::Locked);
        let outdated = Preferences::load(&[VERSION - 1, 9], Source::Current);
        assert_eq!(outdated.persistence(), Persistence::Pending);
        assert!(outdated.due(DEBOUNCE_MS), "an older record is replaced");
        shell.set(stronger, 1_000);
        assert!(!shell.due(60_000), "nor are foreign settings around it");
    }

    #[test]
    fn option_edits_settle_like_profile_edits() {
        let mut preferences = Preferences::load(&encode(&Record::default()), Source::Current);
        let quiet = Options {
            sounds: false,
            ..preferences.options
        };
        preferences.set_options(quiet, 1_000);
        assert_eq!(preferences.options, quiet);
        assert!(!preferences.due(2_999));
        assert!(preferences.due(3_000));
        assert_eq!(
            decode(&encode(&preferences.record())).0.options,
            quiet,
            "saved with the profile"
        );
    }

    fn arbitrary_record(rng: &mut tornante_domain::testing::Rng) -> Record {
        let profile =
            TrainingProfile::new(rng.range(50, 600) as u16, rng.range(80, 220) as u16).unwrap();
        let mut sensors = Saved::default();
        for _ in 0..rng.below(12) {
            let any = rng.byte();
            let device_type = rng.pick(&[120, 11, 121, 122, 123, 17, 40, any]);
            sensors.add(device_api::ant::Identity {
                device_type,
                device_number: rng.range(1, 65_535) as u16,
                transmission_type: rng.range(1, 255) as u8,
            });
        }
        let options = Options {
            auto_pause: rng.one_in(2),
            sounds: rng.one_in(2),
            shift_coach: rng.one_in(2),
            audio_nav: rng.one_in(2),
            pages_off: PagesOff::from_flags(rng.byte()),
            auto_lap: match rng.below(4) {
                0 => AutoLap::Off,
                1 => AutoLap::AtStart,
                _ => AutoLap::Every(rng.range(1, u64::from(AUTO_LAP_MAX_KM)) as u8),
            },
            looks: Looks {
                theme: rng.pick(&Theme::ALL),
                contrast: rng.one_in(2),
                palette: rng.pick(&PALETTES),
                auto_brightness: rng.one_in(2),
                blends: rng.one_in(2),
            },
            strip: rng.one_in(2),
            controls: Controls {
                large: rng.one_in(2),
                dwell: rng.one_in(2),
                buttons_only: rng.one_in(2),
            },
            alerts: core::array::from_fn(|_| rng.byte()),
            wheel: Wheel {
                mm: rng.one_in(2).then(|| rng.range(1_500, 2_400) as u16),
                manual: rng.one_in(2),
            },
            mode: DisplayMode::from_byte(rng.below(2) as u8).unwrap(),
            drivetrain: Drivetrain::new(),
            rider: Rider::decode([
                rng.pick(&[0, 30, 72, 200]),
                rng.pick(&[0, 10, 41, 99]),
                rng.pick(&[0, 1, 2]),
            ])
            .unwrap(),
            zone: if rng.one_in(3) {
                rng.pick(&[Zone::Chile, Zone::Berlin])
            } else {
                Zone::Fixed(rng.range(0, 104) as i8 - 48)
            },
        };
        record(profile, sensors, options)
    }

    #[test]
    fn damaged_records_are_never_read_as_other_preferences() {
        for seed in 0..3_000 {
            let mut rng = tornante_domain::testing::Rng::new(seed);
            let saved = arbitrary_record(&mut rng);
            let encoded = encode(&saved);
            assert_eq!(decode(&encoded), (saved, Stored::Current), "seed {seed}");
            let payload = rng.mutate(encoded.to_vec());
            let (decoded, stored) = decode(&payload);
            match stored {
                // Every byte of a current record is meaningful, so a damaged
                // one reads only if it is exactly another valid record.
                Stored::Current => assert_eq!(encode(&decoded)[..], payload[..], "seed {seed}"),
                Stored::Outdated | Stored::Foreign => {
                    assert_eq!(decoded, Record::default(), "seed {seed}")
                }
                Stored::Missing => assert!(payload.is_empty(), "seed {seed}"),
            }
        }
    }
}
