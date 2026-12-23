//! The bar along the top edge, clear of the finger, that fills while one
//! rests on a control to confirm it.
use super::touch::DWELL_STEPS;
use core::ops::Range;
use tornante_draw::chrome::Row;
use tornante_draw::scaled::Scaled;
use tornante_draw::theme::{Style, Theme};

#[derive(Clone, Copy, Hash)]
pub struct Resting {
    steps: u8,
    theme: &'static Theme,
}

const RESTING_UNITS: usize = 5;

impl Resting {
    pub const fn new(steps: u8, style: Style) -> Self {
        Self {
            steps,
            theme: style.theme(),
        }
    }

    pub fn rows(self, at: &Scaled) -> Range<usize> {
        0..at.unit(RESTING_UNITS)
    }

    pub fn color(self, at: &Scaled, x: usize, y: usize) -> Option<u16> {
        if self.steps == 0 || !self.rows(at).contains(&y) {
            return None;
        }
        Some(if x < self.filled(at) {
            self.theme.focus
        } else {
            self.theme.raised
        })
    }

    fn filled(self, at: &Scaled) -> usize {
        at.panel.width * usize::from(self.steps) / usize::from(DWELL_STEPS)
    }

    pub fn paint(self, row: &mut Row, at: &Scaled) {
        let y = row.y();
        for x in [0..self.filled(at), self.filled(at)..at.panel.width] {
            if let Some(color) = self.color(at, x.start, y) {
                row.plain().span(x, color);
            }
        }
    }
}
