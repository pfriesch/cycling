//! The looks: screens paint their chrome with the one dark palette, and in
//! every style but night each palette colour goes through a map as it is
//! painted.
use super::chrome::{
    ACCENT, AMBER, BLACK, CARD, CASING, GREEN, HEART, MUTED, POWER, PRESSED, RAISED, RED, RIDDEN,
    SECONDARY, SIGN_ARRIVED, SIGN_OFF, SIGN_TURN, SPEED, TERTIARY, WHITE, ZONES, rgb,
};
use super::theme::{Base, COUNT, Style, build};
use firmware_shell::rendering::row::Look;

/// How chrome painted in the dark palette shows in `style`. Night paints it
/// as it is and day through `light`; every other style gives each palette
/// colour the theme's colour for its role, and works out the rest.
pub const fn look(style: Style) -> Look {
    match style.index() {
        NIGHT => Look::PLAIN,
        1 => Look::new(styled::<1>),
        2 => Look::new(styled::<2>),
        3 => Look::new(styled::<3>),
        4 => Look::new(styled::<4>),
        5 => Look::new(styled::<5>),
        DAY => Look::new(light),
        7 => Look::new(styled::<7>),
        8 => Look::new(styled::<8>),
        9 => Look::new(styled::<9>),
        10 => Look::new(styled::<10>),
        11 => Look::new(styled::<11>),
        12 => Look::new(styled::<12>),
        _ => Look::new(styled::<13>),
    }
}

const NIGHT: usize = Style::NIGHT.index();
const DAY: usize = Style::DAY.index();
const _: () = assert!(COUNT == 14);

/// How the course sign shows in `style`. Its fills and white words read on
/// any ground, so most styles leave it alone.
pub const fn sign(style: Style) -> Look {
    match (style.base(), style.contrast()) {
        (Base::Red, _) => Look::new(red_sign),
        (_, true) => Look::new(strong_sign),
        (_, false) => Look::PLAIN,
    }
}

fn red_sign(pixel: u16) -> u16 {
    match pixel {
        BLACK => BLACK,
        WHITE | MUTED => rgb(0xff, 0, 0),
        _ => rgb(0x38, 0, 0),
    }
}

/// The fills dark enough for 7:1 under white words.
fn strong_sign(pixel: u16) -> u16 {
    match pixel {
        SIGN_TURN => rgb(0x08, 0x4c, 0xa8),
        SIGN_OFF => rgb(0x80, 0x44, 0x00),
        SIGN_ARRIVED => rgb(0x0a, 0x5c, 0x26),
        MUTED => WHITE,
        _ => pixel,
    }
}

fn styled<const STYLE: usize>(pixel: u16) -> u16 {
    let (known, shown) = Styled::<STYLE>::KNOWN[slot(pixel)];
    if known == pixel {
        shown
    } else {
        other(Style::at(STYLE), pixel)
    }
}

struct Styled<const STYLE: usize>;

impl<const STYLE: usize> Styled<STYLE> {
    const KNOWN: &'static [(u16, u16); SLOTS] = &known(Style::at(STYLE));
}

/// The palette colour `pixel` in `style`: its role's colour in the theme.
const fn role(style: Style, pixel: u16) -> u16 {
    let theme = build(style);
    match pixel {
        BLACK => theme.bg,
        WHITE => theme.text,
        SECONDARY | MUTED => theme.sub,
        TERTIARY => theme.off,
        CARD => theme.card,
        RAISED => theme.raised,
        PRESSED => theme.rule,
        ACCENT => theme.focus,
        GREEN => theme.good,
        AMBER => theme.warn,
        RED => theme.bad,
        SPEED => theme.speed,
        POWER => theme.power,
        HEART => theme.heart,
        Z7 => theme.zone[6],
        _ => other(style, pixel),
    }
}

const Z7: u16 = ZONES[6];

/// A colour outside the palette, such as the map's ground and roads.
const fn other(style: Style, pixel: u16) -> u16 {
    let pixel = if style.contrast() {
        stretch(pixel)
    } else {
        pixel
    };
    match style.base() {
        Base::Night => pixel,
        Base::Day => shade(pixel),
        Base::Red => {
            let luma = luma(pixel);
            rgb(clamp(min(255, luma + luma / 2)), 0, 0)
        }
    }
}

/// `pixel` further from the ground: the darkest greys go black and the rest
/// get twice as bright.
const fn stretch(pixel: u16) -> u16 {
    let (r, g, b) = channels(pixel);
    if luma(pixel) < 0x18 {
        return BLACK;
    }
    rgb(clamp(2 * r), clamp(2 * g), clamp(2 * b))
}

const fn channels(pixel: u16) -> (i32, i32, i32) {
    let (r, g, b) = (
        (pixel >> 11) as i32,
        (pixel >> 5 & 0x3f) as i32,
        (pixel & 0x1f) as i32,
    );
    (r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2)
}

/// Weighted brightness, 0 to 255.
const fn luma(pixel: u16) -> i32 {
    let (r, g, b) = channels(pixel);
    (2 * r + 5 * g + b) / 8
}

/// The most a saturated colour's luma may be on the light background, about
/// 4:1 against white.
const INK_LUMA: i32 = 90;

/// `pixel` with its luminance inverted and its hue kept: greys swap ends
/// (black and white trade places) and bright colours turn dark enough to read
/// on white. Mid-bright colours (red, heart pink, accent blue) barely move
/// under a plain inversion, so a saturated colour is also pulled down to
/// `INK_LUMA`, in proportion to its chroma so anti-aliased edges, which blend
/// towards grey, stay continuous.
pub fn light(pixel: u16) -> u16 {
    let (known, shown) = KNOWN[slot(pixel)];
    if known == pixel { shown } else { shade(pixel) }
}

