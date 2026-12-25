//! Every style's theme: `DARK` and `LIGHT`, and what more contrast, the
//! colour-blind palettes and the red look change in them. The tests below
//! hold each to its promise: WCAG contrast ratios, and distances between
//! neighbouring colours as the eyes the palette is for see them.
use super::style::{Base, COUNT, Palette, Style};
use super::{DARK, LIGHT, Theme, rgb};

static THEMES: [Theme; COUNT] = {
    let mut themes = [const { DARK }; COUNT];
    let mut i = 0;
    while i < COUNT {
        themes[i] = build(Style::at(i));
        i += 1;
    }
    themes
};

pub(super) const fn of(index: usize) -> &'static Theme {
    &THEMES[index]
}

const fn hex(color: u32) -> u16 {
    rgb((color >> 16) as u8, (color >> 8) as u8, color as u8)
}

pub(super) const fn zones(colors: [u32; 7]) -> [u16; 7] {
    let mut zones = [0; 7];
    let mut i = 0;
    while i < zones.len() {
        zones[i] = hex(colors[i]);
        i += 1;
    }
    zones
}

/// The hues of one palette on one ground.
struct Hues {
    good: u32,
    warn: u32,
    bad: u32,
    /// Focus and information.
    info: u32,
    zone: [u32; 7],
}

pub(crate) const fn build(style: Style) -> Theme {
    match (style.base(), style.contrast()) {
        (Base::Night, contrast) => night(contrast, style.palette()),
        (Base::Day, contrast) => day(contrast, style.palette()),
        (Base::Red, false) => RED,
        (Base::Red, true) => RED_CONTRAST,
    }
}

const fn night(contrast: bool, palette: Palette) -> Theme {
    let hues = match (contrast, palette) {
        (false, Palette::Standard) => return DARK,
        (false, Palette::RedGreen) => Hues {
            good: 0x56b4ff,
            warn: 0xf0c800,
            bad: 0xff6a2b,
            info: 0x3d8bfd,
            zone: [
                0x8e8e93, 0x3d8bfd, 0x7cc8ff, 0xe6f0ff, 0xf5e04a, 0xe89a00, 0xd95f02,
            ],
        },
        (false, Palette::BlueYellow) => Hues {
            good: 0x3fd9c0,
            warn: 0xffb3c0,
            bad: 0xff4a5e,
            info: 0x1fa79a,
            zone: [
                0x8e8e93, 0x1fa79a, 0x7fe3d4, 0xffffff, 0xffb0c0, 0xff6a78, 0xe0304a,
            ],
        },
        (true, Palette::Standard) => Hues {
            good: 0x3be868,
            warn: 0xffb340,
            bad: 0xff8078,
            info: 0x6ab4ff,
            zone: [
                0xb0b0b6, 0x58a8ff, 0x30d158, 0xffd60a, 0xffa83a, 0xff8078, 0xd59aff,
            ],
        },
        (true, Palette::RedGreen) => Hues {
            good: 0x7cc8ff,
            warn: 0xffe03a,
            bad: 0xff8a50,
            info: 0x6ab4ff,
            zone: [
                0xa8a8ae, 0x5c9dff, 0x9ad6ff, 0xf0f6ff, 0xf8e860, 0xf0a818, 0xf07a28,
            ],
        },
        (true, Palette::BlueYellow) => Hues {
            good: 0x5ce8d2,
            warn: 0xffc8d4,
            bad: 0xff7a88,
            info: 0x30bcae,
            zone: [
                0xa8a8ae, 0x30bcae, 0x96ecdf, 0xffffff, 0xffc0cc, 0xff8a96, 0xff5f72,
            ],
        },
    };
    let zone = zones(hues.zone);
    let ground = if contrast { NIGHT_CONTRAST } else { DARK };
    let blend = match palette {
        Palette::Standard => ground.blend,
        Palette::RedGreen | Palette::BlueYellow => zone,
    };
    Theme {
        focus: hex(hues.info),
        // The palette's state tones are too bright for white words.
        on_tone: DARK.bg,
        speed: match palette {
            Palette::BlueYellow => zone[2],
            Palette::Standard | Palette::RedGreen => ground.speed,
        },
        power: match palette {
            Palette::BlueYellow => zone[4],
            Palette::Standard | Palette::RedGreen => ground.power,
        },
        heart: match palette {
            Palette::Standard => ground.heart,
            Palette::RedGreen | Palette::BlueYellow => hex(hues.bad),
        },
        cadence: hex(hues.good),
        grade: hex(hues.warn),
        good: hex(hues.good),
        warn: hex(hues.warn),
        bad: hex(hues.bad),
        info: hex(hues.info),
        zone,
        zone_fill: zone,
        zone_ink: zone,
        blend,
        ..ground
    }
}

