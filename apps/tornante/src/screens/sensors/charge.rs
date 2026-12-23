//! What a battery report means on the sensor and battery pages: the charge,
//! its tone, the time left and the sentence under the battery graphic.
use super::slot::{Groupset, Selected};
use core::fmt::Write;
use tornante_domain::sensors::ant::{Battery, BatteryStatus};
use tornante_draw::chrome::{ATTENTION_BATTERY, LOW_BATTERY};
use tornante_draw::text::Text;
use tornante_draw::theme::Tone;

/// The charge a device or sensor reports, in the form its page shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Charge {
    Percent(u8),
    Level(BatteryStatus),
    Unknown,
}

impl Charge {
    /// The charge a sensor reports, preferring its groupset's percentage.
    pub const fn of_sensor(sensor: Selected, groupset: Option<Groupset>) -> Self {
        if let Some(percent) = match groupset {
            Some(groupset) => groupset.percent,
            None => None,
        } {
            return Self::Percent(percent);
        }
        Self::of(None, sensor.battery)
    }

    /// A percentage when reported, else the sensor's battery level.
    pub const fn of(percent: Option<u8>, battery: Option<Battery>) -> Self {
        match (percent, battery) {
            (Some(percent), _) => Self::Percent(percent),
            (None, Some(battery)) => Self::Level(battery.status),
            (None, None) => Self::Unknown,
        }
    }

    /// A device that only reports a percentage.
    pub const fn of_percent(percent: Option<u8>) -> Self {
        match percent {
            Some(percent) => Self::Percent(percent),
            None => Self::Unknown,
        }
    }

    pub const fn tone(self) -> Tone {
        match self {
            Self::Percent(percent) if percent < LOW_BATTERY => Tone::Bad,
            Self::Percent(percent) if percent <= ATTENTION_BATTERY => Tone::Warn,
            Self::Percent(_) => Tone::Text,
            Self::Level(status) => level_tone(status),
            Self::Unknown => Tone::Sub,
        }
    }

    /// How full the charge draws, 0 to 100.
    pub const fn fill(self) -> u8 {
        match self {
            Self::Percent(percent) => {
                if percent > 100 {
                    100
                } else {
                    percent
                }
            }
            Self::Level(status) => level_segments(status) * 20,
            Self::Unknown => 0,
        }
    }

    /// The whole segments of five a level lights.
    pub const fn segments(self) -> u8 {
        match self {
            Self::Level(status) => level_segments(status),
            Self::Percent(_) | Self::Unknown => 0,
        }
    }

    /// The charge as a list row shows it: `84%`, `Good` or `--`.
    pub fn text(self) -> Text<12> {
        let mut text = Text::new();
        match self {
            Self::Percent(percent) => {
                let _ = write!(text, "{percent}%");
            }
            Self::Level(status) => {
                let _ = text.push_str(level_word(status));
            }
            Self::Unknown => {
                let _ = text.push_str("--");
            }
        }
        text
    }

    /// The level word, or none for a percentage or an unknown charge.
    pub const fn word(self) -> Option<&'static str> {
        match self {
            Self::Level(status) => Some(level_word(status)),
            Self::Percent(_) | Self::Unknown => None,
        }
    }
}

const fn level_segments(status: BatteryStatus) -> u8 {
    match status {
        BatteryStatus::Critical => 1,
        BatteryStatus::Low => 2,
        BatteryStatus::Ok => 3,
        BatteryStatus::Good => 4,
        BatteryStatus::New => 5,
    }
}

const fn level_word(status: BatteryStatus) -> &'static str {
    match status {
        BatteryStatus::New => "New",
        BatteryStatus::Good => "Good",
        BatteryStatus::Ok => "OK",
        BatteryStatus::Low => "Low",
        BatteryStatus::Critical => "Critical",
    }
}

const fn level_tone(status: BatteryStatus) -> Tone {
    match status {
        BatteryStatus::New | BatteryStatus::Good | BatteryStatus::Ok => Tone::Text,
        BatteryStatus::Low => Tone::Warn,
        BatteryStatus::Critical => Tone::Bad,
    }
}

