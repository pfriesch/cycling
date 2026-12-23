//! The Di2 battery log on the device: read once the card is ready, grown from
//! each fresh Di2 percentage, and written between rides.
//!
//! Like the battery log, a ride's own writes go first, so nothing is written
//! while a ride is open or settling.
use super::Runtime;
use super::power::Sheet;
use device_api::ant::Identity;
use device_api::bulk::ReadWrite;
use firmware_services::why;
use tornante_domain::kept::shift_battery::{self, Known, Watch};
use tornante_domain::kept::{RETRY_MS, StoreError};
use tornante_domain::sensors::saved::SAVED_CAPACITY;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum File {
    Unread,
    Ours,
    /// Of another version, or on a card without a file store: never written.
    Closed,
}

pub(super) struct ShiftBattery {
    watch: Watch,
    file: File,
    retry_at: u64,
    /// Forgets asked before the file was read, applied once it loads.
    pending: heapless::Vec<Identity, SAVED_CAPACITY>,
}

impl ShiftBattery {
    pub(super) const fn new() -> Self {
        Self {
            watch: Watch::new(),
            file: File::Unread,
            retry_at: 0,
            pending: heapless::Vec::new(),
        }
    }

    pub(super) fn known(&self, peer: Identity) -> Option<Known> {
        self.watch.known(peer)
    }

    pub(super) fn forget(&mut self, peer: Identity) {
        if self.file == File::Unread {
            if !self.pending.contains(&peer) {
                let _ = self.pending.push(peer);
            }
            return;
        }
        self.watch.forget(peer);
    }
}

impl Runtime {
    /// Grow the Di2 log by a fresh percentage from the Di2 that sent it. Until
    /// the file was read the report would start a log of its own, so it waits.
    pub(super) fn log_shift_battery(&mut self, utc_ms: Option<u64>, now: u64) {
        let Some((peer, percent)) = self.readings.di2_battery(now) else {
            return;
        };
        // A forgotten Di2's last report stays fresh for a moment.
        if self.shift_battery.file == File::Unread || !self.preferences.sensors.contains(peer) {
            return;
        }
        let utc_s = utc_ms.and_then(|ms| u32::try_from(ms / 1000).ok());
        self.shift_battery.watch.observe(peer, percent, utc_s, now);
    }

    pub(super) fn service_shift_battery(&mut self, media: &mut impl ReadWrite, now: u64) {
        let busy = self.recorder_busy();
        // The last chance: `due` is the pass in which storage closes.
        let turning_off = matches!(self.power.sheet, Sheet::TurningOff { due: false, .. });
        let kept = &mut self.shift_battery;
        if busy || now < kept.retry_at {
            return;
        }
        let mut failed = None;
        if kept.file == File::Unread {
            match shift_battery::load(media) {
                Ok(log) => {
                    if let Some(log) = log {
                        kept.watch.restore(log);
                    }
                    while let Some(peer) = kept.pending.pop() {
                        kept.watch.forget(peer);
                    }
                    kept.file = File::Ours;
                }
                Err(StoreError::Damaged) => {
                    log::warn!(target: "sdk.shift", "log damaged; starting a new one");
                    kept.pending.clear();
                    kept.file = File::Ours;
                }
                Err(error) => failed = Some(error),
            }
        }
        if failed.is_none()
            && kept.file == File::Ours
            && (kept.watch.dirty() || turning_off && kept.watch.changed())
        {
            failed = match shift_battery::save(media, kept.watch.log()) {
                Ok(()) => {
                    kept.watch.saved();
                    None
                }
                Err(error) => Some(error),
            };
        }
        let Some(error) = failed else {
            return;
        };
        // No card is a state, not an event: it would fill the trace.
        if error != StoreError::Unavailable {
            why!("shift.battery_failed", error);
        }
        kept.retry_at = now.saturating_add(RETRY_MS);
        if error == StoreError::Foreign {
            log::warn!(target: "sdk.shift", "log is of another version; left alone");
            kept.pending.clear();
            kept.file = File::Closed;
        }
    }
}
