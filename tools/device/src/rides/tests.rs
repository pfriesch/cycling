use std::path::PathBuf;

use super::*;

type Samples<'a> = &'a [(u64, Option<u64>, Option<(i32, i32)>)];

fn slot(kind: u8, ride: u32, sequence: u32, samples: Samples) -> Vec<u8> {
    let mut data = vec![0u8; SLOT_SIZE];
    data[..4].copy_from_slice(b"RIDE");
    data[4] = VERSION;
    data[5] = kind;
    data[6] = samples.len() as u8;
    data[7] = 2;
    data[8..12].copy_from_slice(&ride.to_le_bytes());
    data[12..16].copy_from_slice(&sequence.to_le_bytes());
    let active = samples.last().map_or(0, |sample| sample.0);
    data[16..24].copy_from_slice(&active.to_le_bytes());
    data[24..26].copy_from_slice(&((samples.len() * 48) as u16).to_le_bytes());
    for (index, (active_ms, utc, place)) in samples.iter().enumerate() {
        let value = &mut data[32 + index * 48..80 + index * 48];
        value[..8].copy_from_slice(&active_ms.to_le_bytes());
        let mut flags = 0u32;
        if let Some(utc) = utc {
            value[8..16].copy_from_slice(&utc.to_le_bytes());
            flags |= 1;
        }
        if let Some((lat, lon)) = place {
            value[20..24].copy_from_slice(&lat.to_le_bytes());
            value[24..28].copy_from_slice(&lon.to_le_bytes());
            flags |= 2;
        }
        value[16..20].copy_from_slice(&flags.to_le_bytes());
        value[37] = if index == 0 { 0 } else { 0xff };
        value[46..48].copy_from_slice(&0xFFFFu16.to_le_bytes());
    }
    data[224..252].fill(0xff);
    sealed(data)
}

fn sealed(mut data: Vec<u8>) -> Vec<u8> {
    data[252..256].copy_from_slice(&COMMIT.to_le_bytes());
    data[28..32].fill(0);
    let crc = crc32fast::hash(&data[..252]);
    data[28..32].copy_from_slice(&crc.to_le_bytes());
    data
}

fn decode(slots: &[Vec<u8>]) -> (Vec<Ride>, Vec<usize>) {
    let mut decoder = Decoder::default();
    let mut rides = Vec::new();
    for (index, raw) in slots.iter().enumerate() {
        rides.extend(decoder.slot(index, raw).unwrap());
    }
    rides.extend(decoder.finish());
    (rides, decoder.invalid)
}

const PLACE: Option<(i32, i32)> = Some((-334_500_000, -706_600_000));

#[test]
fn a_saved_ride_decodes_and_dates_its_samples_before_the_first_fix() {
    let (rides, invalid) = decode(&[
        slot(1, 7, 0, &[]),
        slot(
            2,
            7,
            1,
            &[(1000, None, PLACE), (2000, Some(1_700_000_002_000), PLACE)],
        ),
        slot(5, 7, 2, &[]),
    ]);
    assert!(invalid.is_empty());
    let [ride] = rides.as_slice() else {
        panic!("one ride")
    };
    assert_eq!(
        (ride.terminal, ride.gap, ride.end_slot),
        ("saved", false, Some(2))
    );
    assert_eq!(ride.samples[0].utc_ms, Some(1_700_000_001_000));
    assert!(ride.samples[0].utc_derived);
    let gpx = gpx(ride).unwrap();
    assert!(
        gpx.contains("<trkpt lat=\"-33.4500000\" lon=\"-70.6600000\">"),
        "{gpx}"
    );
    assert!(
        gpx.contains("<time>2023-11-14T22:13:21.000Z</time>"),
        "{gpx}"
    );
}

