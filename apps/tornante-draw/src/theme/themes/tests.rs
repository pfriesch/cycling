use super::super::{Base, Palette, Style, Theme, Tone, ZONE_PARTS};
use super::*;

const TONES: [Tone; 11] = [
    Tone::Text,
    Tone::Sub,
    Tone::Speed,
    Tone::Power,
    Tone::Heart,
    Tone::Cadence,
    Tone::Grade,
    Tone::Good,
    Tone::Warn,
    Tone::Bad,
    Tone::Info,
];

type Rgb = [f64; 3];

/// Linear light of a panel colour's channels.
fn linear(color: u16) -> Rgb {
    let channel = |value: u16, most: f64| {
        let c = f64::from(value) / most;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    [
        channel(color >> 11, 31.0),
        channel(color >> 5 & 0x3f, 63.0),
        channel(color & 0x1f, 31.0),
    ]
}

/// The WCAG 2 contrast ratio of two colours.
fn ratio(a: u16, b: u16) -> f64 {
    let luminance = |color| {
        let [r, g, b] = linear(color);
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    };
    let (a, b) = (luminance(a), luminance(b));
    a.max(b) / a.min(b)
}

/// How a dichromat sees linear light: Machado, Oliveira and Fernandes 2009,
/// at full severity.
type Eye = [[f64; 3]; 3];
const PROTAN: Eye = [
    [0.152286, 1.052583, -0.204868],
    [0.114503, 0.786281, 0.099216],
    [-0.003882, -0.048116, 1.051998],
];
const DEUTAN: Eye = [
    [0.367322, 0.860646, -0.227968],
    [0.280085, 0.672501, 0.047413],
    [-0.011820, 0.042940, 0.968881],
];
const TRITAN: Eye = [
    [1.255528, -0.076749, -0.178779],
    [-0.078411, 0.930809, 0.147602],
    [0.004733, 0.691367, 0.303900],
];

fn oklab([r, g, b]: Rgb) -> Rgb {
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

/// How far apart `eye` sees two colours: 100 is black to white.
fn apart(eye: &Eye, a: u16, b: u16) -> f64 {
    let seen = |color| {
        let light = linear(color);
        oklab(eye.map(|row| {
            let sum: f64 = row.iter().zip(light).map(|(k, c)| k * c).sum();
            sum.clamp(0.0, 1.0)
        }))
    };
    let (a, b) = (seen(a), seen(b));
    let square: f64 = a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum();
    100.0 * square.sqrt()
}

fn eyes(palette: Palette) -> &'static [Eye] {
    match palette {
        Palette::Standard => &[],
        Palette::RedGreen => &[PROTAN, DEUTAN],
        Palette::BlueYellow => &[TRITAN],
    }
}

#[test]
fn a_style_keeps_what_it_was_made_of() {
    for base in [Base::Night, Base::Day, Base::Red] {
        for contrast in [false, true] {
            for palette in [Palette::Standard, Palette::RedGreen, Palette::BlueYellow] {
                let style = Style::new(base, contrast, palette);
                assert_eq!((style.base(), style.contrast()), (base, contrast));
                let kept = if base == Base::Red {
                    Palette::Standard
                } else {
                    palette
                };
                assert_eq!(style.palette(), kept);
                assert_eq!(Style::at(style.index()), style);
            }
        }
    }
    assert_eq!(Style::default(), Style::NIGHT);
    assert_eq!(Style::NIGHT.theme(), &DARK);
    assert_eq!(Style::DAY.theme(), &LIGHT);
}

/// Every place a reading takes on a scale of five zones and of seven.
fn blends() -> impl Iterator<Item = (u8, u32)> {
    [5u8, 7]
        .into_iter()
        .flat_map(|zones| (0..=u32::from(zones) * ZONE_PARTS).map(move |at| (zones, at)))
}

#[test]
fn the_blend_s_colours_stand_well_apart() {
    const FULL: Eye = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for theme in [&DARK, &LIGHT] {
        for pair in theme.blend.windows(2) {
            let got = apart(&FULL, pair[0], pair[1]);
            assert!(got >= 17.0, "{got:.1} between {pair:04x?}");
        }
    }
}

#[test]
fn a_blended_fill_never_steps_and_is_pure_in_the_middle_of_a_zone() {
    for style in Style::ALL {
        let theme = style.theme();
        let mut last = None;
        for (zones, at) in blends() {
            let fill = theme.blend(zones, at).0;
            let channels = [fill >> 11, fill >> 5 & 0x3f, fill & 0x1f];
            if let Some(before) = last.replace(channels).filter(|_| at > 0) {
                for (a, b) in channels.into_iter().zip(before) {
                    assert!(a.abs_diff(b) <= 1, "{style:?} {zones} at {at}");
                }
            }
        }
        let middle = |zone: u32| (zone - 1) * ZONE_PARTS + ZONE_PARTS / 2;
        let power = [1, 2, 3, 4, 5, 6, 7].map(|zone| theme.blend(7, middle(zone)).0);
        assert_eq!(power, theme.blend);
        let heart = [1, 2, 3, 4, 5].map(|zone| theme.blend(5, middle(zone)).0);
        assert_eq!(heart, [0, 1, 2, 4, 5].map(|color| theme.blend[color]));
        for (zones, hardest) in [(5, 5), (7, 6)] {
            assert_eq!(theme.blend(zones, 0).0, theme.blend[0]);
            let over = theme.blend(zones, 9 * ZONE_PARTS).0;
            assert_eq!(over, theme.blend[hardest]);
        }
    }
}

#[test]
fn every_style_s_words_read_on_its_ground() {
    for style in Style::ALL {
        let theme = style.theme();
        // Pure red on black tops out at 5.25:1.
        let (least, secondary) = match (style.base(), style.contrast()) {
            (Base::Red, false) => (3.5, 3.5),
            (Base::Red, true) => (5.0, 5.0),
            (_, true) => (7.0, 7.0),
            (_, false) => (4.0, 4.0),
        };
        for tone in TONES {
            let least = if tone == Tone::Sub { secondary } else { least };
            let got = ratio(theme.tone(tone), theme.bg);
            assert!(got >= least, "{style:?} {tone:?}: {got:.2} on the ground");
        }
        for fill in theme.zone_fill {
            let got = ratio(theme.on_fill, fill);
            let least = if style.contrast() && style.base() != Base::Red {
                7.0
            } else {
                4.5
            };
            assert!(got >= least, "{style:?}: {got:.2} on fill {fill:04x}");
        }
        for (zones, at) in blends() {
            let (fill, ink) = theme.blend(zones, at);
            let got = ratio(ink, fill);
            let least = if style.contrast() && style.base() != Base::Red {
                7.0
            } else {
                4.5
            };
            assert!(got >= least, "{style:?}: {got:.2} on blend {fill:04x}");
        }
        for ink in theme.zone_ink {
            let got = ratio(ink, theme.bg);
            assert!(got >= 3.5, "{style:?}: {got:.2} in ink {ink:04x}");
        }
    }
}

#[test]
fn more_contrast_draws_its_lines_and_unlit_marks_stronger() {
    for style in Style::ALL.into_iter().filter(|style| style.contrast()) {
        let plain = Style::new(style.base(), false, style.palette()).theme();
        let theme = style.theme();
        let pairs: [fn(&Theme) -> u16; 3] = [|t| t.sub, |t| t.rule, |t| t.off];
        for role in pairs {
            let (more, less) = (ratio(role(theme), theme.bg), ratio(role(plain), plain.bg));
            assert!(more > less, "{style:?}: {more:.2} over {less:.2}");
        }
    }
}

/// A just noticeable difference is about 2 on this scale; the standard
/// palette's Z4 and Z3 are 8 apart to a protan, its good and warn 6.
#[test]
fn the_safe_palettes_stay_apart_to_the_eyes_they_are_for() {
    for style in Style::ALL {
        for eye in eyes(style.palette()) {
            let theme = style.theme();
            for zones in [theme.zone, theme.zone_fill, theme.zone_ink] {
                for pair in zones.windows(2) {
                    let got = apart(eye, pair[0], pair[1]);
                    assert!(
                        got >= 7.0,
                        "{style:?}: zones {pair:04x?} are {got:.1} apart"
                    );
                }
            }
            for (a, b) in [
                (theme.good, theme.warn),
                (theme.warn, theme.bad),
                (theme.good, theme.bad),
            ] {
                let got = apart(eye, a, b);
                assert!(got >= 12.0, "{style:?}: {a:04x} {b:04x} are {got:.1} apart");
            }
        }
    }
}

#[test]
fn red_lights_no_green_or_blue() {
    for contrast in [false, true] {
        let theme = Style::new(Base::Red, contrast, Palette::Standard).theme();
        let fixed = [
            theme.bg,
            theme.rule,
            theme.card,
            theme.raised,
            theme.off,
            theme.focus,
            theme.on_fill,
            theme.on_tone,
        ];
        for color in TONES
            .map(|tone| theme.tone(tone))
            .into_iter()
            .chain(fixed)
            .chain(theme.zone)
            .chain(theme.zone_fill)
            .chain(theme.zone_ink)
        {
            assert_eq!(color & 0x07ff, 0, "{color:04x}");
        }
        assert!(
            theme.zone.windows(2).all(|pair| pair[0] < pair[1]),
            "harder zones are brighter"
        );
    }
}
