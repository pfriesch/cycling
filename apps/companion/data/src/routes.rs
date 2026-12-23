//! The routes on the bike computer: `/api/courses`, the library it keeps
//! (`apps/tornante/src/app/phone/courses.rs`).

use crate::device::{body, response};
use crate::shapes::{Outcome, Route, Routes};
use serde::Deserialize;

#[derive(Deserialize)]
struct Library {
    store: String,
    max: usize,
    courses: Vec<Course>,
}

#[derive(Deserialize)]
struct Course {
    id: u32,
    name: String,
    distance_m: u64,
    ascent_m: u64,
    active: bool,
}

/// What the list says while the card's own list is not read.
fn note(store: &str) -> &'static str {
    match store {
        "kept" => "",
        "reading" => "The bike computer is still reading its card. Try again in a moment.",
        "damaged" => "The bike computer's route list cannot be read.",
        "foreign" => "The bike computer's routes are from another firmware version.",
        _ => "Tornante keeps routes on its memory card, and it has no formatted card.",
    }
}

fn detail(course: &Course) -> String {
    let distance = format!("{:.1} km", course.distance_m as f64 / 1000.0);
    // A file without elevations has no climb to show.
    if course.ascent_m == 0 { distance } else { format!("{distance} · {} m up", course.ascent_m) }
}

/// `GET /api/courses`, oldest first. A firmware without the library answers
/// 404: `known` is false, and the screen shows its one course.
pub fn parse(raw: &str) -> Result<Routes, String> {
    if matches!(response(raw)?.status, 404 | 405) {
        return Ok(Routes { known: false, full: false, summary: String::new(), note: String::new(), routes: Vec::new() });
    }
    let library: Library = serde_json::from_str(body(raw)?).map_err(|e| format!("the bike computer's routes did not read: {e}"))?;
    let count = library.courses.len();
    Ok(Routes {
        known: true,
        full: count >= library.max,
        summary: format!("{count} of {} routes", library.max),
        note: note(&library.store).into(),
        routes: library
            .courses
            .iter()
            .map(|course| Route { id: f64::from(course.id), name: course.name.clone(), detail: detail(course), active: course.active })
            .collect(),
    })
}

/// `DELETE /api/courses/<id>`'s reply.
pub fn dropped(raw: &str) -> Result<Outcome, String> {
    match response(raw)?.status {
        200..=299 => Ok(Outcome { ok: true, text: "Route deleted".into() }),
        404 => Err("The bike computer no longer has this route.".into()),
        409 | 503 => Err("The bike computer could not delete the route now. It may be on a ride or still reading its card.".into()),
        status => Err(format!("The bike computer answered {status}.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(status: &str, body: &str) -> String {
        format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{body}", body.len())
    }

    const TWO: &str = r#"{"store":"kept","max":5,"courses":[
        {"id":1,"name":"HILL LOOP","distance_m":42100,"ascent_m":610,"source":"gpx","active":true,"start_lat":50.0810000,"start_lon":14.4280000},
        {"id":3,"name":"FLAT","distance_m":2450,"ascent_m":0,"source":"gpx","active":false,"start_lat":-33.8700000,"start_lon":151.2100000}]}"#;

    #[test]
    fn reads_the_routes_kept_and_the_loaded_one() {
        let routes = parse(&reply("200 OK", TWO)).unwrap();
        assert!(routes.known && !routes.full);
        assert_eq!((routes.summary.as_str(), routes.note.as_str()), ("2 of 5 routes", ""));
        let hill = &routes.routes[0];
        assert_eq!((hill.id, hill.name.as_str(), hill.detail.as_str(), hill.active), (1.0, "HILL LOOP", "42.1 km · 610 m up", true));
        let flat = &routes.routes[1];
        assert_eq!((flat.detail.as_str(), flat.active), ("2.5 km", false));
    }

    #[test]
    fn a_full_library_says_so() {
        let course = r#"{"id":1,"name":"R","distance_m":1,"ascent_m":0,"active":false}"#;
        let body = format!(r#"{{"store":"kept","max":5,"courses":[{}]}}"#, [course; 5].join(","));
        assert!(parse(&reply("200 OK", &body)).unwrap().full);
    }

    #[test]
    fn a_missing_card_is_explained_and_an_older_firmware_is_not_an_error() {
        let routes = parse(&reply("200 OK", r#"{"store":"unavailable","max":5,"courses":[]}"#)).unwrap();
        assert!(routes.known && routes.note.contains("no formatted card"));
        assert!(!parse(&reply("404 Not Found", "")).unwrap().known);
        assert!(parse(&reply("500 Internal Server Error", "")).is_err());
    }

    #[test]
    fn a_delete_says_what_came_of_it() {
        assert!(dropped(&reply("200 OK", "{}")).unwrap().ok);
        assert!(dropped(&reply("404 Not Found", "")).err().unwrap().contains("no longer"));
        assert!(dropped(&reply("503 Service Unavailable", r#"{"error":"ride"}"#)).err().unwrap().contains("ride"));
    }
}
