//! The library of kept courses, over `/api/courses` and `/api/course`.
use super::*;

/// Where `needle` first is in `text`, which must hold it.
fn at(text: &str, needle: &str) -> usize {
    text.find(needle)
        .unwrap_or_else(|| panic!("{needle} not in {text}"))
}

#[test]
fn the_phone_keeps_a_library_of_up_to_five_courses() {
    let mut phone = Upload::new();
    assert_eq!(phone.courses(), r#"{"store":"kept","max":5,"courses":[]}"#);
    // A file that names no course takes the upload's name.
    let unnamed = loop_gpx("", 50);
    let (status, body) = phone.request(
        Method::Put,
        "/api/courses",
        "name=Morning+ride%21%20%C3%A9",
        unnamed.as_bytes(),
        97,
    );
    assert_eq!(status, 201, "{body}");
    assert!(
        body.starts_with(r#"{"id":1,"name":"MORNING RIDE E","distance_m":"#),
        "{body}"
    );
    assert!(
        body.ends_with(
            r#","ascent_m":0,"source":"gpx","active":false,"start_lat":-33.4500000,"start_lon":-70.6550000}"#
        ),
        "{body}"
    );
    assert!(phone.points().is_empty(), "added, not loaded");
    // The file's own name wins; a source is kept.
    for (k, source) in ["gpx", "strava-route", "strava-segment", "gpx"]
        .iter()
        .enumerate()
    {
        let gpx = loop_gpx(&std::format!("Loop {k}"), 40 + k);
        let query = std::format!("name=ignored&source={source}");
        let (status, body) =
            phone.request(Method::Put, "/api/courses", &query, gpx.as_bytes(), 512);
        assert_eq!(status, 201, "{body}");
        assert!(
            body.contains(&std::format!(r#""name":"LOOP {k}""#)),
            "{body}"
        );
        assert!(
            body.contains(&std::format!(r#""source":"{source}""#)),
            "{body}"
        );
    }
    let listed = phone.courses();
    assert_eq!(listed.matches(r#""id":"#).count(), 5, "{listed}");

    // A sixth is refused until the phone says which to replace.
    let sixth = loop_gpx("Sixth", 60);
    let (status, body) = phone.request(Method::Put, "/api/courses", "", sixth.as_bytes(), 512);
    assert_eq!(
        (status, body.as_str()),
        (409, r#"{"error":"library_full","max":5}"#)
    );
    assert_eq!(phone.courses(), listed, "a refusal changes nothing");
    let (status, body) = phone.request(
        Method::Put,
        "/api/courses",
        "replace=99",
        sixth.as_bytes(),
        512,
    );
    assert_eq!((status, body.as_str()), (404, r#"{"error":"course"}"#));
    for query in ["source=strava", "replace=two"] {
        let (status, _) = phone.request(Method::Put, "/api/courses", query, sixth.as_bytes(), 512);
        assert_eq!(status, 400, "{query}");
    }
    let (status, body) = phone.request(
        Method::Put,
        "/api/courses",
        "replace=2",
        sixth.as_bytes(),
        512,
    );
    assert_eq!(status, 201, "{body}");
    assert!(body.starts_with(r#"{"id":6,"name":"SIXTH""#), "{body}");
    let listed = phone.courses();
    assert!(at(&listed, r#""id":1,"#) < at(&listed, r#""id":6,"#));
    assert!(at(&listed, r#""id":6,"#) < at(&listed, r#""id":3,"#));
    assert!(!listed.contains(r#""id":2,"#), "{listed}");

    // Deleting by id.
    let delete = |phone: &mut Upload, path: &str| phone.request(Method::Delete, path, "", b"", 1);
    assert_eq!(delete(&mut phone, "/api/courses/3").0, 204);
    assert_eq!(
        delete(&mut phone, "/api/courses/3"),
        (404, String::from(r#"{"error":"course"}"#))
    );
    assert_eq!(delete(&mut phone, "/api/courses/three").0, 404);
    assert_eq!(phone.courses().matches(r#""id":"#).count(), 4);
    assert_eq!(
        phone.request(Method::Get, "/api/courses/1", "", b"", 1).0,
        405
    );
}

/// The device's own page loads one course: it joins the library as the
/// active course, in place of the active one when the library is full.
#[test]
fn the_device_page_course_is_the_active_one_in_the_library() {
    let mut phone = Upload::new();
    let first = loop_gpx("Page", 50);
    let (status, body) = phone.send(Method::Put, first.as_bytes(), 512);
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains(r#""loaded":true,"id":1,"name":"PAGE""#),
        "{body}"
    );
    let page_points = phone.points();
    assert_eq!(page_points.len(), 50);
    assert!(phone.courses().contains(r#""name":"PAGE","distance_m""#));
    assert!(phone.courses().contains(r#""active":true"#));
    for k in 0..4 {
        let gpx = loop_gpx(&std::format!("Phone {k}"), 30 + k);
        assert_eq!(
            phone
                .request(Method::Put, "/api/courses", "", gpx.as_bytes(), 512)
                .0,
            201
        );
    }
    assert_eq!(
        phone.points(),
        page_points,
        "the active course stays loaded"
    );

    // Full: the page's next course replaces the active one.
    let second = loop_gpx("Second page", 70);
    let (status, body) = phone.send(Method::Put, second.as_bytes(), 512);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#""id":6,"name":"SECOND PAGE""#), "{body}");
    assert_eq!(phone.points().len(), 70);
    assert_eq!(phone.stored(), phone.points());
    let listed = phone.courses();
    assert_eq!(listed.matches(r#""id":"#).count(), 5, "{listed}");
    assert!(!listed.contains(r#""name":"PAGE""#), "{listed}");

    // Clearing on the page removes the active course from the library.
    assert_eq!(phone.send(Method::Delete, b"", 1).0, 204);
    assert!(phone.points().is_empty());
    assert!(phone.course().contains(r#""loaded":false"#));
    let listed = phone.courses();
    assert_eq!(listed.matches(r#""id":"#).count(), 4, "{listed}");
    assert!(!listed.contains(r#""active":true"#), "{listed}");

    // Full with none active: the oldest goes.
    let gpx = loop_gpx("Fifth", 33);
    assert_eq!(
        phone
            .request(Method::Put, "/api/courses", "", gpx.as_bytes(), 512)
            .0,
        201
    );
    let (status, _) = phone.send(Method::Put, first.as_bytes(), 512);
    assert_eq!(status, 200);
    let listed = phone.courses();
    assert!(!listed.contains(r#""name":"PHONE 0""#), "{listed}");
    assert!(listed.contains(r#""name":"PAGE""#), "{listed}");
}

/// What the device's ROUTES page will do: select a kept course, which is
/// then the course loaded and followed, and survives a restart.
#[test]
fn selecting_a_kept_course_loads_it() {
    let mut phone = Upload::new();
    for (name, points) in [("One", 40), ("Two", 60)] {
        let gpx = loop_gpx(name, points);
        assert_eq!(
            phone
                .request(Method::Put, "/api/courses", "", gpx.as_bytes(), 512)
                .0,
            201
        );
    }
    phone.runtime.service_course(&mut phone.files, phone.now);
    assert!(phone.points().is_empty());
    let mut out = String::new();
    let now = phone.now;
    let reply = phone.runtime.command(
        "COURSE SELECT 2",
        &mut phone.journal,
        &mut phone.files,
        now,
        &mut out,
    );
    assert_eq!(reply, "ACCEPTED");
    assert_eq!(phone.points().len(), 60);
    let mut out = String::new();
    let reply = phone.runtime.command(
        "COURSE",
        &mut phone.journal,
        &mut phone.files,
        now,
        &mut out,
    );
    assert_eq!(reply, "OK");
    assert!(out.starts_with("store=kept active=2 courses=1:1:"), "{out}");
    assert!(out.ends_with(":0:gpx:TWO"), "{out}");
    let mut out = String::new();
    for (words, want) in [
        ("COURSE SELECT 9", "INVALID"),
        ("COURSE SELECT x", "INVALID"),
    ] {
        let reply =
            phone
                .runtime
                .command(words, &mut phone.journal, &mut phone.files, now, &mut out);
        assert_eq!(reply, want, "{words}");
    }

    // After a restart the selected course is read back.
    let mut runtime = booted(tornante_domain::sensors::ble_profile::Profile::HeartRate);
    attach_course_room(&mut runtime);
    runtime.service_course(&mut phone.files, 0);
    assert_eq!(runtime.course().unwrap().points().len(), 60);
    assert_eq!(runtime.courses().unwrap().active().unwrap().id, 2);

    phone
        .runtime
        .select_course(&mut phone.files, None, now)
        .unwrap();
    assert!(phone.points().is_empty());
    assert!(phone.course().contains(r#""loaded":false"#));
}

/// A course TORNANTE kept before the library is listed and loaded as it was.
#[test]
fn the_course_kept_before_the_library_is_listed_and_loaded() {
    use tornante_domain::kept::course::{Files, save};
    let mut phone = Upload::new();
    let mut gpx = tornante_domain::ride::course::gpx::Gpx::new();
    let mut old = std::boxed::Box::new(tornante_domain::ride::course::Course::empty());
    gpx.start(&mut old, &mut ());
    gpx.feed(loop_gpx("Kept before", 80).as_bytes(), &mut old, &mut ());
    gpx.finish(&mut old, &mut ()).unwrap();
    save(&mut phone.files, Files::LEGACY, &old).unwrap();
    let mut runtime = booted(tornante_domain::sensors::ble_profile::Profile::HeartRate);
    attach_course_room(&mut runtime);
    runtime.service_course(&mut phone.files, 0);
    assert_eq!(runtime.course().unwrap().points(), old.points());
    let listed = phone.courses();
    assert!(
        listed.contains(r#""id":1,"name":"KEPT BEFORE","#),
        "{listed}"
    );
    assert!(listed.contains(r#""active":true"#), "{listed}");
}
