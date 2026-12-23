//! Di2 hood buttons as controls. E-Tube puts a hood button on a D-Fly
//! channel, and each channel has one fixed job here, so the rider chooses
//! which button does what in E-Tube rather than on the device:
//!
//! | channel | short | double | long, and while held |
//! | --- | --- | --- | --- |
//! | 1 | next ride page | previous ride page | bell |
//! | 2 | lap | lap | bell |
//! | 3 | bell | bell | bell |
//! | 4 | previous ride page | next ride page | bell |
//!
//! While Tornante asks something or shows a warning, a short press of any channel
//! but the bell's answers that first, always the safe way: keep the ride,
//! stay on, close the message. A hood button never starts, pauses, resumes or
//! ends a ride, and never turns Tornante off.
use super::Runtime;
use super::bell::Bell;
use super::navigation::To;
use crate::screens::workout::Page;
use firmware_services::why;
use tornante_domain::ride::log::Status;
use tornante_domain::sensors::shifting::{ButtonEvent, ButtonKind};
use tornante_draw::chrome::Tone;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Bell,
    Lap,
    NextPage,
    PreviousPage,
}

fn job(event: ButtonEvent) -> Option<Job> {
    use ButtonKind::{Double, Held, LongStart, Release, Short};
    Some(match (event.channel, event.kind) {
        (_, Release) => return None,
        (1..=4, LongStart | Held) | (3, Short | Double) => Job::Bell,
        (1, Short) | (4, Double) => Job::NextPage,
        (1, Double) | (4, Short) => Job::PreviousPage,
        (2, Short | Double) => Job::Lap,
        _ => return None,
    })
}

/// What a hood press answers before it does its own job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prompt {
    /// Turn off? or the idle warning.
    Power,
    EndRide,
    RideDone,
    Warning,
}

impl Runtime {
    /// Act on the hood presses this pass's Di2 pages brought.
    pub(super) fn service_hood(&mut self, now: u64) {
        for event in core::mem::take(&mut self.readings.hood) {
            self.hood_pressed(event, now);
        }
    }

    fn hood_pressed(&mut self, event: ButtonEvent, now: u64) {
        let Some(job) = job(event) else {
            return;
        };
        why!(
            "hood.pressed",
            channel = event.channel,
            kind = event.kind,
            job
        );
        self.power.hood_pressed = true;
        if job == Job::Bell {
            self.ring_bell(Bell::Ring, now);
            return;
        }
        // The terminal or a blank screen has the panel: a press could only
        // change what the rider cannot see.
        if !self.display.is_active() {
            return;
        }
        self.display.redraw();
        if event.kind == ButtonKind::Short
            && let Some(prompt) = self.hood_prompt(now)
        {
            why!("hood.acknowledged", prompt);
            self.acknowledge(prompt, now);
            return;
        }
        if self.hood_prompt(now) == Some(Prompt::Power) || self.sheet_open() {
            return;
        }
        match job {
            Job::Bell => {}
            Job::Lap => self.ride_lap(now),
            Job::NextPage if self.navigation.page() == Page::Ride => self.next_ride_page(),
            Job::PreviousPage if self.navigation.page() == Page::Ride => self.previous_ride_page(),
            Job::NextPage | Job::PreviousPage => {}
        }
    }

    fn hood_prompt(&self, now: u64) -> Option<Prompt> {
        if self.power.view().is_some() {
            return Some(Prompt::Power);
        }
        match self.navigation.page() {
            Page::EndRide => return Some(Prompt::EndRide),
            Page::Done if !self.recorder_busy() => return Some(Prompt::RideDone),
            _ => {}
        }
        // Only the toast in sight: a lap's may cover a warning. One that a
        // lasting state shows is not the navigation's, and closing it would
        // hide the state.
        let shown = self.toast_at(now);
        let warned = (self.navigation.toast_shown()).is_some_and(|(toast, until)| {
            now < until
                && matches!(toast.tone, Tone::Warn | Tone::Alert)
                && shown.is_some_and(|shown| shown.text() == toast.text())
        });
        let riding = matches!(
            self.ride.active().status(),
            Status::Recording | Status::Paused
        );
        (warned && riding).then_some(Prompt::Warning)
    }

    fn acknowledge(&mut self, prompt: Prompt, now: u64) {
        match prompt {
            // The press itself is input, which ends the idle warning.
            Prompt::Power => self.answer_power(false),
            Prompt::EndRide => self.navigation.go(To::Page(Page::Ride)),
            Prompt::RideDone => self.ride_press(device_api::input::Role::Act, false, now, now),
            Prompt::Warning => self.navigation.dismiss_toast(),
        }
    }
}
