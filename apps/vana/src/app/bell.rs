//! The rider's bell: a plain ring, and phrases of the buzzer's fixed notes
//! for what riders call out. A phrase rings from the Bell page, from
//! `BELL`, from the phone and from any control that calls
//! `Runtime::ring_bell`, and rings with SOUNDS off too: the rider asked.
use super::Runtime;
use super::cues::{Cue, Note};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bell {
    /// The plain bell.
    Ring,
    PassingLeft,
    CarBack,
    Thanks,
    Stopping,
    CoffeeStop,
}

impl Bell {
    /// Every bell, the plain one first, as the Bell page lists them.
    pub const ALL: [Self; 6] = [
        Self::Ring,
        Self::PassingLeft,
        Self::CarBack,
        Self::Thanks,
        Self::Stopping,
        Self::CoffeeStop,
    ];
    #[cfg(test)]
    pub(super) const PHRASES: [Self; 5] = [
        Self::PassingLeft,
        Self::CarBack,
        Self::Thanks,
        Self::Stopping,
        Self::CoffeeStop,
    ];

    pub(super) const fn notes(self) -> &'static [Note] {
        use Note::*;
        match self {
            Self::Ring => &[High, High],
            // The bell everyone knows, twice.
            Self::PassingLeft => &[High, High, Rest, High, High],
            // The longest note, thrice: the one that must carry.
            Self::CarBack => &[Alarm, Alarm, Alarm],
            Self::Thanks => &[Low, High, High],
            // All the way down.
            Self::Stopping => &[High, Middle, Low],
            Self::CoffeeStop => &[Middle, High, Rest, Middle, High],
        }
    }

    /// Its words on the Bell page.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ring => "Ring",
            Self::PassingLeft => "Passing left",
            Self::CarBack => "Car back",
            Self::Thanks => "Thanks",
            Self::Stopping => "Stopping",
            Self::CoffeeStop => "Coffee stop",
        }
    }

    /// Its name in a command and to the phone.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Ring => "RING",
            Self::PassingLeft => "PASSING_LEFT",
            Self::CarBack => "CAR_BACK",
            Self::Thanks => "THANKS",
            Self::Stopping => "STOPPING",
            Self::CoffeeStop => "COFFEE_STOP",
        }
    }

    /// Its cue's name in a trace.
    pub(super) const fn cue_name(self) -> &'static str {
        match self {
            Self::Ring => "bell",
            Self::PassingLeft => "bell_passing_left",
            Self::CarBack => "bell_car_back",
            Self::Thanks => "bell_thanks",
            Self::Stopping => "bell_stopping",
            Self::CoffeeStop => "bell_coffee_stop",
        }
    }

    pub fn named(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|bell| bell.word().eq_ignore_ascii_case(word))
    }
}

impl Runtime {
    /// Ring `bell` now, SOUNDS off or on.
    pub fn ring_bell(&mut self, bell: Bell, now: u64) {
        self.cues.raise(Cue::Bell(bell), false, now);
    }
}
