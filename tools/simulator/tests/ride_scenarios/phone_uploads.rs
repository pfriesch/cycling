use super::*;

/// A course loaded from the phone page joins the library on the memory card
/// beside the files already there, is read back after a restart, and is
/// cleared from the page.
#[test]
fn a_course_loaded_from_the_phone_is_kept_across_a_restart() {
    use device_api::server::Method;
    let mut sim = Sim::new();
    sim.fit_bulk(Presence::Ready);
    let mut sim = equip(sim.boot());
    sim.init_bulk();
    sim.put_file("workouts/keep.vw", b"kept as it was");
    sim.connect_phone();
    let gpx = bend_loop_gpx();
    let (status, body) = sim.phone_request(Method::Put, "/api/course", gpx.as_bytes());
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#""name":"BEND LOOP""#), "{body}");
    let stored = sim
        .file("course-1.dat")
        .expect("the course in its slot on FILES");
    assert_eq!(&stored[..5], b"VCRS\x02");
    let turns = sim.file("course-1-turns.dat").expect("its turns beside it");
    assert_eq!(&turns[..5], b"VTRN\x02");
    let index = sim.file("courses.dat").expect("the library's index");
    assert_eq!(&index[..5], b"VCLB\x01");
    assert_eq!(
        &turns[8..12],
        &stored[stored.len() - 4..],
        "named by the course's CRC"
    );
    assert_eq!(
        sim.file("workouts/keep.vw").as_deref(),
        Some(&b"kept as it was"[..])
    );

    sim.power_loss();
    sim.connect_phone();
    let (_, body) = sim.phone_request(Method::Get, "/api/course", b"");
    assert!(
        body.contains(r#""loaded":true"#) && body.contains("BEND LOOP"),
        "{body}"
    );
    let (_, body) = sim.phone_request(Method::Get, "/api/courses", b"");
    assert!(
        body.contains(r#""id":1,"name":"BEND LOOP""#) && body.contains(r#""active":true"#),
        "{body}"
    );
    let (status, _) = sim.phone_request(Method::Delete, "/api/course", b"");
    assert_eq!(status, 204);
    assert!(sim.file("course-1.dat").is_none());
    assert!(sim.file("course-1-turns.dat").is_none());
    let (_, body) = sim.phone_request(Method::Get, "/api/course", b"");
    assert!(body.contains(r#""loaded":false"#), "{body}");
    let (_, body) = sim.phone_request(Method::Get, "/api/courses", b"");
    assert!(body.ends_with(r#""courses":[]}"#), "{body}");

    // A card from firmware before the library: its one course, in
    // `course.dat`, is listed, loaded and left where it is.
    let mut sim = Sim::new();
    sim.fit_bulk(Presence::Ready);
    let mut sim = equip(sim.boot());
    sim.init_bulk();
    sim.put_file("course.dat", &stored);
    sim.power_loss();
    sim.connect_phone();
    let (_, body) = sim.phone_request(Method::Get, "/api/course", b"");
    assert!(
        body.contains(r#""loaded":true,"id":1,"name":"BEND LOOP""#),
        "{body}"
    );
    let added = bend_loop_gpx().replace("bend loop", "second");
    let (status, body) = sim.phone_request(Method::Put, "/api/courses", added.as_bytes());
    assert_eq!(status, 201, "{body}");
    assert_eq!(sim.file("course.dat").as_deref(), Some(&stored[..]));
    let (_, body) = sim.phone_request(Method::Get, "/api/courses", b"");
    assert!(body.contains(r#""id":2,"name":"SECOND""#), "{body}");
}

/// A workout added from the phone page is stored beside the files already
/// on the card as today's workout, ridden from Home's WORKOUT, and deleted
/// from the page. A damaged upload changes nothing.
#[test]
fn a_workout_added_from_the_phone_is_todays_and_ridden() {
    use device_api::server::Method;
    use tornante_domain::workout::codec::encode;
    use tornante_domain::workout::model::{Block, Intensity, Length, Step, Target, Workout};
    const STEPS: &[Step] = &[
        Step::new(
            Intensity::Warmup,
            Length::Time(600),
            Target::Ftp { low: 50, high: 65 },
        ),
        Step::new(
            Intensity::Work,
            Length::Time(600),
            Target::Ftp { low: 88, high: 94 },
        ),
        Step::new(
            Intensity::Recovery,
            Length::Time(300),
            Target::Ftp { low: 45, high: 55 },
        ),
        Step::new(
            Intensity::Cooldown,
            Length::Time(600),
            Target::Ftp { low: 40, high: 55 },
        ),
    ];
    const BLOCKS: &[Block] = &[Block {
        first: 1,
        len: 2,
        count: 3,
    }];
    let bytes = encode(&Workout::new("FROM THE PHONE", STEPS, BLOCKS, None));
    let mut sim = Sim::new();
    sim.fit_bulk(Presence::Ready);
    let mut sim = equip(sim.boot());
    sim.init_bulk();
    sim.pair(&["POWER METER", "SPEED/CAD"]);
    sim.put_file("workouts/keep.vw", b"not a workout, left as it was");
    sim.connect_phone();
    let (status, body) = sim.phone_request(Method::Get, "/api/workouts", b"");
    assert_eq!(
        (status, body.as_str()),
        (200, r#"{"store":"ok","workout":null}"#)
    );

    // A damaged upload changes nothing.
    let mut damaged = bytes.to_vec();
    damaged[9] ^= 1;
    let (status, body) = sim.phone_request(Method::Put, "/api/workouts", &damaged);
    assert_eq!(status, 422, "{body}");
    let (status, body) = sim.phone_request(Method::Put, "/api/workouts", &bytes);
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains(r#""name":"FROM THE PHONE","minutes":65,"steps":8"#),
        "{body}"
    );
    let stored = sim
        .file(tornante_domain::workout::today::FILE)
        .expect("the workout file on FILES");
    assert_eq!(stored, &bytes[..]);
    assert_eq!(
        sim.file("workouts/keep.vw").as_deref(),
        Some(&b"not a workout, left as it was"[..])
    );
    go_home(&mut sim);

    sim.press_home_start();
    sim.wait_for("RECORDING", seconds(2)).unwrap();
    sim.ride_at(30.0, 120.0, 0.0, 90.0);
    assert_eq!(sim.workout()["workout"], "FROM_THE_PHONE");
    assert_eq!(sim.workout()["step"], "1/8");
    sim.checkpoint("phone workout riding");
    sim.stop_ride();
    sim.done();

    sim.connect_phone();
    let (_, body) = sim.phone_request(Method::Get, "/api/workouts", b"");
    assert!(body.contains(r#""workout":null"#), "{body}");
    assert_eq!(sim.file(tornante_domain::workout::today::FILE), None);
    let (status, body) = sim.phone_request(Method::Put, "/api/workouts", &bytes);
    assert_eq!(status, 200, "{body}");
    let (status, _) = sim.phone_request(Method::Delete, "/api/workouts", b"");
    assert_eq!(status, 204);
    assert_eq!(sim.file(tornante_domain::workout::today::FILE), None);
    assert!(sim.file("workouts/keep.vw").is_some());
    let (_, today) = sim.command("WORKOUT STATUS");
    assert_eq!(today, "workout=none");
}

/// A map pack streams from the phone into TERRAIN in chunks, reports its
/// offset, resumes at the reported offset, and commits; a wrong offset and
/// an aborted upload are refused without changing the result.
#[test]
fn a_map_pack_streams_from_the_phone_into_terrain() {
    use device_api::server::Method;
    use firmware_services::checksum::crc32;
    use sha2::Digest;
    const PACK: &[u8] = include_bytes!("../../../../packages/terrain/tests/data/base-map.terrain");
    let tag: [u8; 16] = *b"PHONE-MAP-TEST\0\0";
    let digest: [u8; 32] = sha2::Sha256::digest(PACK).into();
    let crc = crc32(PACK);
    let mut meta = Vec::new();
    meta.extend_from_slice(b"VANAMAP1");
    meta.extend_from_slice(&(PACK.len() as u64).to_le_bytes());
    meta.extend_from_slice(&crc.to_le_bytes());
    meta.extend_from_slice(&42u64.to_le_bytes());
    meta.extend_from_slice(&tag);
    meta.extend_from_slice(&digest);
    assert_eq!(meta.len(), 76);

    let mut sim = Sim::new();
    sim.fit_bulk(Presence::Ready);
    let mut sim = equip(sim.boot());
    sim.init_volumes();
    sim.connect_phone();

    let (status, body) = sim.phone_request(Method::Post, "/api/terrain/begin", &meta);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#""state":"writing""#), "{body}");
    assert!(body.contains(r#""offset":0"#), "{body}");

    let (status, body) = sim.phone_request(Method::Get, "/api/terrain", b"");
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains(r#""state":"writing","length":5124,"offset":0"#),
        "{body}"
    );

    let first = &PACK[..2_000];
    let (status, body) = sim.phone_request(Method::Post, "/api/terrain/chunk?offset=0", first);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#""offset":2000"#), "{body}");

    // A wrong offset is told what offset is expected and changes nothing.
    let (status, body) = sim.phone_request(
        Method::Post,
        "/api/terrain/chunk?offset=1500",
        &PACK[1_500..2_000],
    );
    assert_eq!(status, 409, "{body}");
    assert!(body.contains(r#""offset":2000"#), "{body}");

    // Commit before the whole pack is refused.
    let (status, body) = sim.phone_request(Method::Post, "/api/terrain/commit", b"");
    assert_eq!(status, 409, "{body}");
    assert!(body.contains(r#""error":"incomplete""#), "{body}");

    // Resume from the reported offset and commit.
    let (status, body) = sim.phone_request(
        Method::Post,
        "/api/terrain/chunk?offset=2000",
        &PACK[2_000..],
    );
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#""offset":5124"#), "{body}");
    let (status, body) = sim.phone_request(Method::Post, "/api/terrain/commit", b"");
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#""state":"ready""#), "{body}");
    let (status, body) = sim.phone_request(Method::Get, "/api/terrain", b"");
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#""state":"idle""#), "{body}");
    let (_, status) = sim.command("TERRAIN STATUS");
    assert!(status.contains("state=ready"), "{status}");
    assert!(status.contains("length=5124"), "{status}");
    assert!(status.contains("crc32="), "{status}");
    assert!(status.contains("tag=PHONE-MAP-TEST"), "{status}");
}

#[test]
fn a_map_upload_can_be_aborted_and_a_second_begin_is_refused() {
    use device_api::server::Method;
    use firmware_services::checksum::crc32;
    const PACK: &[u8] = &[0u8; 1024];
    let mut meta = Vec::new();
    meta.extend_from_slice(b"VANAMAP1");
    meta.extend_from_slice(&(PACK.len() as u64).to_le_bytes());
    meta.extend_from_slice(&crc32(PACK).to_le_bytes());
    meta.extend_from_slice(&0u64.to_le_bytes());
    meta.extend_from_slice(b"ABORT-MAP-TEST\0\0");
    meta.extend_from_slice(&[0u8; 32]);
    assert_eq!(meta.len(), 76);
    let mut sim = Sim::new();
    sim.fit_bulk(Presence::Ready);
    let mut sim = equip(sim.boot());
    sim.init_volumes();
    sim.connect_phone();
    let (status, body) = sim.phone_request(Method::Post, "/api/terrain/begin", &meta);
    assert_eq!(status, 200, "{body}");
    let (status, body) =
        sim.phone_request(Method::Post, "/api/terrain/chunk?offset=0", &PACK[..512]);
    assert_eq!(status, 200, "{body}");
    let (status, _) = sim.phone_request(Method::Delete, "/api/terrain/upload", b"");
    assert_eq!(status, 204);
    let (status, body) = sim.phone_request(Method::Get, "/api/terrain", b"");
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#""state":"idle""#), "{body}");
    // A second begin while one is writing is refused.
    let (status, _) = sim.phone_request(Method::Post, "/api/terrain/begin", &meta);
    assert_eq!(status, 200);
    let (status, body) = sim.phone_request(Method::Post, "/api/terrain/begin", &meta);
    assert_eq!(status, 409, "{body}");
}
