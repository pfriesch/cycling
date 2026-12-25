//! `OPTION` reports Tornante's ride, display and sound options as `key=value`;
//! `OPTION NAME VALUE` sets one, with NAME the key in capitals.
use super::Runtime;
use super::looks::Theme;
use super::mode::DisplayMode;
use super::preferences::{Options, Wheel};
use crate::clock::Zone;
use crate::screens::ride::RidePage;
use core::fmt::Write;
use tornante_domain::ride::alerts::Settings;
use tornante_domain::ride::laps::AutoLap;
use tornante_domain::ride::wheel_size::PLAUSIBLE_MM;
use tornante_draw::theme::Palette;

/// The backlight percents `OPTION BRIGHTNESS` takes, in steps of
/// `BRIGHTNESS_STEP`.
const BRIGHTNESS: core::ops::RangeInclusive<u8> = 10..=100;
const BRIGHTNESS_STEP: u8 = 10;

enum Change {
    Options(Options),
    Brightness(u8),
}

impl Runtime {
    pub(super) fn option_command(
        &mut self,
        name: Option<&str>,
        value: Option<&str>,
        now: u64,
        output: &mut impl Write,
    ) -> &'static str {
        match (name, value) {
            (None, None) => {}
            (Some(name), Some(value)) => {
                let Some(change) = change(self.preferences.options, name, value) else {
                    return "INVALID";
                };
                match change {
                    Change::Options(options) => self.set_options(options, now),
                    Change::Brightness(percent) => {
                        let mut display = self.preferences.display;
                        display.brightness = percent;
                        self.set_display(display, now);
                    }
                }
                self.display.redraw();
            }
            _ => return "INVALID",
        }
        if self.report_options(output).is_err() {
            return "OUTPUT";
        }
        "OK"
    }

    fn report_options(&self, output: &mut impl Write) -> core::fmt::Result {
        let options = &self.preferences.options;
        let alerts = Settings::decode(&options.alerts).unwrap_or_default();
        let on = |flag: bool| if flag { "on" } else { "off" };
        write!(
            output,
            "auto_pause={} sounds={} shift_coach={} auto_lap=",
            on(options.auto_pause),
            on(options.sounds),
            on(options.shift_coach)
        )?;
        match options.auto_lap {
            AutoLap::Off => write!(output, "off")?,
            AutoLap::Every(km) => write!(output, "{km}")?,
            AutoLap::AtStart => write!(output, "start")?,
        }
        write!(
            output,
            " wheel={} wheel_mode={} hr_low={} hr_high={} power_low={} power_high={} cadence_low={} fuel={} radar={} theme={} display=",
            options.wheel.size_mm(),
            if options.wheel.manual {
                "manual"
            } else {
                "auto"
            },
            alerts.heart_low_bpm,
            alerts.heart_high_bpm,
            alerts.power_low_w,
            alerts.power_high_w,
            alerts.cadence_low_rpm,
            alerts.fuel_every_min,
            on(alerts.radar),
            theme_name(options.looks.theme),
        )?;
        for letter in options.mode.policy().name.chars() {
            output.write_char(letter.to_ascii_lowercase())?;
        }
        write!(
            output,
            " brightness={} zone=",
            self.preferences.display.brightness
        )?;
        match options.zone {
            Zone::Chile => write!(output, "chile")?,
            Zone::Berlin => write!(output, "berlin")?,
            Zone::Fixed(quarters) => {
                let sign = if quarters < 0 { '-' } else { '+' };
                let quarters = quarters.unsigned_abs();
                write!(output, "utc{sign}{}", quarters / 4)?;
                if quarters % 4 != 0 {
                    write!(output, ":{}", quarters % 4 * 15)?;
                }
            }
        }
        write!(output, " chainrings=")?;
        let mut teeth = options.drivetrain.front().iter().take_while(|&&t| t != 0);
        match teeth.next() {
            Some(first) => {
                write!(output, "{first}")?;
                for tooth in teeth {
                    write!(output, ",{tooth}")?;
                }
            }
            None => output.write_str("-")?,
        }
        output.write_str(" cassette=")?;
        let mut teeth = options.drivetrain.rear().iter().take_while(|&&t| t != 0);
        match teeth.next() {
            Some(first) => {
                write!(output, "{first}")?;
                for tooth in teeth {
                    write!(output, ",{tooth}")?;
                }
            }
            None => output.write_str("-")?,
        }
        output.write_str(" pages_off=")?;
        let mut separator = "";
        for page in RidePage::OPTIONAL {
            if options.pages_off.contains(page) {
                write!(output, "{separator}{}", page.setting())?;
                separator = ",";
            }
        }
        if separator.is_empty() {
            output.write_str("-")?;
        }
        let (looks, controls) = (options.looks, options.controls);
        write!(
            output,
            " contrast={} colors={} auto_brightness={} glance={} zone_blend={} large={} dwell={} buttons_only={}",
            on(looks.contrast),
            palette_name(looks.palette),
            on(looks.auto_brightness),
            on(options.strip),
            on(looks.blends),
            on(controls.large),
            on(controls.dwell),
            on(controls.buttons_only),
        )?;
        write!(
            output,
            " audio_nav={} stored={} persistence={}",
            on(options.audio_nav),
            self.preferences.stored.name(),
            self.preferences.persistence().name()
        )
    }
}