#[test]
fn potholes_and_rough_stretches_are_listed_with_where_they_were() {
    let away = |step: i32| Some((-334_500_000 + step, -706_600_000));
    let mut ridden = slot(
        2,
        7,
        1,
        &[
            (1000, None, away(0)),
            (2000, None, away(100)),
            (3000, None, away(200)),
            (4000, None, None),
        ],
    );
    ridden[LEAN..LEAN + 4].copy_from_slice(&[69, 0xff, 0xff, 0xff]);
    ridden[ACCEL..ACCEL + 4].copy_from_slice(&[83, 0xff, 0xff, 0xff]);
    // Smooth, a 2.5 g hole on it, then gravel twice, the last with no fix.
    ridden[ROAD..ROAD + 4].copy_from_slice(&[0x10, 0xa8, 0x93, 0x93]);
    let (rides, invalid) = decode(&[slot(1, 7, 0, &[]), sealed(ridden), slot(5, 7, 2, &[])]);
    assert!(invalid.is_empty());
    let ride = &rides[0];
    assert_eq!(ride.samples[0].lean_deg, Some(-31));
    assert_eq!(ride.samples[0].accel_cg, Some(-45));
    assert_eq!(ride.samples[1].lean_deg, None);
    let json = ride.json();
    let hazards = json["hazards"].as_array().unwrap();
    let seen: Vec<_> = (hazards.iter())
        .map(|hazard| {
            (
                hazard["kind"].as_str().unwrap(),
                hazard["active_ms"].as_u64(),
            )
        })
        .collect();
    assert_eq!(seen, [("pothole", Some(2000)), ("gravel", Some(3000))]);
    assert_eq!(hazards[0]["pothole_g"], 2.5);
    assert_eq!(hazards[0]["latitude_e7"], -334_499_900);
    let gpx = gpx(ride).unwrap();
    assert!(
        gpx.contains("<wpt lat=\"-33.4499900\" lon=\"-70.6600000\"><name>POTHOLE</name>"),
        "{gpx}"
    );
    assert_eq!(gpx.matches("<type>road</type>").count(), 2, "{gpx}");
}

#[test]
fn a_bad_slot_is_listed_and_breaks_the_ride_into_a_gap() {
    let mut corrupt = slot(2, 7, 2, &[(3000, None, PLACE)]);
    corrupt[100] ^= 1;
    let (rides, invalid) = decode(&[
        slot(1, 7, 0, &[]),
        slot(2, 7, 1, &[(1000, None, PLACE)]),
        corrupt,
        slot(2, 7, 3, &[(4000, None, PLACE)]),
    ]);
    assert_eq!(invalid, [2]);
    assert_eq!((rides[0].terminal, rides[0].gap), ("interrupted", true));
    assert_eq!(rides[0].samples.len(), 2);
}

#[test]
fn a_new_ride_interrupts_the_one_before() {
    let (rides, _) = decode(&[slot(1, 1, 0, &[]), slot(1, 2, 0, &[]), slot(6, 2, 1, &[])]);
    assert_eq!(rides.len(), 2);
    assert_eq!(rides[0].terminal, "interrupted");
    assert_eq!(rides[1].terminal, "recovered");
    assert_eq!(gpx(&rides[1]), Err("no valid location samples"));
}

#[test]
fn gpx_times_are_civil_utc() {
    assert_eq!(gpx_time(0), "1970-01-01T00:00:00.000Z");
    assert_eq!(gpx_time(951_782_400_123), "2000-02-29T00:00:00.123Z");
}

#[test]
fn an_export_whose_raw_file_changed_cannot_be_cleared() {
    let directory = std::env::temp_dir().join(format!("device-export-{}", crate::nanos()));
    std::fs::create_dir(&directory).unwrap();
    let raw = directory.join("ride-slots.bin");
    let slots = [slot(1, 9, 0, &[]), slot(5, 9, 1, &[])].concat();
    std::fs::write(&raw, &slots).unwrap();
    let header =
        json!({"version": VERSION, "slot_size": SLOT_SIZE, "upper_bound": 2, "status": "ready"});
    let manifest = write_exports(&directory, &raw, header).unwrap();
    assert_eq!(manifest["ride_count"], 1);
    assert!(ExportOnDisk::read(&directory).is_ok());
    std::fs::write(&raw, [&slots[..SLOT_SIZE], &[0u8; SLOT_SIZE][..]].concat()).unwrap();
    let refused = ExportOnDisk::read(&directory).err().unwrap();
    assert!(refused.contains("digest"), "{refused}");
    std::fs::remove_dir_all(directory).unwrap();
}