/// The colours paints map, several times a row: each keeps a slot of its
/// own in `KNOWN`, so `light` answers it without working it out.
const PALETTE: [u16; 18] = [
    BLACK, WHITE, SECONDARY, MUTED, TERTIARY, CARD, RAISED, PRESSED, ACCENT, GREEN, AMBER, RED,
    SPEED, POWER, HEART, ZONES[6], RIDDEN, CASING,
];

/// A colour and its answer in each slot: the palette's, and in the slots
/// it leaves free colours of their own, so whatever a slot holds is right
/// and a colour that finds another there is worked out instead.
const KNOWN: [(u16, u16); SLOTS] = known(Style::DAY);

const fn known(style: Style) -> [(u16, u16); SLOTS] {
    let day = style.index() == DAY;
    let mut known = [(0, 0); SLOTS];
    let mut i = 0;
    while i < SLOTS {
        let free = (i << 1) as u16;
        known[i] = (free, other(style, free));
        i += 1;
    }
    let mut i = 0;
    while i < PALETTE.len() {
        let color = PALETTE[i];
        let shown = if day {
            shade(color)
        } else {
            role(style, color)
        };
        known[slot(color)] = (color, shown);
        i += 1;
    }
    known
}

const SLOTS: usize = 64;

const fn slot(pixel: u16) -> usize {
    (pixel >> 1) as usize % SLOTS
}

const fn shade(pixel: u16) -> u16 {
    let (r, g, b) = channels(pixel);
    let luma = luma(pixel);
    let mut target = 255 - luma;
    if target > INK_LUMA {
        let chroma = max(r, max(g, b)) - min(r, min(g, b));
        let excess = target - INK_LUMA;
        target -= min(excess, excess * chroma / 128);
    }
    let shift = target - luma;
    rgb(clamp(r + shift), clamp(g + shift), clamp(b + shift))
}

const fn max(a: i32, b: i32) -> i32 {
    if a > b { a } else { b }
}

const fn min(a: i32, b: i32) -> i32 {
    if a < b { a } else { b }
}

const fn clamp(channel: i32) -> u8 {
    if channel < 0 {
        0
    } else if channel > 255 {
        255
    } else {
        channel as u8
    }
}

#[cfg(test)]
mod tests {
    use super::super::chrome::*;
    use super::*;

    #[test]
    fn every_colour_gets_the_answer_it_would_without_the_slots() {
        for pixel in 0..=u16::MAX {
            assert_eq!(light(pixel), shade(pixel), "{pixel:04x}");
        }
    }

    #[test]
    fn each_palette_colour_keeps_a_slot_of_its_own() {
        for color in PALETTE {
            assert_eq!(KNOWN[slot(color)].0, color, "{color:04x} shares a slot");
        }
    }

    /// Every colour as `style` shows it.
    fn shown(style: Style, color: u16) -> u16 {
        look(style).ink(color).0
    }

    #[test]
    fn chrome_takes_its_role_s_colour_from_the_theme() {
        for style in Style::ALL {
            if [Style::NIGHT, Style::DAY].contains(&style) {
                continue;
            }
            let theme = style.theme();
            for (color, want) in [
                (BLACK, theme.bg),
                (WHITE, theme.text),
                (SECONDARY, theme.sub),
                (CARD, theme.card),
                (ACCENT, theme.focus),
                (GREEN, theme.good),
                (AMBER, theme.warn),
                (RED, theme.bad),
                (HEART, theme.heart),
                (ZONES[6], theme.zone[6]),
            ] {
                assert_eq!(shown(style, color), want, "{style:?} {color:04x}");
            }
        }
        assert_eq!(shown(Style::NIGHT, AMBER), AMBER);
        assert_eq!(shown(Style::DAY, AMBER), light(AMBER));
    }

    #[test]
    fn the_red_look_shows_only_red_whatever_is_painted() {
        for contrast in [false, true] {
            let style = Style::new(Base::Red, contrast, crate::theme::Palette::Standard);
            for pixel in 0..=u16::MAX {
                assert_eq!(shown(style, pixel) & 0x07ff, 0, "{pixel:04x}");
                assert_eq!(sign(style).ink(pixel).0 & 0x07ff, 0, "{pixel:04x}");
            }
        }
    }

    #[test]
    fn black_and_white_trade_places() {
        assert_eq!(light(BLACK), WHITE);
        assert_eq!(light(WHITE), BLACK);
    }

    #[test]
    fn greys_invert_and_keep_their_order() {
        let greys = [TERTIARY, SECONDARY, MUTED, CARD, RAISED];
        for grey in greys {
            let (r, g, b) = channels(light(grey));
            assert!(
                r.abs_diff(g) <= 12 && g.abs_diff(b) <= 12,
                "{grey:04x} stays grey"
            );
            assert!(luma(light(grey)).abs_diff(255 - luma(grey)) <= 4);
        }
        assert!(luma(light(CARD)) > luma(light(RAISED)));
        assert!(luma(light(TERTIARY)) > luma(light(SECONDARY)));
    }

    #[test]
    fn every_colour_reads_on_the_light_background() {
        let colours = [
            ACCENT, GREEN, AMBER, RED, SPEED, POWER, HEART, CADENCE, GRADE,
        ]
        .into_iter()
        // Z1 is SECONDARY, a grey.
        .chain(ZONES.into_iter().skip(1));
        for colour in colours {
            let mapped = light(colour);
            assert!(luma(mapped) <= 100, "{colour:04x} maps to {mapped:04x}");
            assert_ne!(mapped, light(BLACK));
        }
    }
}
