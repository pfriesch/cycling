//! What navigation tells the paired phone, so it can speak what the buzzer
//! can only beep: one word per navigation event while the rider navigates by
//! ear, SOUNDS off or on. The phone speaks each it hears.
//!
//! The word is a `u32`: what in bits 0 to 3, in bit 4 whether it is still
//! ahead, the metres in bits 8 to 23, and in bits 24 to 31 a count, so two
//! events alike in a row are two words. Zero is no event. The phone reads it in
//! `Voice` of `apps/companion/modules/apple/TornanteLink.swift`.
use device_api::server::Server;
use tornante_domain::ride::course::nav::{Glyph, Navigation, Told};

const AHEAD: u32 = 1 << 4;
const METRES_SHIFT: u32 = 8;
const COUNT_SHIFT: u32 = 24;

#[derive(Clone, Copy)]
enum What {
    Left = 1,
    Right,
    SharpLeft,
    SharpRight,
    UTurn,
    OffCourse,
    OnCourse,
    Arrived,
}

pub(super) struct Guide {
    count: u8,
    /// Not yet handed to the device.
    waiting: Option<u32>,
}

state!(Guide { count, waiting });

impl Guide {
    pub(super) const fn new() -> Self {
        Self {
            count: 0,
            waiting: None,
        }
    }

    /// A navigation event: the turn it is about, or off course the metres
    /// `back`. A newer event replaces one that waits.
    pub(super) fn tell(&mut self, event: Navigation, told: Option<Told>, back: u32) {
        let turn = told.and_then(|told| {
            let what = match told.glyph {
                Glyph::Left => What::Left,
                Glyph::Right => What::Right,
                Glyph::SharpLeft => What::SharpLeft,
                Glyph::SharpRight => What::SharpRight,
                Glyph::UTurn => What::UTurn,
                Glyph::Finish => return None,
            };
            Some((what as u32, told.ahead_mm / 1_000))
        });
        let (what, metres) = match (event, turn) {
            (Navigation::TurnSoon, Some((what, metres))) => (what | AHEAD, metres),
            (Navigation::TurnNow, Some(turn)) => turn,
            (Navigation::TurnSoon | Navigation::TurnNow, None) => return,
            (Navigation::OffCourse, _) => (What::OffCourse as u32, back),
            (Navigation::OnCourse, _) => (What::OnCourse as u32, 0),
            (Navigation::Arrived, _) => (What::Arrived as u32, 0),
        };
        self.count = self.count.wrapping_add(1);
        self.waiting = Some(
            what | metres.min(u32::from(u16::MAX)) << METRES_SHIFT
                | u32::from(self.count) << COUNT_SHIFT,
        );
    }

    /// Hand the device what waits, for a phone that is `paired`.
    pub(super) fn serve(&mut self, server: &mut impl Server, paired: bool) {
        if let Some(word) = self.waiting.take()
            && paired
        {
            server.guide(word);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(event: Navigation, told: Option<Told>, back: u32) -> Option<u32> {
        let mut guide = Guide::new();
        guide.tell(event, told, back);
        guide.waiting
    }

    #[test]
    fn a_word_says_what_how_far_and_which_event_it_is() {
        let left = Told {
            glyph: Glyph::SharpLeft,
            ahead_mm: 297_400,
        };
        let soon = word(Navigation::TurnSoon, Some(left), 0);
        assert_eq!(soon, Some(0x0101_2913), "sharp left, 297 m ahead");
        let now = word(Navigation::TurnNow, Some(left), 0);
        assert_eq!(now, Some(0x0101_2903));
        assert_eq!(word(Navigation::OffCourse, None, 120), Some(0x0100_7806));
        let far = word(Navigation::OffCourse, None, 90_000);
        assert_eq!(far, Some(0x01FF_FF06), "never into the count");
        assert_eq!(word(Navigation::OnCourse, None, 0), Some(0x0100_0007));
        assert_eq!(word(Navigation::Arrived, None, 0), Some(0x0100_0008));
        assert_eq!(word(Navigation::TurnNow, None, 0), None);
    }

    #[test]
    fn the_same_event_twice_is_two_words() {
        let mut guide = Guide::new();
        guide.tell(Navigation::OffCourse, None, 120);
        let first = guide.waiting;
        guide.tell(Navigation::OffCourse, None, 120);
        assert_ne!(guide.waiting, first);
    }
}
