//! The looks as data: one `Theme` shape with an instance for each [`Style`]
//! (night, day or red, with more contrast, with a colour-blind palette), and
//! one `LAYOUT` of gaps, radii and faces that all share.
//! A kit tile reads every colour from the theme in force (`Data::theme`)
//! and every gap, radius and face from `LAYOUT`, and never names one
//! itself, so every look runs one code path and solve to the same boxes.
mod dark;
mod layout;
mod light;
mod style;
mod themes;

pub use dark::DARK;
pub use layout::LAYOUT;
pub use light::LIGHT;
pub(crate) use style::COUNT;
pub use style::{Base, Palette, Style};
pub(crate) use themes::build;

use firmware_shell::rendering::font::FaceRole;

/// RGB565 from 8-bit channels.
pub const fn rgb(r: u8, g: u8, b: u8) -> u16 {
    ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3)
}

/// A look's colours by role, RGB565.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Theme {
    pub bg: u16,
    /// Words and plain numbers.
    pub text: u16,
    /// Labels and secondary words.
    pub sub: u16,
    /// Lines between fields and list rows.
    pub rule: u16,
    /// A grouped list's card.
    pub card: u16,
    /// Buttons, and a focused card's inside.
    pub raised: u16,
    /// Unlit segments and dots.
    pub off: u16,
    /// The focus ring.
    pub focus: u16,
    /// Ink on a zone or steepness fill.
    pub on_fill: u16,
    /// Ink on a fill of a state tone, such as a solid button.
    pub on_tone: u16,
    pub speed: u16,
    pub power: u16,
    pub heart: u16,
    pub cadence: u16,
    pub grade: u16,
    /// Live, fixed, go.
    pub good: u16,
    /// Paused, low, finding.
    pub warn: u16,
    /// Recording, danger, failure.
    pub bad: u16,
    pub info: u16,
    /// Zone bars and charts, Z1 to Z7.
    pub zone: [u16; 7],
    /// A field filled with its zone or steepness, under `on_fill` ink.
    pub zone_fill: [u16; 7],
    /// A large number in its zone's colour on the ground.
    pub zone_ink: [u16; 7],
    /// The colours a blended fill passes through from easy to hard, under
    /// `on_fill` ink.
    pub blend: [u16; 7],
}

/// The parts of a zone a blended fill tells apart.
pub const ZONE_PARTS: u32 = 256;

/// What a word, number or mark means, which picks its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tone {
    Text,
    Sub,
    Speed,
    Power,
    Heart,
    Cadence,
    Grade,
    Good,
    Warn,
    Bad,
    Info,
}

impl Theme {
    pub const fn tone(&self, tone: Tone) -> u16 {
        match tone {
            Tone::Text => self.text,
            Tone::Sub => self.sub,
            Tone::Speed => self.speed,
            Tone::Power => self.power,
            Tone::Heart => self.heart,
            Tone::Cadence => self.cadence,
            Tone::Grade => self.grade,
            Tone::Good => self.good,
            Tone::Warn => self.warn,
            Tone::Bad => self.bad,
            Tone::Info => self.info,
        }
    }

    /// The fill of zone `zone`, from 1, of an effort with `zones` zones and
    /// the ink on it; none outside those zones.
    pub const fn fill(&self, zones: u8, zone: u8) -> Option<(u16, u16)> {
        if zone == 0 || zone > zones {
            return None;
        }
        Some((self.zone_fill[zone as usize - 1], self.on_fill))
    }