/// The battery line's face: a time estimate reads in `LABEL`, an explanation
/// in `NOTE`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LineFace {
    Label,
    Note,
}

/// One centred sentence under a battery graphic.
#[derive(Clone)]
pub struct DetailLine {
    pub text: Text<32>,
    pub face: LineFace,
    pub tone: Tone,
}

fn line(text: Text<32>, face: LineFace, tone: Tone) -> DetailLine {
    DetailLine { text, face, tone }
}

fn time_parts(minutes: u32) -> (u32, u32) {
    (minutes / 60, minutes % 60)
}

/// Time left on a sensor's list row: `42 h left`, `3:20 h left` or
/// `45 min left`.
pub fn list_time_left(minutes: u32) -> Text<32> {
    let mut text = Text::new();
    let (hours, rest) = time_parts(minutes);
    let _ = if minutes < 60 {
        write!(text, "{minutes} min left")
    } else if minutes < 600 {
        write!(text, "{hours}:{rest:02} h left")
    } else {
        write!(text, "{hours} h left")
    };
    text
}

/// Time left on a groupset's sensor page: `42 h of riding left`.
pub fn riding_time_left(minutes: u32) -> Text<32> {
    let mut text = Text::new();
    let (hours, rest) = time_parts(minutes);
    let _ = if minutes < 60 {
        write!(text, "{minutes} min of riding left")
    } else if minutes < 600 {
        write!(text, "{hours}:{rest:02} h of riding left")
    } else {
        write!(text, "{hours} h of riding left")
    };
    text
}

/// The sentence under a sensor's battery graphic.
pub fn detail_line(charge: Charge, live: bool, groupset: Option<Groupset>) -> DetailLine {
    let mut text = Text::new();
    if live {
        if let Some(minutes) = groupset.and_then(|groupset| groupset.minutes_left) {
            return line(riding_time_left(minutes), LineFace::Label, Tone::Text);
        }
        let words = match charge {
            Charge::Level(_) => "Reports a level, not time left",
            Charge::Unknown => "No battery report yet",
            Charge::Percent(_) => "Time left not known yet",
        };
        let _ = text.push_str(words);
        return line(text, LineFace::Note, Tone::Sub);
    }
    if let Some(groupset) = groupset {
        if let Some(minutes) = groupset.minutes_left {
            let _ = write!(text, "{}", list_time_left(minutes).as_str());
            if let Some((day, month)) = groupset.seen {
                let _ = write!(text, ", seen {day} {month}");
            }
        } else if let Some((day, month)) = groupset.seen {
            let _ = write!(text, "Last known {day} {month}");
        } else if charge == Charge::Unknown {
            let _ = text.push_str("No battery report yet");
        } else {
            let _ = text.push_str("Last known level");
        }
        return line(text, LineFace::Note, Tone::Sub);
    }
    let _ = text.push_str(match charge {
        Charge::Unknown => "No battery report yet",
        Charge::Level(_) | Charge::Percent(_) => "Last known level",
    });
    line(text, LineFace::Note, Tone::Sub)
}

