//! `GET /api/settings` reports the settings the companion app can show;
//! `PUT /api/settings?key=value...` changes any of them in one request.
//! The record is written by the same debounced path as the device's own
//! settings edits. Fields the current screens do not render yet (units,
//! language, temperature, navigation style and cues) are stored and
//! reported for the app and for future screen work.

use super::Runtime;
use crate::app::mode::DisplayMode;
use crate::app::preferences::{
    Clock, CueStyle, Language, ModeColor, ModeIcon, Orientation, Temperature, Theme, Units, Wheel,
};
use core::fmt::Write;
use device_api::server::{Method, Request};
use firmware_services::http::query_value;
use terrain::route::{Surface, Traffic};
use vana_domain::ride::wheel_size::PLAUSIBLE_MM;

impl Runtime {
    pub(super) fn route_settings(&mut self, request: &Request, now: u64) {
        let id = request.id;
        if matches!(request.method, Method::Get | Method::Head) {
            self.settings_reply(id);
        } else if matches!(request.method, Method::Put | Method::Post) {
            if let Err(key) = self.settings_apply(&request.query, now) {
                let mut json = heapless::String::<48>::new();
                let _ = write!(json, r#"{{"error":"{key}"}}"#);
                return self.reply(id, 400, Some(json.as_str()));
            }
            self.settings_reply(id);
        } else {
            self.reply(id, 405, None);
        }
    }

    fn settings_reply(&mut self, id: u32) {
        let options = self.preferences.options;
        let app = self.preferences.app;
        let mut json = heapless::String::<768>::new();
        let units = match app.units {
            Units::Metric => "metric",
            Units::Imperial => "imperial",
        };
        let clock = match app.clock {
            Clock::TwelveHour => "12",
            Clock::TwentyFourHour => "24",
        };
        let temperature = match app.temperature {
            Temperature::Celsius => "c",
            Temperature::Fahrenheit => "f",
        };
        let orientation = match app.orientation {
            Orientation::HeadingUp => "heading",
            Orientation::NorthUp => "north",
        };
        let cues = match app.cues {
            CueStyle::Full => "full",
            CueStyle::Minimal => "minimal",
        };
        let language = match app.language {
            Language::English => "en",
        };
        let _ = write!(
            json,
            r#"{{"settings":{{"language":"{language}","units":"{units}","clock":"{clock}","temperature":"{temperature}","navigation":"{orientation}","cue_style":"{cues}","water":"{}","theme":"{}","display":"{}","wheel_mm":{},"wheel_mode":"{}","chainrings":{},"sprockets":{},"mode_name":""#,
            if app.water { "colored" } else { "plain" },
            match options.theme {
                Theme::Day => "day",
                Theme::Night => "night",
            },
            match options.mode.policy().name {
                "NORMAL" => "normal",
                _ => "saver",
            },
            options.wheel.size_mm(),
            if options.wheel.manual {
                "manual"
            } else {
                "auto"
            },
            app.chainrings,
            app.sprockets,
        );
        write_json_string(&mut json, app.mode_name());
        let _ = write!(
            json,
            r#"","mode_color":"{}","mode_icon":"{}","route_surface":"{}","route_traffic":"{}","route_cycleways":"{}"}}}}"#,
            app.mode_color.name(),
            app.mode_icon.name(),
            match app.routing.surface {
                Surface::Paved => "paved",
                Surface::Gravel => "gravel",
                Surface::Any => "any",
            },
            match app.routing.traffic {
                Traffic::Quiet => "quiet",
                Traffic::Any => "any",
            },
            if app.routing.cycleways {
                "prefer"
            } else {
                "any"
            },
        );
        self.reply(id, 200, Some(json.as_str()));
    }

    /// Parse every query parameter into new values, then apply them once.
    fn settings_apply(&mut self, query: &str, now: u64) -> Result<(), &'static str> {
        let mut options = self.preferences.options;
        let mut app = self.preferences.app;
        let mut wheel_mm = None;
        let mut wheel_mode = None;
        macro_rules! setting {
            ($key:literal, |$value:ident| $body:expr) => {
                if let Some($value) = query_value(query, $key) {
                    $body
                }
            };
        }
        setting!("language", |value| app.language = match value {
            "en" => Language::English,
            _ => return Err("language"),
        });
        setting!("units", |value| app.units = match value {
            "metric" => Units::Metric,
            "imperial" => Units::Imperial,
            _ => return Err("units"),
        });
        setting!("clock", |value| app.clock = match value {
            "12" => Clock::TwelveHour,
            "24" => Clock::TwentyFourHour,
            _ => return Err("clock"),
        });
        setting!("temperature", |value| app.temperature = match value {
            "c" => Temperature::Celsius,
            "f" => Temperature::Fahrenheit,
            _ => return Err("temperature"),
        });
        setting!("navigation", |value| app.orientation = match value {
            "heading" => Orientation::HeadingUp,
            "north" => Orientation::NorthUp,
            _ => return Err("navigation"),
        });
        setting!("cue_style", |value| app.cues = match value {
            "full" => CueStyle::Full,
            "minimal" => CueStyle::Minimal,
            _ => return Err("cue_style"),
        });
        setting!("water", |value| app.water = match value {
            "colored" | "on" => true,
            "plain" | "off" => false,
            _ => return Err("water"),
        });
        setting!("route_surface", |value| app.routing.surface = match value {
            "paved" => Surface::Paved,
            "gravel" => Surface::Gravel,
            "any" => Surface::Any,
            _ => return Err("route_surface"),
        });
        setting!("route_traffic", |value| app.routing.traffic = match value {
            "quiet" => Traffic::Quiet,
            "any" => Traffic::Any,
            _ => return Err("route_traffic"),
        });
        setting!(
            "route_cycleways",
            |value| app.routing.cycleways = match value {
                "prefer" => true,
                "any" => false,
                _ => return Err("route_cycleways"),
            }
        );
        setting!("theme", |value| options.theme = match value {
            "day" => Theme::Day,
            "night" => Theme::Night,
            _ => return Err("theme"),
        });
        setting!("display", |value| options.mode = (0..)
            .map_while(DisplayMode::from_byte)
            .find(|mode| mode.policy().name.eq_ignore_ascii_case(value))
            .ok_or("display")?);
        setting!("chainrings", |value| {
            let n = value.parse::<u8>().map_err(|_| "chainrings")?;
            if !(1..=3).contains(&n) {
                return Err("chainrings");
            }
            app.chainrings = n;
        });
        setting!("sprockets", |value| {
            let n = value.parse::<u8>().map_err(|_| "sprockets")?;
            if !(1..=13).contains(&n) {
                return Err("sprockets");
            }
            app.sprockets = n;
        });
        setting!("mode_name", |value| {
            let mut decoded = heapless::Vec::<u8, 64>::new();
            percent_decode(value, &mut decoded).ok_or("mode_name")?;
            let name = core::str::from_utf8(&decoded).map_err(|_| "mode_name")?;
            if name.len() > 8 || !app.set_mode_name(name) {
                return Err("mode_name");
            }
        });
        setting!("mode_color", |value| {
            app.mode_color = match value {
                "blue" => ModeColor::Blue,
                "green" => ModeColor::Green,
                "orange" => ModeColor::Orange,
                "purple" => ModeColor::Purple,
                "red" => ModeColor::Red,
                _ => return Err("mode_color"),
            };
        });
        setting!("mode_icon", |value| {
            app.mode_icon = match value {
                "road" => ModeIcon::Road,
                "mountain" => ModeIcon::Mountain,
                "trail" => ModeIcon::Trail,
                "indoor" => ModeIcon::Indoor,
                "commute" => ModeIcon::Commute,
                _ => return Err("mode_icon"),
            };
        });
        setting!("wheel_mm", |value| {
            let mm = value.parse::<u16>().map_err(|_| "wheel_mm")?;
            if !PLAUSIBLE_MM.contains(&mm) {
                return Err("wheel_mm");
            }
            wheel_mm = Some(mm);
        });
        setting!("wheel_mode", |value| wheel_mode = Some(match value {
            "auto" => false,
            "manual" => true,
            _ => return Err("wheel_mode"),
        }));
        if let Some(mm) = wheel_mm {
            options.wheel = Wheel {
                mm: Some(mm),
                manual: true,
            };
        }
        if let Some(manual) = wheel_mode {
            options.wheel.manual = manual;
        }
        self.preferences.set_options(options, now);
        self.preferences.set_app(app, now);
        self.display.redraw();
        Ok(())
    }
}

fn write_json_string(out: &mut heapless::String<768>, text: &str) {
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\"").ok(),
            '\\' => out.push_str("\\\\").ok(),
            '\n' => out.push_str("\\n").ok(),
            '\r' => out.push_str("\\r").ok(),
            '\t' => out.push_str("\\t").ok(),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
                Some(())
            }
            c => out.push(c).ok(),
        };
    }
}

fn percent_decode(value: &str, out: &mut heapless::Vec<u8, 64>) -> Option<()> {
    let bytes = value.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let byte = match bytes[at] {
            b'%' => {
                let hi = *(bytes.get(at + 1)?) as char;
                let lo = *(bytes.get(at + 2)?) as char;
                let byte =
                    u8::from_str_radix(&heapless::String::<2>::from_iter([hi, lo]), 16).ok()?;
                at += 3;
                byte
            }
            b'+' => {
                at += 1;
                b' '
            }
            byte => {
                at += 1;
                byte
            }
        };
        out.push(byte).ok()?;
    }
    Some(())
}
