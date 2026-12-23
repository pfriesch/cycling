//! The Route page: choosing the route to follow, from Home and on a ride.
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

    fn open_routes(&mut self) {
        self.runtime.open_route_page(self.now);
        self.runtime.compose_shown();
    }

    /// The step that loads the choice.
    fn load(&mut self) {
        self.runtime.service_routes(&mut self.files, self.now);
    }

    fn id(&self, index: usize) -> u32 {
        self.runtime.courses().unwrap().entries()[index].id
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
fn a_ride_starts_at_once_with_routes_kept() {
    let mut rider = Upload::at_home_with(&["Lakeside"]);
    rider.press(Role::Act);
    assert_eq!(rider.page(), Page::Ride);
}

#[test]
fn without_a_route_kept_the_page_does_not_open() {
    let mut rider = Upload::at_home_with(&[]);
    rider.open_routes();
    assert_eq!(rider.page(), Page::Home);
}

#[test]
fn a_choice_is_loaded_and_goes_home_and_the_page_opens_on_it_after() {
    let mut rider = Upload::at_home_with(&["Lakeside", "Cerro"]);
    rider.open_routes();
    assert_eq!(rider.focused(), 0, "none is loaded");
    rider.press(Role::Move);
    rider.press(Role::Move);
    rider.press(Role::Act);
    rider.load();
    assert_eq!(rider.page(), Page::Home);
    assert_eq!(rider.active(), Some(rider.id(1)));
    assert_eq!(rider.points().len(), 40);

    rider.open_routes();
    assert_eq!(rider.focused(), 2);
    rider.press(Role::Back);
    rider.load();
    assert_eq!(rider.page(), Page::Home);
    assert_eq!(rider.active(), Some(rider.id(1)), "BACK changes nothing");

    rider.open_routes();
    rider.press(Role::Move);
    rider.press(Role::Act);
    rider.load();
    assert_eq!(rider.active(), None);
    assert!(rider.points().is_empty());
}

#[test]
fn on_a_ride_a_choice_goes_back_to_it() {
    let mut rider = Upload::at_home_with(&["Lakeside"]);
    rider.press(Role::Act);
    let now = rider.now;
    tick(
        &mut rider.runtime,
        &mut rider.journal,
        &mut rider.sensors,
        now,
    );
    assert!(rider.runtime.ride.open());
    rider.open_routes();
    rider.press(Role::Move);
    rider.press(Role::Act);
    rider.load();
    assert_eq!(rider.page(), Page::Ride);
    assert_eq!(rider.active(), Some(rider.id(0)));
}

#[test]
fn a_card_that_fails_stays_on_the_page() {
    let mut rider = Upload::at_home_with(&["Lakeside"]);
    rider.open_routes();
    rider.press(Role::Move);
    rider.press(Role::Act);
    let mut blank = tornante_domain::testing::Region::default();
    rider.runtime.service_routes(&mut blank, rider.now);
    assert_eq!(rider.page(), Page::Setup);
    assert_eq!(rider.active(), None);
}

#[test]
fn a_route_waits_out_a_phone_upload() {
    let mut rider = Upload::at_home_with(&["Lakeside"]);
    rider.open_routes();
    rider.press(Role::Move);
    let gpx = loop_gpx("Cerro", 400);
    rider.begin(Method::Put, "/api/courses", "", gpx.as_bytes(), 64);
    while !rider.runtime.phone_uploading() {
        rider.step();
    }
    rider.press(Role::Act);
    rider.load();
    assert_eq!(rider.page(), Page::Setup);
    assert_eq!(rider.active(), None);
    let (status, body) = rider.answer();
    assert_eq!(status, 201, "{body}");
}

#[test]
fn a_route_deleted_by_the_phone_leaves_the_focus_on_the_last_one() {
    let mut rider = Upload::at_home_with(&["Lakeside", "Cerro"]);
    rider.open_routes();
    rider.press(Role::Move);
    rider.press(Role::Move);
    let path = std::format!("/api/courses/{}", rider.id(1));
    assert_eq!(rider.request(Method::Delete, &path, "", b"", 1).0, 204);
    rider.press(Role::Act);
    rider.load();
    assert_eq!(rider.active(), Some(rider.id(0)));
}

#[test]
fn a_route_s_outline_arrives_on_its_row_and_redraws_the_page() {
    let mut rider = Upload::new();
    rider.ready_bulk();
    let gpx = loop_gpx("Lakeside", 40);
    let (status, body) = rider.request(Method::Put, "/api/courses", "", gpx.as_bytes(), 512);
    assert_eq!(status, 201, "{body}");
    rider.runtime.navigation.go(To::Page(Page::Home));
    rider.runtime.compose_shown();
    rider.open_routes();
    assert_eq!(rider.page(), Page::Setup);
    let shown = rider.runtime.setup.shown();
    let row = shown
        .rows
        .iter()
        .flatten()
        .find(|row| matches!(row.note, Note::Route(_)));
    let note = row.expect("a route row").note;
    let Note::Route(index) = note else {
        panic!("not a route row: {note:?}");
    };
    assert!(
        shown.routes[usize::from(index)].unwrap().outline.is_none(),
        "not read yet"
    );
    rider.runtime.display = crate::app::presentation::Display::Active { next_frame_ms: 123 };
    rider.runtime.service_course(&mut rider.files, rider.now);
    match rider.runtime.display {
        crate::app::presentation::Display::Active { next_frame_ms } => {
            assert_eq!(next_frame_ms, 0, "the page redraws");
        }
        _ => panic!("display not active"),
    }
    let outline = rider.runtime.setup.shown().routes[usize::from(index)]
        .unwrap()
        .outline
        .expect("the outline is on the row");
    assert!(outline.points().len() >= 2);
}