/// The sentence under the bike computer's battery graphic.
pub fn own_line(charging: bool, minutes_left: Option<u16>) -> DetailLine {
    let mut text = Text::new();
    if charging {
        let _ = text.push_str("Charging");
        return line(text, LineFace::Label, Tone::Good);
    }
    if let Some(minutes) = minutes_left {
        let (hours, rest) = (minutes / 60, minutes % 60);
        let _ = write!(text, "{hours}:{rest:02} h left");
        return line(text, LineFace::Label, Tone::Text);
    }
    let _ = text.push_str("Time left not known yet");
    line(text, LineFace::Note, Tone::Sub)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(status: BatteryStatus) -> Charge {
        Charge::Level(status)
    }

    #[test]
    fn a_charge_takes_its_tone_from_the_chrome_thresholds_and_level_words() {
        assert_eq!(Charge::Percent(19).tone(), Tone::Bad);
        assert_eq!(Charge::Percent(20).tone(), Tone::Warn);
        assert_eq!(Charge::Percent(30).tone(), Tone::Warn);
        assert_eq!(Charge::Percent(31).tone(), Tone::Text);
        assert_eq!(Charge::Percent(100).tone(), Tone::Text);
        assert_eq!(level(BatteryStatus::New).tone(), Tone::Text);
        assert_eq!(level(BatteryStatus::Good).tone(), Tone::Text);
        assert_eq!(level(BatteryStatus::Ok).tone(), Tone::Text);
        assert_eq!(level(BatteryStatus::Low).tone(), Tone::Warn);
        assert_eq!(level(BatteryStatus::Critical).tone(), Tone::Bad);
        assert_eq!(Charge::Unknown.tone(), Tone::Sub);
    }

    #[test]
    fn a_charge_writes_its_percentage_its_level_word_or_dashes() {
        assert_eq!(Charge::Percent(84).text().as_str(), "84%");
        for (status, word) in [
            (BatteryStatus::New, "New"),
            (BatteryStatus::Good, "Good"),
            (BatteryStatus::Ok, "OK"),
            (BatteryStatus::Low, "Low"),
            (BatteryStatus::Critical, "Critical"),
        ] {
            assert_eq!(level(status).text().as_str(), word);
            assert_eq!(level(status).word(), Some(word));
        }
        assert_eq!(Charge::Unknown.text().as_str(), "--");
        assert_eq!(Charge::Percent(84).word(), None);
        assert_eq!(Charge::Unknown.word(), None);
    }

    #[test]
    fn a_charge_fills_continuously_or_in_five_whole_segments() {
        assert_eq!(Charge::Percent(0).fill(), 0);
        assert_eq!(Charge::Percent(84).fill(), 84);
        assert_eq!(Charge::Percent(150).fill(), 100);
        assert_eq!(Charge::Unknown.fill(), 0);
        assert_eq!(Charge::Percent(50).segments(), 0);
        assert_eq!(Charge::Unknown.segments(), 0);
        for (status, fill, segments) in [
            (BatteryStatus::New, 100, 5),
            (BatteryStatus::Good, 80, 4),
            (BatteryStatus::Ok, 60, 3),
            (BatteryStatus::Low, 40, 2),
            (BatteryStatus::Critical, 20, 1),
        ] {
            assert_eq!(level(status).fill(), fill);
            assert_eq!(level(status).segments(), segments);
        }
    }

    #[test]
    fn a_sensor_prefers_its_groupsets_percentage_and_otherwise_reports_its_level() {
        let sensor = Selected {
            identity: device_api::ant::Identity {
                device_type: tornante_domain::sensors::ant::device_type::SHIFTING_DI2,
                device_number: 1,
                transmission_type: 1,
            },
            connection: super::super::Connection::Live,
            battery: Some(Battery {
                status: BatteryStatus::Good,
                millivolts: None,
                identifier: 0,
            }),
            product: Default::default(),
            reading: None,
        };
        let groupset = Groupset {
            percent: Some(84),
            ..Groupset::default()
        };
        assert_eq!(
            Charge::of_sensor(sensor, Some(groupset)),
            Charge::Percent(84)
        );
        assert_eq!(
            Charge::of_sensor(sensor, Some(Groupset::default())),
            level(BatteryStatus::Good)
        );
        assert_eq!(Charge::of_sensor(sensor, None), level(BatteryStatus::Good));
        let mut bare = sensor;
        bare.battery = None;
        assert_eq!(Charge::of_sensor(bare, None), Charge::Unknown);
        assert_eq!(Charge::of_percent(Some(72)), Charge::Percent(72));
        assert_eq!(Charge::of_percent(None), Charge::Unknown);
    }

    #[test]
    fn time_left_reads_in_hours_or_minutes_for_the_list_and_riding() {
        assert_eq!(list_time_left(45).as_str(), "45 min left");
        assert_eq!(list_time_left(59).as_str(), "59 min left");
        assert_eq!(list_time_left(60).as_str(), "1:00 h left");
        assert_eq!(list_time_left(200).as_str(), "3:20 h left");
        assert_eq!(list_time_left(599).as_str(), "9:59 h left");
        assert_eq!(list_time_left(600).as_str(), "10 h left");
        assert_eq!(list_time_left(2520).as_str(), "42 h left");
        assert_eq!(riding_time_left(45).as_str(), "45 min of riding left");
        assert_eq!(riding_time_left(200).as_str(), "3:20 h of riding left");
        assert_eq!(riding_time_left(2520).as_str(), "42 h of riding left");
    }

    #[test]
    fn the_own_line_says_charging_a_time_left_or_that_time_is_unknown() {
        let charging = own_line(true, Some(605));
        assert_eq!(charging.text.as_str(), "Charging");
        assert_eq!(charging.face, LineFace::Label);
        assert_eq!(charging.tone, Tone::Good);
        let timed = own_line(false, Some(605));
        assert_eq!(timed.text.as_str(), "10:05 h left");
        assert_eq!(timed.face, LineFace::Label);
        assert_eq!(timed.tone, Tone::Text);
        let unknown = own_line(false, None);
        assert_eq!(unknown.text.as_str(), "Time left not known yet");
        assert_eq!(unknown.face, LineFace::Note);
        assert_eq!(unknown.tone, Tone::Sub);
    }

    #[test]
    fn the_detail_line_words_each_battery_state_honestly() {
        let estimated = Groupset {
            percent: Some(84),
            minutes_left: Some(2520),
            ..Groupset::default()
        };
        let line = detail_line(Charge::Percent(84), true, Some(estimated));
        assert_eq!(line.text.as_str(), "42 h of riding left");
        assert_eq!(line.face, LineFace::Label);
        assert_eq!(line.tone, Tone::Text);

        let learning = Groupset {
            percent: Some(84),
            ..Groupset::default()
        };
        let line = detail_line(Charge::Percent(84), true, Some(learning));
        assert_eq!(line.text.as_str(), "Time left not known yet");
        assert_eq!(line.face, LineFace::Note);
        assert_eq!(line.tone, Tone::Sub);

        let line = detail_line(level(BatteryStatus::Good), true, None);
        assert_eq!(line.text.as_str(), "Reports a level, not time left");
        assert_eq!(line.face, LineFace::Note);
        assert_eq!(line.tone, Tone::Sub);

        let line = detail_line(Charge::Unknown, true, None);
        assert_eq!(line.text.as_str(), "No battery report yet");
        assert_eq!(line.face, LineFace::Note);
        assert_eq!(line.tone, Tone::Sub);

        let dated = Groupset {
            percent: Some(84),
            seen: Some((21, "Dec")),
            ..Groupset::default()
        };
        let line = detail_line(Charge::Percent(84), false, Some(dated));
        assert_eq!(line.text.as_str(), "Last known 21 Dec");
        assert_eq!(line.face, LineFace::Note);
        assert_eq!(line.tone, Tone::Sub);

        let both = Groupset {
            percent: Some(84),
            minutes_left: Some(2520),
            seen: Some((3, "Dec")),
            gears: None,
        };
        let line = detail_line(Charge::Percent(84), false, Some(both));
        assert_eq!(line.text.as_str(), "42 h left, seen 3 Dec");
        assert_eq!(line.face, LineFace::Note);
        assert_eq!(line.tone, Tone::Sub);

        let timed = Groupset {
            percent: Some(84),
            minutes_left: Some(45),
            ..Groupset::default()
        };
        let line = detail_line(Charge::Percent(84), false, Some(timed));
        assert_eq!(line.text.as_str(), "45 min left");

        let neither = Groupset {
            percent: Some(84),
            ..Groupset::default()
        };
        let line = detail_line(Charge::Percent(84), false, Some(neither));
        assert_eq!(line.text.as_str(), "Last known level");
        let line = detail_line(Charge::Unknown, false, Some(Groupset::default()));
        assert_eq!(line.text.as_str(), "No battery report yet");

        let line = detail_line(level(BatteryStatus::Low), false, None);
        assert_eq!(line.text.as_str(), "Last known level");
        assert_eq!(line.face, LineFace::Note);
        assert_eq!(line.tone, Tone::Sub);

        let line = detail_line(Charge::Unknown, false, None);
        assert_eq!(line.text.as_str(), "No battery report yet");
    }
}