pub(super) const fn theme_name(theme: Theme) -> &'static str {
    match theme {
        Theme::Night => "night",
        Theme::Day => "day",
        Theme::Red => "red",
        Theme::Auto => "auto",
        Theme::AutoRed => "auto_red",
    }
}

const fn palette_name(palette: Palette) -> &'static str {
    match palette {
        Palette::Standard => "standard",
        Palette::RedGreen => "red_green",
        Palette::BlueYellow => "blue_yellow",
    }
}

fn change(mut options: Options, name: &str, value: &str) -> Option<Change> {
    let flag = || match value {
        "ON" => Some(true),
        "OFF" => Some(false),
        _ => None,
    };
    let mut alerts = Settings::decode(&options.alerts).unwrap_or_default();
    match name {
        "AUTO_PAUSE" => options.auto_pause = flag()?,
        "SOUNDS" => options.sounds = flag()?,
        "SHIFT_COACH" => options.shift_coach = flag()?,
        "AUDIO_NAV" => options.audio_nav = flag()?,
        "AUTO_LAP" => {
            options.auto_lap = match value {
                "OFF" => AutoLap::Off,
                "START" => AutoLap::AtStart,
                km => match km.parse().ok()? {
                    km @ 1..=super::preferences::AUTO_LAP_MAX_KM => AutoLap::Every(km),
                    _ => return None,
                },
            }
        }
        "WHEEL" => {
            let mm = value.parse().ok().filter(|mm| PLAUSIBLE_MM.contains(mm))?;
            options.wheel = Wheel {
                mm: Some(mm),
                manual: true,
            };
        }
        "WHEEL_MODE" => {
            options.wheel.manual = match value {
                "AUTO" => false,
                "MANUAL" => true,
                _ => return None,
            }
        }
        "HR_LOW" => alerts.heart_low_bpm = value.parse().ok()?,
        "HR_HIGH" => alerts.heart_high_bpm = value.parse().ok()?,
        "POWER_LOW" => alerts.power_low_w = value.parse().ok()?,
        "POWER_HIGH" => alerts.power_high_w = value.parse().ok()?,
        "CADENCE_LOW" => alerts.cadence_low_rpm = value.parse().ok()?,
        "FUEL" => alerts.fuel_every_min = value.parse().ok()?,
        "RADAR" => alerts.radar = flag()?,
        "DISPLAY" => {
            options.mode = (0..)
                .map_while(DisplayMode::from_byte)
                .find(|mode| mode.policy().name == value)?;
        }
        "THEME" => {
            options.looks.theme = Theme::ALL
                .into_iter()
                .find(|theme| theme_name(*theme).eq_ignore_ascii_case(value))?;
        }
        "CONTRAST" => options.looks.contrast = flag()?,
        "COLORS" => {
            options.looks.palette = super::looks::PALETTES
                .into_iter()
                .find(|palette| palette_name(*palette).eq_ignore_ascii_case(value))?;
        }
        "AUTO_BRIGHTNESS" => options.looks.auto_brightness = flag()?,
        "ZONE_BLEND" => options.looks.blends = flag()?,
        "GLANCE" => options.strip = flag()?,
        "LARGE" => options.controls.large = flag()?,
        "DWELL" => options.controls.dwell = flag()?,
        "BUTTONS_ONLY" => options.controls.buttons_only = flag()?,
        "BRIGHTNESS" => {
            let percent = value
                .parse()
                .ok()
                .filter(|p| BRIGHTNESS.contains(p) && p % BRIGHTNESS_STEP == 0)?;
            return Some(Change::Brightness(percent));
        }
        "ZONE" => {
            options.zone = match value {
                "CHILE" => Zone::Chile,
                "BERLIN" => Zone::Berlin,
                offset => {
                    let hours: i8 = offset.strip_prefix("UTC")?.parse().ok()?;
                    Zone::decode(Zone::Fixed(hours.checked_mul(4)?).encode())?
                }
            }
        }
        "CHAINRINGS" => {
            let (teeth, count) = parse_teeth(value)?;
            if !options.drivetrain.set_front(&teeth[..count]) {
                return None;
            }
        }
        "CASSETTE" => {
            let (teeth, count) = parse_teeth(value)?;
            if !options.drivetrain.set_rear(&teeth[..count]) {
                return None;
            }
        }
        _ => {
            let page = name.strip_prefix("PAGE_")?;
            let page = RidePage::OPTIONAL
                .into_iter()
                .find(|optional| optional.setting().eq_ignore_ascii_case(page))?;
            options.pages_off.set(page, !flag()?);
        }
    }
    if !alerts.valid() {
        return None;
    }
    options.alerts = alerts.encode();
    Some(Change::Options(options))
}

/// Comma-separated teeth in gear order, as `OPTION CHAINRINGS 34,50` or
/// `OPTION CASSETTE 34,30,28,25,23,21,19,17,15,14,13,12`.
fn parse_teeth(value: &str) -> Option<([u8; 13], usize)> {
    let mut teeth = [0u8; 13];
    let mut count = 0;
    for part in value.split(',') {
        if count == teeth.len() {
            return None;
        }
        teeth[count] = part.parse().ok()?;
        count += 1;
    }
    (count > 0).then_some((teeth, count))
}
