//! The bike computer's `/api/course` reply: the route currently loaded for
//! navigation.

use crate::shapes::Course;
use serde::Deserialize;

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    store: String,
    #[serde(default)]
    loaded: bool,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    points: f64,
    #[serde(default)]
    distance_m: f64,
}

pub fn parse(body: &str) -> Result<Course, String> {
    let raw: Raw = serde_json::from_str(body)
        .map_err(|e| format!("the bike computer's course did not read: {e}"))?;
    Ok(Course {
        loaded: raw.loaded,
        name: raw.name.unwrap_or_default(),
        distance: if raw.loaded {
            format!("{:.1} km", raw.distance_m / 1000.0)
        } else {
            String::new()
        },
        points: raw.points,
        store: if raw.store.is_empty() {
            "kept".into()
        } else {
            raw.store
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_loaded_course() {
        let course = parse(r#"{"store":"kept","loaded":true,"name":"Morning loop","points":128,"distance_m":48312}"#).unwrap();
        assert!(course.loaded);
        assert_eq!(course.name, "Morning loop");
        assert_eq!(course.distance, "48.3 km");
        assert_eq!(course.points, 128.0);
    }

    #[test]
    fn reads_an_empty_course() {
        let course = parse(r#"{"store":"unavailable","loaded":false}"#).unwrap();
        assert!(!course.loaded);
        assert_eq!(course.store, "unavailable");
    }
}
