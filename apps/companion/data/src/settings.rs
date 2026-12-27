//! The companion app's synced settings from the C606's `/api/settings`.

use crate::shapes::{ContractValue, Outcome as Done, Settings};
use crate::{arg, device, Tornante};
use exact_data_seam::{Answer, DataError, Outcome, Value};
use serde::Deserialize;

#[derive(Deserialize)]
struct Doc {
    settings: Inner,
}

#[derive(Deserialize)]
struct Inner {
    language: String,
    units: String,
    clock: String,
    temperature: String,
    navigation: String,
    cue_style: String,
    water: String,
    theme: String,
    display: String,
    wheel_mm: f64,
    wheel_mode: String,
    chainrings: f64,
    sprockets: f64,
    #[serde(default)]
    mode_name: String,
    #[serde(default)]
    mode_color: String,
    #[serde(default)]
    mode_icon: String,
    // Empty from firmware without routing choices, which hides them.
    #[serde(default)]
    route_surface: String,
    #[serde(default)]
    route_traffic: String,
    #[serde(default)]
    route_cycleways: String,
}

pub fn parse(raw: &str) -> Result<Settings, String> {
    let doc: Doc = serde_json::from_str(raw).map_err(|e| format!("settings did not read: {e}"))?;
    Ok(Settings {
        language: doc.settings.language,
        units: doc.settings.units,
        clock: doc.settings.clock,
        temperature: doc.settings.temperature,
        navigation: doc.settings.navigation,
        cue_style: doc.settings.cue_style,
        water: doc.settings.water,
        theme: doc.settings.theme,
        display: doc.settings.display,
        wheel_mm: doc.settings.wheel_mm,
        wheel_mode: doc.settings.wheel_mode,
        chainrings: doc.settings.chainrings,
        sprockets: doc.settings.sprockets,
        mode_name: doc.settings.mode_name,
        mode_color: doc.settings.mode_color,
        mode_icon: doc.settings.mode_icon,
        route_surface: doc.settings.route_surface,
        route_traffic: doc.settings.route_traffic,
        route_cycleways: doc.settings.route_cycleways,
    })
}

impl Tornante {
    pub(crate) fn settings_answer(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.body(outcome).map_err(DataError::Unavailable)?;
        let settings = parse(&raw).map_err(DataError::Unavailable)?;
        Ok(Answer::Now(settings.to_value()))
    }

    pub(crate) fn save_setting(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let field = arg(args, 0);
        let value = arg(args, 1);
        let known = matches!(
            field.as_str(),
            "language"
                | "units"
                | "clock"
                | "temperature"
                | "navigation"
                | "cue_style"
                | "water"
                | "theme"
                | "display"
                | "wheel_mm"
                | "wheel_mode"
                | "chainrings"
                | "sprockets"
                | "route_surface"
                | "route_traffic"
                | "route_cycleways"
        );
        if !known {
            return Err(DataError::Unavailable("Unknown setting".into()));
        }
        if value.is_empty() || value.chars().any(|c| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
            return Err(DataError::Unavailable("That setting value is not valid".into()));
        }
        let path = format!("/api/settings?{field}={value}");
        self.exchange("PUT", &path, b"", 0, 15_000)
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn save_mode_settings(&mut self, args: &[Value]) -> Result<Answer, DataError> {
        let name = arg(args, 0);
        let color = arg(args, 1);
        let icon = arg(args, 2);
        let name: String = name.chars().take(8).collect();
        if name.len() > 32
            || !matches!(color.as_str(), "blue" | "green" | "orange" | "purple" | "red")
            || !matches!(icon.as_str(), "road" | "mountain" | "trail" | "indoor" | "commute")
        {
            return Err(DataError::Unavailable("That riding mode is not valid".into()));
        }
        let path = format!(
            "/api/settings?mode_name={}&mode_color={}&mode_icon={}",
            percent_encode(&name),
            color,
            icon
        );
        self.exchange("PUT", &path, b"", 0, 15_000)
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn factory_reset(&mut self) -> Result<Answer, DataError> {
        self.exchange("POST", "/api/factoryreset?confirm=1", b"", 0, 15_000)
            .map_err(DataError::Unavailable)
    }

    pub(crate) fn factory_reset_settle(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
        let reply = device::response(&raw).map_err(DataError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            Ok(Answer::Now(Done { ok: true, text: "Factory reset started".into() }.to_value()))
        } else {
            let why = serde_json::from_str::<serde_json::Value>(reply.body)
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_string))
                .unwrap_or_else(|| format!("{}", reply.status));
            Err(DataError::Unavailable(match why.as_str() {
                "ride" => "The bike computer is recording. Stop the ride first.".into(),
                "unsynced" => "Sync the rides on the bike computer before resetting it.".into(),
                "state" => "The bike computer cannot start a reset right now.".into(),
                other => format!("The bike computer refused the reset ({other})."),
            }))
        }
    }

    pub(crate) fn setting_settle(&mut self, outcome: Outcome) -> Result<Answer, DataError> {
        let raw = self.raw(outcome).map_err(DataError::Unavailable)?;
        let reply = device::response(&raw).map_err(DataError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            Ok(Answer::Now(Done { ok: true, text: "Setting saved".into() }.to_value()))
        } else {
            let why = serde_json::from_str::<serde_json::Value>(reply.body)
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_string))
                .unwrap_or_else(|| format!("{}", reply.status));
            Err(DataError::Unavailable(match why.as_str() {
                "ride" => "The bike computer is recording. Stop the ride to change settings.".into(),
                other => format!("The bike computer refused that setting ({other})."),
            }))
        }
    }
}


fn percent_encode(input: &str) -> String {
    let mut out = String::new();
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}
