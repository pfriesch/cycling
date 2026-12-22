//! Saved Wi-Fi and BLE connections start in the background. Startup used to
//! wait up to three seconds for each configuration before the first pass of
//! the foreground loop; polling here lets the panel, terminal and VANA run
//! while the radios settle. Composition chooses what is saved; this only
//! sequences the requests.
use c606_firmware::drivers::wifi;
use device_api::ble_transport::Ble;
use device_api::connectivity::Operation;
use device_api::connectivity::WifiOperation;
use device_api::observation::Error;

/// Bound on each configuration wait, as before.
const SETTLE_MS: u64 = 3_000;

#[derive(Clone, Copy)]
enum Step {
    Done,
    /// The Wi-Fi radio is still starting; submit the saved configuration
    /// once it is ready, until the startup bound runs out.
    Waiting {
        deadline: u64,
    },
    /// The configuration request was accepted; connect once it settles.
    Settling {
        deadline: u64,
    },
}

pub struct Bringup {
    wifi: Step,
    wifi_config: Option<device_api::connectivity::WifiConfig>,
    ble: Step,
}

impl Bringup {
    /// Submit saved configurations without waiting for them.
    pub fn start(
        now: u64,
        wifi: Option<device_api::connectivity::WifiConfig>,
        ble_selection: Option<device_api::ble_transport::Selection>,
        ble: &mut impl Ble,
    ) -> Self {
        let settling = Step::Settling {
            deadline: now + SETTLE_MS,
        };
        let wifi_config = wifi;
        let wifi = match wifi {
            Some(configuration) => {
                match wifi::request(WifiOperation::Configure(Some(configuration))) {
                    Ok(()) => settling,
                    Err(Error::Unavailable) => Step::Waiting {
                        deadline: now + SETTLE_MS,
                    },
                    Err(_) => Step::Done,
                }
            }
            None => Step::Done,
        };
        let ble = match ble_selection {
            Some(selection)
                if ble
                    .request(device_api::ble_transport::Operation::Select(Some(
                        selection,
                    )))
                    .is_ok() =>
            {
                settling
            }
            _ => Step::Done,
        };
        Self {
            wifi,
            wifi_config,
            ble,
        }
    }

    /// Connect each link once its configuration completed or its wait ran out.
    pub fn poll(&mut self, now: u64, ble: &mut impl Ble) {
        if let Step::Waiting { deadline } = self.wifi {
            if now >= deadline {
                self.wifi = Step::Done;
            } else if let Some(configuration) = self.wifi_config {
                match wifi::request(WifiOperation::Configure(Some(configuration))) {
                    Ok(()) => {
                        self.wifi = Step::Settling {
                            deadline: now + SETTLE_MS,
                        }
                    }
                    Err(Error::Unavailable) => {}
                    Err(_) => self.wifi = Step::Done,
                }
            } else {
                self.wifi = Step::Done;
            }
        }
        if let Step::Settling { deadline } = self.wifi {
            let operation = wifi::control().operation;
            if operation != Operation::Pending || now >= deadline {
                if operation == Operation::Completed {
                    let _ = wifi::request(device_api::connectivity::WifiOperation::Connect);
                }
                self.wifi = Step::Done;
            }
        }
        if let Step::Settling { deadline } = self.ble {
            if ble.control().operation != Operation::Pending || now >= deadline {
                let _ = ble.request(device_api::ble_transport::Operation::Connect);
                self.ble = Step::Done;
            }
        }
    }
}
