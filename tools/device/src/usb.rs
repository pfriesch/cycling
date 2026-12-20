use std::fs::File;
use std::io::{self, ErrorKind};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::{Paths, Result};

pub struct DeviceLock {
    _file: File,
}

/// A tty to open. Only a held `DeviceLock` names one, so every open of the
/// device is serialized.
#[derive(Clone, Debug)]
pub struct Port(String);

impl Port {
    #[cfg(test)]
    pub fn named(path: &str) -> Port {
        Port(path.to_owned())
    }

    pub fn path(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Port {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

const LOCK_WAIT: Duration = Duration::from_secs(180);

impl DeviceLock {
    pub fn port(&self, explicit: Option<&str>, paths: &Paths) -> Result<Port> {
        select_port(explicit, paths).map(Port)
    }

    pub fn acquire(paths: &Paths) -> Result<DeviceLock> {
        let wait = std::env::var("CYCLING_LOCK_WAIT")
            .ok()
            .and_then(|value| value.parse().ok())
            .map_or(LOCK_WAIT, Duration::from_secs);
        std::fs::create_dir_all(&paths.device_local)
            .map_err(|error| format!("{}: {error}", paths.device_local.display()))?;
        let path = paths.device_local.join("usb.lock");
        let file = File::options()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let started = Instant::now();
        let mut reported = None;
        loop {
            match file.try_lock() {
                Ok(()) => {
                    if reported.is_some() {
                        eprintln!(
                            "device lock: taken after {:.0} s",
                            started.elapsed().as_secs_f64()
                        );
                    }
                    return Ok(DeviceLock { _file: file });
                }
                Err(std::fs::TryLockError::WouldBlock) => {}
                Err(std::fs::TryLockError::Error(error)) => {
                    return Err(format!("{}: {error}", path.display()));
                }
            }
            let holder = holder(&path).unwrap_or_else(|| "a process this host cannot name".into());
            if started.elapsed() >= wait {
                return Err(format!(
                    "Another device task holds the USB lock ({holder}); gave up after {} s",
                    wait.as_secs()
                ));
            }
            if reported.as_ref() != Some(&holder) {
                eprintln!(
                    "device lock: held by {holder}; waiting up to {} s",
                    wait.as_secs()
                );
                reported = Some(holder);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

fn holder(path: &Path) -> Option<String> {
    // Match the inode alone: btrfs reports another device number in stat than in /proc/locks.
    let inode = std::fs::metadata(path).ok()?.ino().to_string();
    let locks = std::fs::read_to_string("/proc/locks").ok()?;
    let pid = locks.lines().find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        (fields.get(1) == Some(&"FLOCK")
            && fields.get(5).and_then(|id| id.rsplit(':').next()) == Some(inode.as_str()))
        .then(|| fields[4].to_owned())
    })?;
    let command = std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|raw| {
            raw.split(|&byte| byte == 0)
                .filter(|part| !part.is_empty())
                .map(|part| String::from_utf8_lossy(part).into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    let command: String = command.chars().take(160).collect();
    Some(format!("pid {pid}: {command}"))
}

pub fn select_port(explicit: Option<&str>, paths: &Paths) -> Result<String> {
    if let Some(port) = explicit.filter(|port| !port.is_empty()) {
        return Ok(port.to_owned());
    }
    if let Ok(port) = std::env::var("CYCLING_PORT")
        && !port.is_empty()
    {
        return Ok(port);
    }
    discover(&paths.device_local.join("device/manifest.json"))
        .map(|port| port.display().to_string())
        .map_err(|error| {
            format!("device port discovery failed: {error}; pass --port or set CYCLING_PORT")
        })
}

pub fn normalize_identity(value: &str) -> Option<String> {
    let normalized: String = value
        .trim()
        .to_lowercase()
        .chars()
        .filter(|&c| c != ':' && c != '-')
        .collect();
    (normalized.len() == 12 && normalized.chars().all(|c| c.is_ascii_hexdigit()))
        .then_some(normalized)
}

pub fn discover(manifest: &Path) -> std::result::Result<PathBuf, &'static str> {
    let text = std::fs::read_to_string(manifest)
        .map_err(|_| "private backup manifest is unavailable or invalid")?;
    let identity = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|value| value["identity"].as_str().and_then(normalize_identity))
        .ok_or("private backup manifest is unavailable or invalid")?;
    the_c606(usb_ports()?, &identity)
}

/// The one port whose USB ids are the ESP32-S3's USB serial and whose serial
/// number is the backed-up device's identity.
fn the_c606(
    ports: Vec<(PathBuf, UsbIds)>,
    identity: &str,
) -> std::result::Result<PathBuf, &'static str> {
    let mut matches = ports.into_iter().filter(|(_, usb)| {
        usb.vendor == 0x303a
            && usb.product == 0x1001
            && usb
                .serial
                .as_deref()
                .and_then(normalize_identity)
                .as_deref()
                == Some(identity)
    });
    match (matches.next(), matches.next()) {
        (Some((port, _)), None) => Ok(port),
        _ => Err("expected exactly one C606 matching the private backup manifest"),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsbIds {
    pub vendor: u16,
    pub product: u16,
    pub serial: Option<String>,
}

pub fn usb_ids(port: &str) -> Option<UsbIds> {
    let wanted = opened(Path::new(port))?;
    usb_ports()
        .ok()?
        .into_iter()
        .find_map(|(path, ids)| (opened(&path).as_ref() == Some(&wanted)).then_some(ids))
}

/// The device node a path opens. macOS names each port twice: the callout
/// `/dev/cu.*`, which opens without waiting for carrier, and `/dev/tty.*`.
fn opened(port: &Path) -> Option<PathBuf> {
    let path = port.canonicalize().ok()?;
    Some(callout(&path).unwrap_or(path))
}

fn callout(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?.strip_prefix("tty.")?;
    Some(path.with_file_name(format!("cu.{name}")))
}

/// Every USB serial port this host lists: the path to open and its USB ids.
#[cfg(target_os = "linux")]
fn usb_ports() -> std::result::Result<Vec<(PathBuf, UsbIds)>, &'static str> {
    let entries =
        std::fs::read_dir("/sys/class/tty").map_err(|_| "tty sysfs metadata is unavailable")?;
    Ok(entries
        .flatten()
        .filter_map(|entry| {
            let usb = usb_device(&entry.path().canonicalize().ok()?)?;
            Some((Path::new("/dev").join(entry.file_name()), usb))
        })
        .collect())
}

#[cfg(target_os = "linux")]
fn usb_device(tty: &Path) -> Option<UsbIds> {
    let read = |dir: &Path, name: &str| std::fs::read_to_string(dir.join(name)).ok();
    tty.ancestors().find_map(|dir| {
        let vendor = read(dir, "idVendor")?;
        let product = read(dir, "idProduct")?;
        Some(UsbIds {
            vendor: u16::from_str_radix(vendor.trim(), 16).ok()?,
            product: u16::from_str_radix(product.trim(), 16).ok()?,
            serial: read(dir, "serial").map(|serial| serial.trim().to_owned()),
        })
    })
}

/// IOKit lists each port as `/dev/cu.*` and `/dev/tty.*`; keep the callout.
#[cfg(not(target_os = "linux"))]
fn usb_ports() -> std::result::Result<Vec<(PathBuf, UsbIds)>, &'static str> {
    let ports =
        serialport::available_ports().map_err(|_| "the host's serial port list is unavailable")?;
    Ok(ports
        .into_iter()
        .filter_map(|port| match port.port_type {
            serialport::SerialPortType::UsbPort(usb) if port.port_name.starts_with("/dev/cu.") => {
                Some((
                    PathBuf::from(port.port_name),
                    UsbIds {
                        vendor: usb.vid,
                        product: usb.pid,
                        serial: usb.serial_number,
                    },
                ))
            }
            _ => None,
        })
        .collect())
}

/// A tty opened raw at 115200 without modem-control changes, reset or
/// input flushing: opening it never resets the device.
pub struct Tty {
    fd: OwnedFd,
}

impl Tty {
    pub fn open(port: &Port) -> io::Result<Tty> {
        let path = std::ffi::CString::new(port.path()).map_err(|_| ErrorKind::InvalidInput)?;
        // SAFETY: path is a valid C string; the descriptor is owned below.
        let raw = unsafe {
            libc::open(
                path.as_ptr(),
                libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK | libc::O_CLOEXEC,
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: raw is a fresh descriptor nobody else owns.
        let tty = Tty {
            fd: unsafe { OwnedFd::from_raw_fd(raw) },
        };
        // SAFETY: termios is plain data, filled by tcgetattr before use.
        let mut attrs: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: the fd is open and attrs is a valid termios.
        unsafe {
            if libc::tcgetattr(raw, &mut attrs) != 0 {
                return Err(io::Error::last_os_error());
            }
            libc::cfmakeraw(&mut attrs);
            attrs.c_cflag = (attrs.c_cflag | libc::CLOCAL | libc::CREAD) & !libc::HUPCL;
            libc::cfsetispeed(&mut attrs, libc::B115200);
            libc::cfsetospeed(&mut attrs, libc::B115200);
            if libc::tcsetattr(raw, libc::TCSANOW, &attrs) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(tty)
    }

    pub fn release_lines(&self) -> io::Result<()> {
        let lines: libc::c_int = libc::TIOCM_DTR | libc::TIOCM_RTS;
        // SAFETY: TIOCMBIC takes a pointer to an int bit mask.
        if unsafe { libc::ioctl(self.fd.as_raw_fd(), libc::TIOCMBIC, &lines) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn wait(&self, writable: bool, timeout: Duration) -> io::Result<bool> {
        let mut poll = libc::pollfd {
            fd: self.fd.as_raw_fd(),
            events: if writable {
                libc::POLLOUT
            } else {
                libc::POLLIN
            },
            revents: 0,
        };
        let millis = timeout.as_millis().min(i32::MAX as u128) as libc::c_int;
        // SAFETY: one valid pollfd.
        let ready = unsafe { libc::poll(&mut poll, 1, millis) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            return if error.kind() == ErrorKind::Interrupted {
                Ok(false)
            } else {
                Err(error)
            };
        }
        if ready > 0 && poll.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Err(io::Error::new(ErrorKind::BrokenPipe, "USB disconnected"));
        }
        Ok(ready > 0)
    }

    pub fn read(&self, buffer: &mut [u8]) -> io::Result<Option<usize>> {
        // SAFETY: buffer is valid for its length.
        let read = unsafe {
            libc::read(
                self.fd.as_raw_fd(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
            )
        };
        match read {
            0 => Err(io::Error::new(ErrorKind::BrokenPipe, "USB disconnected")),
            n if n > 0 => Ok(Some(n as usize)),
            _ => {
                let error = io::Error::last_os_error();
                if error.kind() == ErrorKind::WouldBlock {
                    Ok(None)
                } else {
                    Err(error)
                }
            }
        }
    }

    pub fn write(&self, data: &[u8]) -> io::Result<Option<usize>> {
        // SAFETY: data is valid for its length.
        let written = unsafe { libc::write(self.fd.as_raw_fd(), data.as_ptr().cast(), data.len()) };
        if written >= 0 {
            return Ok(Some(written as usize));
        }
        let error = io::Error::last_os_error();
        if error.kind() == ErrorKind::WouldBlock {
            Ok(None)
        } else {
            Err(error)
        }
    }
}

pub fn capture(port: &Port, seconds: Duration, mut out: impl FnMut(&[u8])) -> io::Result<()> {
    let tty = Tty::open(port)?;
    // A bridged pty has no modem lines; a real tty must not hold the chip in reset.
    let _ = tty.release_lines();
    let deadline = Instant::now() + seconds;
    let mut buffer = [0u8; 4096];
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match tty.wait(false, left.min(Duration::from_millis(200))) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(_) => return Ok(()),
        }
        match tty.read(&mut buffer) {
            Ok(Some(read)) => out(&buffer[..read]),
            Ok(None) => {}
            Err(_) => return Ok(()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn esp(serial: &str) -> UsbIds {
        UsbIds {
            vendor: 0x303a,
            product: 0x1001,
            serial: Some(serial.into()),
        }
    }

    #[test]
    fn discovery_takes_the_one_port_with_the_backed_up_identity() {
        let ports = vec![
            (
                PathBuf::from("/dev/cu.usbmodem1101"),
                esp("AA:BB:CC:DD:EE:01"),
            ),
            (
                PathBuf::from("/dev/cu.usbmodem2101"),
                esp("AA:BB:CC:DD:EE:02"),
            ),
        ];
        assert_eq!(
            the_c606(ports, "aabbccddee02"),
            Ok(PathBuf::from("/dev/cu.usbmodem2101"))
        );
    }

    #[test]
    fn discovery_refuses_no_match_a_stranger_and_two_matches() {
        let other = UsbIds {
            vendor: 0x10c4,
            product: 0x1001,
            ..esp("AA:BB:CC:DD:EE:01")
        };
        assert!(the_c606(vec![], "aabbccddee01").is_err());
        assert!(the_c606(vec![(PathBuf::from("/dev/cu.a"), other)], "aabbccddee01").is_err());
        let twice = vec![
            (PathBuf::from("/dev/cu.a"), esp("AA:BB:CC:DD:EE:01")),
            (PathBuf::from("/dev/cu.b"), esp("aa-bb-cc-dd-ee-01")),
        ];
        assert!(the_c606(twice, "aabbccddee01").is_err());
    }

    #[test]
    fn a_dial_in_name_opens_as_its_callout() {
        assert_eq!(
            callout(Path::new("/dev/tty.usbmodem1101")),
            Some(PathBuf::from("/dev/cu.usbmodem1101"))
        );
        assert_eq!(callout(Path::new("/dev/ttyACM0")), None);
    }
}
