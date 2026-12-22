//! The shift coach on the ride: what it reads, and its toast.
use super::Runtime;
use super::presentation::TOAST_MS;
use crate::screens::workout::Page;
use firmware_services::why;
use vana_domain::ride::log::{Sample, Status};
use vana_domain::ride::shift_coach::{Seen, Teeth};
use vana_draw::chrome::{Toast, Tone};

impl Runtime {
    pub(super) fn coach_shifting(&mut self, sample: &Sample, now: u64) {
        let options = &self.preferences.options;
        let seen = Seen {
            gears: sample.gears,
            cadence_tenths: sample.cadence_tenths,
            power_watts: self.readings.power_3s_watts,
            grade_tenths: sample.gradient_tenths,
            ftp_watts: self.preferences.profile.ftp_watts,
            teeth: Teeth {
                front: options.drivetrain.front(),
                rear: options.drivetrain.rear(),
            },
        };
        let Some(advice) = self.shift_coach.observe(&seen, now) else {
            return;
        };
        why!("coach.advice", advice);
        // The coach is the least urgent voice: it waits for no toast and
        // replaces none.
        let shows = options.shift_coach
            && self.ride.active().status() == Status::Recording
            && self.navigation.page() == Page::Ride
            && self.toast_at(now).is_none();
        if shows {
            self.navigation
                .show(Toast::new(advice.text(), Tone::Info), TOAST_MS, now);
            self.display.redraw();
        }
    }
}