/// A device on a pseudo-terminal that answers the line console from `answer`
/// and logs every command it is sent.
struct Fake {
    port: crate::usb::Port,
    _slave: std::fs::File,
    log: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

fn fake(mut answer: impl FnMut(&str) -> (&'static str, String) + Send + 'static) -> Fake {
    use std::io::{BufRead as _, Write as _};
    use std::os::fd::FromRawFd as _;
    let (mut master, mut slave) = (0, 0);
    // SAFETY: openpty fills both descriptors; the name, termios and size may be null.
    let opened = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(opened, 0);
    // SAFETY: both descriptors are fresh and owned here.
    let (master, slave) = unsafe {
        (
            std::fs::File::from_raw_fd(master),
            std::fs::File::from_raw_fd(slave),
        )
    };
    // SAFETY: ttyname reads a descriptor this test owns; the name is copied out
    // before any other call could reuse its static buffer.
    let path = std::path::PathBuf::from(
        unsafe { std::ffi::CStr::from_ptr(libc::ttyname(std::os::fd::AsRawFd::as_raw_fd(&slave))) }
            .to_str()
            .unwrap(),
    );
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = log.clone();
    std::thread::spawn(move || {
        let mut out = master.try_clone().unwrap();
        for line in std::io::BufReader::new(master).lines() {
            let Ok(line) = line else { return };
            let reply = if line.chars().all(|c| c == '#') {
                json!({"type": "reply", "id": 0, "status": "OVERLONG", "data": "line exceeds 256 bytes"})
            } else {
                let mut words = line.splitn(3, ' ');
                let (_, id, command) = (words.next(), words.next().unwrap(), words.next().unwrap());
                kept.lock().unwrap().push(command.to_owned());
                let (status, data) = answer(command);
                json!({"type": "reply", "id": id.parse::<i64>().unwrap(), "status": status, "data": data})
            };
            if writeln!(out, "{reply}").is_err() {
                return;
            }
        }
    });
    Fake {
        port: crate::usb::Port::named(path.to_str().unwrap()),
        _slave: slave,
        log,
    }
}

/// A journal of `slots` that clears when asked, completing `token` (or `completes`).
fn journal(slots: Vec<Vec<u8>>, completes: u32) -> impl FnMut(&str) -> (&'static str, String) {
    let mut cleared = false;
    let mut polls = 0;
    move |command| {
        let upper = if cleared { 0 } else { slots.len() };
        match command.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["EXPORT", "INFO"] => ("OK", format!("INFO 2 256 {upper} ready")),
            ["EXPORT", "SLOT", index] => {
                let slot = &slots[index.parse::<usize>().unwrap()];
                (
                    "OK",
                    format!("SLOT {index} {:08x} {}", crc32fast::hash(slot), hex(slot)),
                )
            }
            ["RIDE", "CLEAR", "CONFIRM", _] => ("ACCEPTED", "token=5".into()),
            ["RIDE", "INTERNAL", "STATUS"] => {
                polls += 1;
                if polls == 1 {
                    ("OK", "state=scanning pending=5".into())
                } else {
                    cleared = true;
                    (
                        "OK",
                        format!("state=ready slot=0 completed={completes} result=OK"),
                    )
                }
            }
            _ => ("UNSUPPORTED", String::new()),
        }
    }
}

fn exported(slots: &[Vec<u8>]) -> (PathBuf, ExportOnDisk) {
    let directory = std::env::temp_dir().join(format!("device-clear-{}", crate::nanos()));
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("ride-slots.bin"), slots.concat()).unwrap();
    let header = json!({"version": VERSION, "slot_size": SLOT_SIZE, "upper_bound": slots.len(), "status": "ready"});
    write_exports(&directory, &directory.join("ride-slots.bin"), header).unwrap();
    let export = ExportOnDisk::read(&directory).unwrap();
    (directory, export)
}

fn confirms(fake: &Fake) -> usize {
    fake.log
        .lock()
        .unwrap()
        .iter()
        .filter(|command| command.starts_with("RIDE CLEAR CONFIRM"))
        .count()
}

#[test]
fn a_clear_confirms_once_after_the_device_matches_the_export() {
    let slots = vec![slot(1, 4, 0, &[]), slot(5, 4, 1, &[])];
    let (directory, export) = exported(&slots);
    let fake = fake(journal(slots, 5));
    let mut console = Console::open(&fake.port, &directory.join("usb.log")).unwrap();
    let cleared = clear(verify(&mut console, &export).unwrap()).unwrap();
    assert_eq!(cleared["cleared_upper_bound"], 2);
    assert_eq!(confirms(&fake), 1);
    assert!(
        fake.log
            .lock()
            .unwrap()
            .contains(&"RIDE CLEAR CONFIRM 2".to_owned())
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_journal_that_differs_from_the_export_is_never_cleared() {
    let (directory, export) = exported(&[slot(1, 4, 0, &[]), slot(5, 4, 1, &[])]);
    let fake = fake(journal(vec![slot(1, 4, 0, &[]), slot(6, 4, 1, &[])], 5));
    let mut console = Console::open(&fake.port, &directory.join("usb.log")).unwrap();
    let refused = verify(&mut console, &export).err().unwrap();
    assert!(refused.contains("does not match"), "{refused}");
    assert_eq!(confirms(&fake), 0);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn another_mutations_completion_is_reported_and_never_retried() {
    let slots = vec![slot(1, 4, 0, &[]), slot(5, 4, 1, &[])];
    let (directory, export) = exported(&slots);
    let fake = fake(journal(slots, 9));
    let mut console = Console::open(&fake.port, &directory.join("usb.log")).unwrap();
    let failed = clear(verify(&mut console, &export).unwrap()).err().unwrap();
    assert!(failed.contains("different mutation"), "{failed}");
    assert_eq!(confirms(&fake), 1);
    std::fs::remove_dir_all(directory).unwrap();
}