    /// The fill of a reading `at` this many `ZONE_PARTS` above the start of
    /// Z1, of an effort with `zones` zones, and the ink on it. It moves on
    /// from the middle of one zone to the middle of the next, so it never
    /// steps.
    pub fn blend(&self, zones: u8, at: u32) -> (u16, u16) {
        // Which of the colours stands in the middle of each zone. Five zones
        // pass yellow on the way from green to orange, not the brown between.
        let middles: &[u8] = match zones {
            5 => &[0, 1, 2, 4, 5],
            _ => &[0, 1, 2, 3, 4, 5, 6],
        };
        let past = at.saturating_sub(ZONE_PARTS / 2);
        let last = middles.len() - 1;
        let zone = ((past / ZONE_PARTS) as usize).min(last);
        let [from, to] = [zone, (zone + 1).min(last)].map(|zone| u32::from(middles[zone]));
        let along = from * ZONE_PARTS + (to - from) * (past % ZONE_PARTS);
        let color = (along / ZONE_PARTS) as usize;
        let next = self.blend[(color + 1).min(self.blend.len() - 1)];
        let fill = between(self.blend[color], next, along % ZONE_PARTS);
        (fill, self.on_fill)
    }

    /// The fill of a grade in tenths of a percent, and the ink on it: the
    /// zone fills from Z2 up.
    pub const fn steep(&self, tenths: i32) -> (u16, u16) {
        let band = match tenths {
            ..-15 => 1,
            -15..30 => 2,
            30..60 => 3,
            60..90 => 4,
            90..120 => 5,
            _ => 6,
        };
        (self.zone_fill[band], self.on_fill)
    }

    /// The ink of a large number in zone `zone`, from 1; a reading without
    /// one is as quiet as a label.
    pub const fn ink(&self, zone: Option<u8>) -> u16 {
        match zone {
            Some(zone) if zone > 0 && zone as usize <= self.zone_ink.len() => {
                self.zone_ink[zone as usize - 1]
            }
            _ => self.sub,
        }
    }

    /// The bar colour of zone `zone`, from 1, or the unlit colour.
    pub const fn zone(&self, zone: u8) -> u16 {
        if zone == 0 || zone as usize > self.zone.len() {
            self.off
        } else {
            self.zone[zone as usize - 1]
        }
    }
}

/// The colour `part` of `ZONE_PARTS` of the way between two. The shell's `mix`
/// has 16 levels, which a rider sees as steps on a fill.
fn between(from: u16, to: u16, part: u32) -> u16 {
    let channel = |shift: u16, mask: u16| {
        let [from, to] = [from, to].map(|color| u32::from(color >> shift & mask));
        let sum = from * (ZONE_PARTS - part) + to * part;
        ((sum + ZONE_PARTS / 2) / ZONE_PARTS) as u16
    };
    channel(11, 0x1f) << 11 | channel(5, 0x3f) << 5 | channel(0, 0x1f)
}

/// Gaps, radii and faces both looks share, so a layout solves once.
#[derive(Debug, PartialEq, Eq)]
pub struct Layout {
    pub space: Space,
    pub radius: Radius,
    pub face: Type,
}

/// Gaps in scaled units.
#[derive(Debug, PartialEq, Eq)]
pub struct Space {
    /// A field's or row's inset from its side.
    pub gutter: u8,
    /// A field's inset from its top and bottom.
    pub pad: u8,
    /// Between neighbours in a group.
    pub gap: u8,
    /// Between an icon and its words.
    pub tight: u8,
    /// A rule's thickness.
    pub rule: u8,
    /// The ride pages' top line.
    pub top_line: u8,
    /// The recording dot's diameter.
    pub dot: u8,
    /// A grouped list's row.
    pub row: u8,
    /// A grouped list's row on a page of five facts.
    pub dense_row: u8,
    /// A glance list's row: a name over its state, a reading at the right.
    pub item: u8,
    /// A phone-style page's icon tile or disc.
    pub badge: u8,
    /// A button's height.
    pub button: u8,
    /// A focus ring's width.
    pub ring: u8,
    /// A zone bar's height.
    pub bar: u8,
    /// A thick rule, such as the one between a target's high and low, and
    /// the ring a marker keeps clear around it.
    pub mark: u8,
    /// A target band's track.
    pub track: u8,
    /// A chart's outline, and the ring around its marker.
    pub stroke: u8,
    /// The rider's marker on a chart, across.
    pub marker: u8,
    /// The fewest rows a chart keeps.
    pub chart: u8,
    /// Above a phone-style screen's state disc.
    pub lead: u8,
    /// The small disc beside a title.
    pub small_disc: u8,
}

