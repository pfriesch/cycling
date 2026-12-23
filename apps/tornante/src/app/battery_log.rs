//! The battery log on the device: read once the card is ready, grown from
//! each battery report, and written between rides.
//!
//! A ride's own writes go first, so nothing is written while a ride is open
//! or settling; a drain that spans a ride waits in RAM and is written after
//! it.
use super::Runtime;
use super::power::Sheet;
use core::fmt::Write;
use device_api::bulk::ReadWrite;
use device_api::observation::Observation;
use firmware_services::why;
use tornante_domain::kept::battery_log::{self, Kind, Report, Watch};
use tornante_domain::kept::{RETRY_MS, StoreError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum File {
    Unread,
    Ours,
    /// Of another version, or on a card without a file store: never written.
    Closed,
}

pub(super) struct BatteryLog {
    watch: Watch,
    file: File,
    retry_at: u64,
}

impl BatteryLog {
    pub(super) const fn new() -> Self {
        Self {
            watch: Watch::new(),
            file: File::Unread,
            retry_at: 0,
        }
    }

    pub(super) const fn log(&self) -> &battery_log::Log {
        self.watch.log()
    }
}

impl Runtime {
    /// Grow the log by a fresh battery report. Until the file was read the
    /// report would start a log of its own, so it waits.
    pub(super) fn log_battery(
        &mut self,
        battery: Observation<(u8, u16)>,
        charging: Option<bool>,
        utc_ms: Option<u64>,
        now: u64,
    ) {
        let (
            Observation::Fresh {
                value: (percent, millivolts),
                ..
            },
            Some(charging),
        ) = (battery, charging)
        else {
            return;
        };
        if self.battery_log.file == File::Unread {
            return;
        }
        let report = Report {
            percent: percent.min(100),
            millivolts,
            charging,
            utc_s: utc_ms.and_then(|ms| u32::try_from(ms / 1000).ok()),
        };
        self.battery_log.watch.observe(report, now);
    }

    pub(super) fn service_battery_log(&mut self, media: &mut impl ReadWrite, now: u64) {
        let busy = self.recorder_busy();
        // The last chance: `due` is the pass in which storage closes.
        let turning_off = matches!(self.power.sheet, Sheet::TurningOff { due: false, .. });
        let kept = &mut self.battery_log;
        if busy || now < kept.retry_at {
            return;
        }
        let failed = match kept.file {
            File::Unread => match battery_log::load(media) {
                Ok(log) => {
                    if let Some(log) = log {
                        kept.watch.restore(log);
                    }
                    kept.file = File::Ours;
                    None
                }
                Err(StoreError::Damaged) => {
                    log::warn!(target: "sdk.battery", "log damaged; starting a new one");
                    kept.file = File::Ours;
                    None
                }
                Err(error) => Some(error),
            },
            File::Ours if kept.watch.dirty() || turning_off && kept.watch.changed() => {
                match battery_log::save(media, kept.watch.log()) {
                    Ok(()) => {
                        kept.watch.saved();
                        None
                    }
                    Err(error) => Some(error),
                }
            }
            File::Ours | File::Closed => None,
        };
        let Some(error) = failed else {
            return;
        };
        // No card is a state, not an event: it would fill the trace.
        if error != StoreError::Unavailable {
            why!("battery.log_failed", error);
        }
        kept.retry_at = now.saturating_add(RETRY_MS);
        if error == StoreError::Foreign {
            log::warn!(target: "sdk.battery", "log is of another version; left alone");
            kept.file = File::Closed;
        }
    }

    /// `CHARGES`: the battery's age, then its sessions, newest first.
    pub(super) fn charges_command(&self, output: &mut impl Write) -> &'static str {
        match self.report_charges(output) {
            Ok(()) => "OK",
            Err(_) => "OUTPUT",
        }
    }

    fn report_charges(&self, output: &mut impl Write) -> core::fmt::Result {
        let log = self.battery_log.log();
        let health = log.health();
        let tenths = health.cycles_tenths();
        write!(output, "full_charges={}.{}", tenths / 10, tenths % 10)?;
        match health.full_minutes {
            Some(minutes) => write!(output, " full_minutes={minutes}")?,
            None => write!(output, " full_minutes=-")?,
        }
        match health.percent {
            Some(percent) => write!(output, " health_estimate={percent}")?,
            None => write!(output, " health_estimate=-")?,
        }
        write!(output, " kept={}", log.sessions().len())?;
        for session in log.sessions().iter().rev().take(LISTED) {
            let kind = match session.kind {
                Kind::Charge => "charge",
                Kind::Drain => "use",
            };
            write!(
                output,
                " {kind}={}-{}%/{}min/{}mV@{}",
                session.from, session.to, session.minutes, session.millivolts, session.start_s
            )?;
        }
        Ok(())
    }
}

/// The sessions one reply lists: a reply is one bounded line.
const LISTED: usize = 6;