const NIGHT_CONTRAST: Theme = Theme {
    sub: rgb(0xd8, 0xd8, 0xdc),
    rule: rgb(0x90, 0x90, 0x96),
    off: rgb(0x70, 0x70, 0x76),
    card: rgb(0x10, 0x10, 0x12),
    raised: rgb(0x24, 0x24, 0x28),
    speed: rgb(0x80, 0xdc, 0xff),
    heart: rgb(0xff, 0x8c, 0xa4),
    // Apple's colours for its increased contrast.
    blend: zones([
        0x5cb8ff, 0x3bddec, 0x4ad968, 0xfedf43, 0xffa056, 0xff6165, 0xea8dff,
    ]),
    ..DARK
};

/// The day's zones with more contrast, and the ink of its large numbers.
pub(super) const STRONG_ZONES: [u32; 7] = [
    0x5a5a5e, 0x0043a0, 0x00590f, 0x7a5c00, 0x8f4200, 0xa00010, 0x6a2a8c,
];

const fn day(contrast: bool, palette: Palette) -> Theme {
    let hues = match (contrast, palette) {
        (false, Palette::Standard) => return LIGHT,
        (false, Palette::RedGreen) => Hues {
            good: 0x0057b8,
            warn: 0x946a00,
            bad: 0x6e1c00,
            info: 0x0057b8,
            zone: [
                0x8e8e93, 0x6aaef0, 0x2f78d8, 0x0b3c94, 0xe0b000, 0xd07800, 0x9a3c00,
            ],
        },
        (false, Palette::BlueYellow) => Hues {
            good: 0x0b6e64,
            warn: 0xc8385c,
            bad: 0x7a0018,
            info: 0x0b6e64,
            zone: [
                0x8e8e93, 0x3fb8aa, 0x14897d, 0x064f48, 0xf08098, 0xd8304a, 0x8a0f28,
            ],
        },
        (true, Palette::Standard) => Hues {
            good: 0x00590f,
            warn: 0x7a3a00,
            bad: 0xa00010,
            info: 0x0043a0,
            zone: STRONG_ZONES,
        },
        (true, Palette::RedGreen) => Hues {
            good: 0x00418c,
            warn: 0x6a4c00,
            bad: 0x481000,
            info: 0x00418c,
            zone: [
                0x6a6a6e, 0x4a86cc, 0x1f58b0, 0x0a2c70, 0xa87c00, 0x8f4a00, 0x5c2000,
            ],
        },
        (true, Palette::BlueYellow) => Hues {
            good: 0x06544c,
            warn: 0x981c40,
            bad: 0x500010,
            info: 0x06544c,
            zone: [
                0x6a6a6e, 0x1a9184, 0x0b655c, 0x033a35, 0xd0506c, 0xb01832, 0x640818,
            ],
        },
    };
    let zone = zones(hues.zone);
    // Black ink on a fill reads best on the night palette's bright ones.
    let bright = night(contrast, palette);
    let (ground, zone_ink) = if contrast {
        (DAY_CONTRAST, zone)
    } else {
        (LIGHT, day(true, palette).zone)
    };
    Theme {
        focus: hex(hues.info),
        good: hex(hues.good),
        warn: hex(hues.warn),
        bad: hex(hues.bad),
        info: hex(hues.info),
        zone,
        zone_fill: bright.zone_fill,
        zone_ink,
        blend: bright.blend,
        ..ground
    }
}

const DAY_CONTRAST: Theme = Theme {
    sub: rgb(0x1c, 0x1c, 0x1e),
    rule: rgb(0x60, 0x60, 0x66),
    off: rgb(0x8a, 0x8a, 0x90),
    card: rgb(0xff, 0xff, 0xff),
    raised: rgb(0xe5, 0xe5, 0xea),
    ..LIGHT
};

/// Night vision keeps only while no green or blue light reaches the eye, so
/// every colour is a level of the red channel; marks and words, not hues,
/// tell states apart.
const RED: Theme = Theme {
    bg: hex(0),
    text: hex(0xff0000),
    sub: hex(0xd00000),
    rule: hex(0x500000),
    card: hex(0x180000),
    raised: hex(0x300000),
    off: hex(0x580000),
    focus: hex(0xff0000),
    on_fill: hex(0),
    on_tone: hex(0),
    speed: hex(0xff0000),
    power: hex(0xff0000),
    heart: hex(0xff0000),
    cadence: hex(0xff0000),
    grade: hex(0xff0000),
    good: hex(0xd00000),
    warn: hex(0xe80000),
    bad: hex(0xff0000),
    info: hex(0xd00000),
    zone: zones([
        0x580000, 0x740000, 0x900000, 0xac0000, 0xc80000, 0xe40000, 0xff0000,
    ]),
    // Black words need the brightest fill; the zone's number tells which.
    zone_fill: [hex(0xff0000); 7],
    zone_ink: [hex(0xff0000); 7],
    blend: [hex(0xff0000); 7],
};

const RED_CONTRAST: Theme = Theme {
    sub: hex(0xff0000),
    rule: hex(0xa80000),
    off: hex(0x780000),
    card: hex(0),
    raised: hex(0x200000),
    good: hex(0xff0000),
    warn: hex(0xff0000),
    info: hex(0xff0000),
    ..RED
};

#[cfg(test)]
mod tests;
