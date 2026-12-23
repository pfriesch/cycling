//! The styles a rider can pick: a base look, more contrast and a palette
//! for colour-blind eyes, packed in one byte so a view carries it cheaply.
use super::{Theme, themes};

/// The look the screens start from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Base {
    /// White on black.
    #[default]
    Night = 0,
    /// Black on white, for direct sun.
    Day = 1,
    /// Only the panel's red, which leaves eyes adapted to the dark.
    Red = 2,
}

/// The hues that tell zones and states apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Palette {
    #[default]
    Standard = 0,
    /// Blue to orange, for eyes that mix up red and green (protan, deutan).
    RedGreen = 1,
    /// Teal to red, for eyes that mix up blue and yellow (tritan).
    BlueYellow = 2,
}

/// A base, contrast and palette: bits 0–1 the base, 2 more contrast, 3–4
/// the palette. Red has one hue, so it takes no palette.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style(u8);

const CONTRAST: u8 = 1 << 2;
const PALETTE_SHIFT: u8 = 3;

impl Style {
    pub const NIGHT: Self = Self::new(Base::Night, false, Palette::Standard);
    pub const DAY: Self = Self::new(Base::Day, false, Palette::Standard);
    pub const RED: Self = Self::new(Base::Red, false, Palette::Standard);

    /// Every style that differs from the others.
    pub const ALL: [Self; COUNT] = {
        let mut all = [Self::NIGHT; COUNT];
        let mut i = 0;
        while i < COUNT {
            all[i] = Self::at(i);
            i += 1;
        }
        all
    };

    pub const fn new(base: Base, contrast: bool, palette: Palette) -> Self {
        let palette = match base {
            Base::Red => Palette::Standard,
            Base::Night | Base::Day => palette,
        };
        let contrast = if contrast { CONTRAST } else { 0 };
        Self(base as u8 | contrast | (palette as u8) << PALETTE_SHIFT)
    }

    /// Day or night with nothing else chosen.
    #[cfg(any(test, feature = "testing"))]
    pub const fn lit(day: bool) -> Self {
        if day { Self::DAY } else { Self::NIGHT }
    }

    pub const fn base(self) -> Base {
        match self.0 & 3 {
            0 => Base::Night,
            1 => Base::Day,
            _ => Base::Red,
        }
    }

    pub const fn contrast(self) -> bool {
        self.0 & CONTRAST != 0
    }

    pub const fn palette(self) -> Palette {
        match self.0 >> PALETTE_SHIFT {
            0 => Palette::Standard,
            1 => Palette::RedGreen,
            _ => Palette::BlueYellow,
        }
    }

    /// Dark ink on a bright ground.
    pub const fn is_day(self) -> bool {
        matches!(self.base(), Base::Day)
    }

    /// The light look in place of a dark one, and the dark one in place of
    /// the light.
    pub const fn flipped(self) -> Self {
        let base = match self.base() {
            Base::Day => Base::Night,
            Base::Night | Base::Red => Base::Day,
        };
        Self::new(base, self.contrast(), self.palette())
    }

    /// The colours the kit's tiles paint with.
    pub const fn theme(self) -> &'static Theme {
        themes::of(self.index())
    }

    /// Where the style stands in `ALL`: night's six, day's six, red's two.
    pub(crate) const fn index(self) -> usize {
        let contrast = self.contrast() as usize;
        match self.base() {
            Base::Night => contrast * 3 + self.palette() as usize,
            Base::Day => 6 + contrast * 3 + self.palette() as usize,
            Base::Red => 12 + contrast,
        }
    }

    pub(crate) const fn at(index: usize) -> Self {
        let palette = match index % 3 {
            0 => Palette::Standard,
            1 => Palette::RedGreen,
            _ => Palette::BlueYellow,
        };
        match index {
            0..6 => Self::new(Base::Night, index >= 3, palette),
            6..12 => Self::new(Base::Day, index >= 9, palette),
            _ => Self::new(Base::Red, index > 12, Palette::Standard),
        }
    }
}

pub(crate) const COUNT: usize = 14;
