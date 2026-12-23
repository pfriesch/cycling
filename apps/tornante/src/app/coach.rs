//! The shift coach on the ride: what it reads, and its toast.
use super::Runtime;
use super::presentation::TOAST_MS;
use crate::screens::workout::Page;
use firmware_services::why;
use tornante_domain::ride::log::{Sample, Status};
use tornante_domain::ride::shift_coach::{Seen, Teeth};
use tornante_draw::chrome::{Toast, Tone};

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
        // The coach is the least urgent voice: it waits for every toast and
        // for the ride page.
        let shows = options.shift_coach
            && self.ride.active().status() == Status::Recording
            && self.navigation.page() == Page::Ride
            && self.toast_at(now).is_none();
        if shows {
            why!("coach.told", advice);
            self.shift_coach.told(now);
            self.navigation
                .show(Toast::new(advice.text(), Tone::Info), TOAST_MS, now);
            self.display.redraw();
        }
    }
}
