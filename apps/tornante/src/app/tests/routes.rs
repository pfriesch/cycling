//! Which route to ride, asked as a ride starts from Home.
use super::phone::{Upload, loop_gpx};
use super::*;
use crate::screens::setup::{Note, Title};
use crate::screens::workout::Page;
use device_api::server::Method;

impl Upload {
    /// Home, with these routes kept and none loaded.
    fn at_home_with(names: &[&str]) -> Self {
        let mut rider = Self::new();
        for name in names {
            let gpx = loop_gpx(name, 40);
            let (status, body) =
                rider.request(Method::Put, "/api/courses", "", gpx.as_bytes(), 512);
            assert_eq!(status, 201, "{body}");
        }
        rider.runtime.navigation.go(To::Page(Page::Home));
        rider.runtime.compose_shown();
        rider
    }

    fn press(&mut self, role: Role) {
        self.now += 400;
        let now = self.now;
        self.runtime
            .input_received(press(role), now, now, &mut self.sensors);
        self.runtime.compose_shown();
    }

    fn page(&self) -> Page {
        self.runtime.navigation.page()
    }

    fn active(&self) -> Option<u32> {
        Some(self.runtime.courses()?.active()?.id)
    }

    /// The focused row, counted from "No route".
    fn focused(&self) -> usize {
        let setup = self.runtime.setup.shown();
        assert_eq!(setup.title, Title::Route);
        let row = setup.rows.iter().flatten().find(|row| row.focused);
        match row.expect("a row focused").note {
            Note::Route(index) => usize::from(index) + 1,
            _ => 0,
        }
    }
}

#[test]
fn without_a_route_kept_ride_starts_at_once() {
    let mut rider = Upload::at_home_with(&[]);
    rider.press(Role::Act);
    assert_eq!(rider.page(), Page::Ride);
}

#[test]
fn it_opens_on_no_route_while_none_is_loaded_and_on_the_loaded_one_after() {
    let mut rider = Upload::at_home_with(&["Lakeside", "Cerro"]);
    rider.press(Role::Act);
    assert_eq!(rider.page(), Page::Setup);
    assert_eq!(rider.focused(), 0);
    rider.press(Role::Back);
    assert_eq!(rider.page(), Page::Home);
    assert!(rider.runtime.starting.is_none());
    let id = rider.runtime.courses().unwrap().entries()[1].id;
    let now = rider.now;
    rider
        .runtime
        .select_course(&mut rider.files, Some(id), now)
        .unwrap();
    rider.press(Role::Act);
    assert_eq!(rider.focused(), 2);
}

#[test]
fn the_choice_is_loaded_and_the_ride_starts() {
    let mut rider = Upload::at_home_with(&["Lakeside", "Cerro"]);
    rider.press(Role::Act);
    rider.press(Role::Move);
    rider.press(Role::Move);
    rider.press(Role::Act);
    assert_eq!(rider.page(), Page::Setup, "the card is not read yet");
    rider.runtime.service_routes(&mut rider.files, rider.now);
    assert_eq!(rider.page(), Page::Ride);
    let entries = rider.runtime.courses().unwrap().entries();
    assert_eq!(rider.active(), Some(entries[1].id));
    assert_eq!(rider.points().len(), 40);
}

#[test]
fn a_card_that_fails_keeps_a_route_on_the_page_but_no_route_still_rides() {
    let mut rider = Upload::at_home_with(&["Lakeside", "Cerro"]);
    let id = rider.runtime.courses().unwrap().entries()[0].id;
    let now = rider.now;
    rider
        .runtime
        .select_course(&mut rider.files, Some(id), now)
        .unwrap();
    let mut blank = tornante_domain::testing::Region::default();
    rider.press(Role::Act);
    rider.press(Role::Move);
    rider.press(Role::Act);
    rider.runtime.service_routes(&mut blank, rider.now);
    assert_eq!(rider.page(), Page::Setup);
    assert_eq!(rider.active(), Some(id));
    rider.press(Role::Move);
    assert_eq!(rider.focused(), 0);
    rider.press(Role::Act);
    rider.runtime.service_routes(&mut blank, rider.now);
    assert_eq!(rider.page(), Page::Ride);
    assert!(rider.points().is_empty(), "no course is followed");
}

#[test]
fn a_route_waits_out_a_phone_upload() {
    let mut rider = Upload::at_home_with(&["Lakeside"]);
    rider.press(Role::Act);
    rider.press(Role::Move);
    let gpx = loop_gpx("Cerro", 400);
    rider.begin(Method::Put, "/api/courses", "", gpx.as_bytes(), 64);
    while !rider.runtime.phone_uploading() {
        rider.step();
    }
    rider.press(Role::Act);
    rider.runtime.service_routes(&mut rider.files, rider.now);
    assert_eq!(rider.page(), Page::Setup);
    assert_eq!(rider.active(), None);
    let (status, body) = rider.answer();
    assert_eq!(status, 201, "{body}");
}
