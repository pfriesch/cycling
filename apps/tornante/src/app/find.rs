//! Find my computer: the phone asks, and the device beeps and flashes its
//! whole screen between the day and night looks at full light, once a
//! second, until a button or a touch says it is found, the bike moves off or
//! `FIND_MS` is over.
//! One flash a second stays well under the three that can harm.
use super::Runtime;
use super::cues::Cue;
use firmware_services::why;
use tornante_domain::ride::log::Status;
use tornante_draw::chrome::{Toast, Tone};

const FIND_MS: u64 = 60_000;
const HOW_TO_STOP: &str = "TAP TO STOP";
/// How long each look shows.
const LOOK_MS: u64 = 500;
/// From one round of beeps to the next.
const BEEP_EVERY_MS: u64 = 3_000;
/// Faster than this, the device is on a bike someone rides.
const RIDING_MM_S: u32 = 1_500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Find {
    #[default]
    Off,
    On {
        since_ms: u64,
        /// Rounds of beeps raised.
        beeps: u64,
        /// The look last drawn.
        look: u64,
    },
}

#[cfg(not(target_os = "none"))]
impl why::State for Find {
    fn fields(&self, out: &mut why::Fields<'_>) {
        out.field("find", self);
    }
}

impl Find {
    pub(super) fn on(self) -> bool {
        self != Self::Off
    }

    /// The look shown is the other one.
    pub(super) fn flipped(self) -> bool {
        matches!(self, Self::On { look, .. } if look % 2 == 1)
    }
}

impl Runtime {
    /// Beep and flash from now; false while the bike is ridden, when it
    /// would only startle the rider.
    pub(super) fn find_start(&mut self, now: u64) -> bool {
        if self.ridden() {
            return false;
        }
        self.find = Find::On {
            since_ms: now,
            beeps: 0,
            look: 0,
        };
        self.say_how_to_stop(now);
        self.display.redraw();
        true
    }

    /// Someone rides the bike. A ride that records without a speed may move.
    fn ridden(&self) -> bool {
        let speed = self.readings.live.speed_mm_s;
        let recording = self.ride.active().status() == Status::Recording;
        let ridden = speed.map_or(recording, |speed| speed > RIDING_MM_S);
        if ridden {
            why!("find.riding", speed, recording, riding = RIDING_MM_S);
        }
        ridden
    }

    fn say_how_to_stop(&mut self, now: u64) {
        let toast = Toast::new(HOW_TO_STOP, Tone::Info);
        self.navigation.show(toast, FIND_MS, now);
    }

    pub(super) fn find_stop(&mut self) {
        if self.find.on() {
            self.find = Find::Off;
            self.cues.quiet(Cue::Find);
            let shown = self.navigation.toast_shown();
            if shown.is_some_and(|(toast, _)| toast.text() == HOW_TO_STOP.as_bytes()) {
                self.navigation.clear_toast();
            }
            self.display.redraw();
        }
    }

    /// The beeps and looks due by `now`.
    pub(super) fn find_step(&mut self, now: u64) {
        if self.find.on() && self.ridden() {
            return self.find_stop();
        }
        let Find::On {
            since_ms,
            beeps,
            look,
        } = &mut self.find
        else {
            return;
        };
        let age = now.saturating_sub(*since_ms);
        if age >= FIND_MS {
            return self.find_stop();
        }
        let shows = age / LOOK_MS;
        if *look != shows {
            *look = shows;
            self.display.redraw();
        }
        let due = age / BEEP_EVERY_MS + 1;
        if *beeps != due {
            *beeps = due;
            self.cues.raise(Cue::Find, false, now);
            if self.navigation.toast_shown().is_none() {
                self.say_how_to_stop(now);
            }
        }
    }
}
