//! How the screens look and how they are worked, as the rider chose: the
//! theme byte and the free bits of the display mode's byte in the
//! preferences record. A record from before a choice existed has its bits
//! clear, which is how Tornante behaved then.
use super::Runtime;
use super::mode::DisplayMode;
use device_api::observation::Observation;
use device_api::sensors::Light;
use firmware_shell::backlight::{CURVE, Place};
use tornante_draw::theme::{Base, Palette, Style};

/// Which look the screens have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Night,
    Day,
    /// Red light only, which leaves night vision alone.
    Red,
    /// Day in daylight and Night in the dark, a tunnel's too.
    Auto,
    /// `Auto`, but Red once the dark lasts.
    AutoRed,
}

impl Theme {
    pub const ALL: [Self; 5] = [Self::Night, Self::Day, Self::Red, Self::Auto, Self::AutoRed];

    /// The look to show at `place`.
    pub const fn base(self, place: Place) -> Base {
        match (self, place) {
            (Self::Night, _) => Base::Night,
            (Self::Day, _) | (Self::Auto | Self::AutoRed, Place::Daylight) => Base::Day,
            (Self::Red, _) | (Self::AutoRed, Place::Night) => Base::Red,
            (Self::Auto | Self::AutoRed, _) => Base::Night,
        }
    }
}

const THEME: u8 = 0b111;
const CONTRAST: u8 = 1 << 3;
const PALETTE_SHIFT: u8 = 4;
const AUTO_BRIGHTNESS: u8 = 1 << 6;
const BLENDS: u8 = 1 << 7;

pub const PALETTES: [Palette; 3] = [Palette::Standard, Palette::RedGreen, Palette::BlueYellow];

/// The theme byte: bits 0–2 the theme, 3 more contrast, 4–5 the palette, 6
/// a backlight that follows the light around it, 7 zone colours that blend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Looks {
    pub theme: Theme,
    pub contrast: bool,
    pub palette: Palette,
    pub auto_brightness: bool,
    /// Power and heart rate stand on a colour that moves with the reading
    /// from zone to zone, with no step between them.
    pub blends: bool,
}

impl Looks {
    pub const fn new() -> Self {
        Self {
            theme: Theme::Night,
            contrast: false,
            palette: Palette::Standard,
            auto_brightness: false,
            blends: false,
        }
    }

    pub const fn style(self, place: Place) -> Style {
        Style::new(self.theme.base(place), self.contrast, self.palette)
    }

    pub(super) const fn byte(self) -> u8 {
        self.theme as u8
            | if self.contrast { CONTRAST } else { 0 }
            | (self.palette as u8) << PALETTE_SHIFT
            | if self.auto_brightness {
                AUTO_BRIGHTNESS
            } else {
                0
            }
            | if self.blends { BLENDS } else { 0 }
    }

    pub(super) fn from_byte(byte: u8) -> Option<Self> {
        let looks = Self {
            theme: *Theme::ALL.get(usize::from(byte & THEME))?,
            contrast: byte & CONTRAST != 0,
            palette: *PALETTES.get(usize::from(byte >> PALETTE_SHIFT & 0b11))?,
            auto_brightness: byte & AUTO_BRIGHTNESS != 0,
            blends: byte & BLENDS != 0,
        };
        (looks.byte() == byte).then_some(looks)
    }
}

const MODE: u8 = 1 << 0;
const STRIP: u8 = 1 << 1;
const LARGE: u8 = 1 << 2;
const DWELL: u8 = 1 << 3;
const BUTTONS_ONLY: u8 = 1 << 4;

/// How the rider works the screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Controls {
    /// Bigger targets that a touch beside them still hits, for gloves.
    pub large: bool,
    /// A finger must rest on a control before it acts, so rain and brushes
    /// do nothing.
    pub dwell: bool,
    /// The panel ignores touch.
    pub buttons_only: bool,
}

