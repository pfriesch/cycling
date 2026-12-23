//! Asking a connected Di2 for its gear counts. It sends them (page 0x11)
//! only when asked, so until they arrive the request goes out every
//! [`COUNTS_REQUEST_EVERY_MS`](tornante_domain::sensors::shifting::COUNTS_REQUEST_EVERY_MS),
//! as the vendor firmware does. A calibration owns the radio's one send while
//! it runs; the request waits for it.
use super::Runtime;
use super::calibration::Phase;
use device_api::ant::{Ant, AntOperation, Error, LinkState, Target};
use firmware_services::why;
use tornante_domain::sensors::ant::device_type;
use tornante_domain::sensors::shifting::COUNTS_REQUEST;

impl Runtime {
    pub(super) fn ask_di2_for_counts(&mut self, ant: &mut impl Ant, now: u64) {
        if matches!(
            self.calibration,
            Phase::Requested { .. } | Phase::Waiting { .. }
        ) {
            return;
        }
        let Some(shifting) = self.readings.shifting(now) else {
            return;
        };
        if !shifting.wants_counts(self.di2_asked_ms, now) {
            return;
        }
        let Some(channel) = ant.channel(device_type::SHIFTING_DI2, now) else {
            return;
        };
        let (Some(identity), LinkState::Connected, false) =
            (channel.selected, channel.link, channel.stale)
        else {
            return;
        };
        let target = Target {
            identity,
            generation: channel.generation,
        };
        let send = AntOperation::Send {
            target,
            data: COUNTS_REQUEST,
        };
        // A busy radio is asked again on the next pass; anything else counts
        // as asked, so a refusing radio hears it once per period at most.
        if ant.request(send, now) != Err(Error::Busy) {
            why!("shifting.counts_asked");
            self.di2_asked_ms = Some(now);
        }
    }
}