/// Corner radii in scaled units.
#[derive(Debug, PartialEq, Eq)]
pub struct Radius {
    pub button: u8,
    pub card: u8,
    pub bar: u8,
}

/// The face each kind of text takes.
#[derive(Debug, PartialEq, Eq)]
pub struct Type {
    /// Capital titles over a field, zone tags, the battery.
    pub tag: FaceRole,
    /// The one reading a page is about, such as a workout's power.
    pub hero: FaceRole,
    /// The hero where its own face does not fit, as beside a radar.
    pub hero_narrow: FaceRole,
    /// A ride field's number.
    pub digits: FaceRole,
    /// The % beside `digits`, and a field's look when `digits` does not fit.
    pub digits_small: FaceRole,
    /// A field's number where a chart shares the page.
    pub digits_mid: FaceRole,
    /// The % beside `digits_mid`.
    pub percent_mid: FaceRole,
    /// A chart's summary numbers.
    pub summary: FaceRole,
    /// The top line's time.
    pub line: FaceRole,
    /// A phone-style screen's title.
    pub heading: FaceRole,
    /// List values and button labels.
    pub label: FaceRole,
    /// Subtitles and list labels.
    pub note: FaceRole,
    /// Home's time of day.
    pub clock: FaceRole,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chrome;

    #[test]
    fn night_is_main_s_palette() {
        let t = &DARK;
        assert_eq!(
            [
                t.bg, t.text, t.sub, t.rule, t.card, t.raised, t.off, t.focus
            ],
            [
                chrome::BLACK,
                chrome::WHITE,
                chrome::SECONDARY,
                chrome::PRESSED,
                chrome::CARD,
                chrome::RAISED,
                chrome::TERTIARY,
                chrome::ACCENT
            ]
        );
        assert_eq!(
            [t.speed, t.power, t.heart, t.cadence, t.grade],
            [
                chrome::SPEED,
                chrome::POWER,
                chrome::HEART,
                chrome::CADENCE,
                chrome::GRADE
            ]
        );
        assert_eq!(
            [t.good, t.warn, t.bad, t.info],
            [chrome::GREEN, chrome::AMBER, chrome::RED, chrome::ACCENT]
        );
        assert_eq!(t.zone, chrome::ZONES);
        assert_eq!(t.zone_fill, chrome::ZONES);
    }

    #[test]
    fn day_writes_every_word_black_and_fills_as_bright_as_night() {
        let black = LIGHT.text;
        for tone in [
            Tone::Text,
            Tone::Speed,
            Tone::Power,
            Tone::Heart,
            Tone::Cadence,
            Tone::Grade,
        ] {
            assert_eq!(LIGHT.tone(tone), black, "{tone:?}");
        }
        assert_eq!(LIGHT.on_fill, black);
        assert_eq!(LIGHT.bg, rgb(0xff, 0xff, 0xff));
        assert_eq!(LIGHT.zone_fill, DARK.zone_fill);
    }

    #[test]
    fn steepness_fills_follow_main_s_climb_bands() {
        let band = |tenths| DARK.steep(tenths).0;
        assert_eq!(band(-16), DARK.zone_fill[1]);
        assert_eq!(band(-15), DARK.zone_fill[2]);
        assert_eq!(band(29), DARK.zone_fill[2]);
        assert_eq!(band(30), DARK.zone_fill[3]);
        assert_eq!(band(119), DARK.zone_fill[5]);
        assert_eq!(band(120), DARK.zone_fill[6]);
    }
}