/// The display mode's byte with the choices kept in its free bits: 0 the
/// mode, 1 the glance strip, 2–4 the controls.
pub(super) const fn mode_byte(mode: DisplayMode, strip: bool, controls: Controls) -> u8 {
    const fn bit(on: bool, bit: u8) -> u8 {
        if on { bit } else { 0 }
    }
    mode.byte()
        | bit(strip, STRIP)
        | bit(controls.large, LARGE)
        | bit(controls.dwell, DWELL)
        | bit(controls.buttons_only, BUTTONS_ONLY)
}

pub(super) fn from_mode_byte(byte: u8) -> Option<(DisplayMode, bool, Controls)> {
    if byte & !(MODE | STRIP | LARGE | DWELL | BUTTONS_ONLY) != 0 {
        return None;
    }
    let controls = Controls {
        large: byte & LARGE != 0,
        dwell: byte & DWELL != 0,
        buttons_only: byte & BUTTONS_ONLY != 0,
    };
    Some((
        DisplayMode::from_byte(byte & MODE)?,
        byte & STRIP != 0,
        controls,
    ))
}

impl Runtime {
    /// The look the screens take now.
    pub fn style(&self) -> Style {
        let looks = self.preferences.options.looks;
        let style = looks.style(self.surroundings.place());
        // Find my computer flashes between a light and a dark screen.
        if self.find.flipped() {
            style.flipped()
        } else {
            style
        }
    }

    /// Follow the light around the device; returns the backlight percent
    /// that suits it, for a rider who asked for that. `level` is the rider's
    /// own brightness, which stands in without a sensor.
    pub(super) fn follow_light(
        &mut self,
        light: Observation<Light>,
        level: u8,
        now: u64,
    ) -> Option<u8> {
        let style = self.style();
        let percent = self.surroundings.step(light, &CURVE, level, now);
        if self.style() != style {
            self.display.redraw();
        }
        self.follows_light().then_some(percent)
    }

    fn follows_light(&self) -> bool {
        self.preferences.options.looks.auto_brightness
    }

    /// The backlight percent in force, and whether it follows the light.
    pub(super) fn level(&self) -> (u8, bool) {
        let own = self.preferences.display.brightness;
        match self.surroundings.percent() {
            Some(percent) if self.follows_light() => (percent, true),
            _ => (own, self.follows_light()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_byte_from_before_a_choice_existed_keeps_its_meaning() {
        assert_eq!(Looks::from_byte(0), Some(Looks::new()));
        let day = Looks {
            theme: Theme::Day,
            ..Looks::new()
        };
        assert_eq!(Looks::from_byte(1), Some(day));
        for mode in 0..2 {
            let mode = DisplayMode::from_byte(mode).unwrap();
            assert_eq!(
                from_mode_byte(mode.byte()),
                Some((mode, false, Controls::default()))
            );
        }
    }

    #[test]
    fn every_byte_decodes_to_what_encodes_to_it_or_to_nothing() {
        let (mut looks, mut modes) = (0, 0);
        for byte in 0..=u8::MAX {
            if let Some(decoded) = Looks::from_byte(byte) {
                assert_eq!(decoded.byte(), byte);
                looks += 1;
            }
            if let Some((mode, strip, controls)) = from_mode_byte(byte) {
                assert_eq!(mode_byte(mode, strip, controls), byte);
                modes += 1;
            }
        }
        assert_eq!((looks, modes), (5 * 2 * 3 * 2 * 2, 32));
    }

    #[test]
    fn auto_shows_night_in_a_tunnel_and_red_only_once_the_dark_lasts() {
        let bases = |theme: Theme| {
            [Place::Unknown, Place::Daylight, Place::Tunnel, Place::Night]
                .map(|place| theme.base(place))
        };
        use Base::{Day, Night, Red};
        assert_eq!(bases(Theme::Auto), [Night, Day, Night, Night]);
        assert_eq!(bases(Theme::AutoRed), [Night, Day, Night, Red]);
        assert_eq!(bases(Theme::Red), [Red; 4]);
    }
}
