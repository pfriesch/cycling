//! The Route page, from Home's route row and the swipe-down sheet, on a ride
//! too: "No route", then each route the library (`kept::library`) keeps, the
//! focus on the one loaded. ACT or a tap loads the choice and goes back to
//! the ride, or Home; BACK goes back and changes nothing. The list is a
//! level of `super::setup`.
use super::Runtime;
use super::navigation::To;
use crate::screens::setup::Route;
use crate::screens::workout::Page;
use device_api::bulk::ReadWrite;
use firmware_services::why;
use tornante_domain::kept::library::{COURSES, Entry};
use tornante_draw::chrome::Tone;

impl Runtime {
    pub(super) fn open_route_page(&mut self, now: u64) {
        self.display.redraw();
        if self.kept_routes().is_empty() {
            return self.navigation.toast("ADD IN THE APP", Tone::Info, now);
        }
        self.route_choice = None;
        let routes = self.routes();
        let loaded = routes
            .iter()
            .position(|route| route.is_some_and(|route| route.loaded));
        self.open_routes(loaded.map_or(0, |index| index + 1));
    }

    pub(super) fn kept_routes(&self) -> &[Entry] {
        self.courses().map_or(&[], |library| library.entries())
    }

    /// The focused row and how many there are: "No route" and each route
    /// kept. The phone may have deleted a route since `row` took the focus.
    pub(super) fn route_focus(&self, row: usize) -> (usize, usize) {
        let rows = 1 + self.kept_routes().len();
        (row.min(rows - 1), rows)
    }

    pub(super) fn routes(&self) -> [Option<Route>; COURSES] {
        let loaded = self.courses().and_then(|library| library.active());
        core::array::from_fn(|index| {
            let entry = self.kept_routes().get(index)?;
            let loaded = loaded.is_some_and(|loaded| loaded.id == entry.id);
            let outline = self
                .track
                .as_deref()
                .and_then(|track| track.kept.outline(entry.key));
            Some(Route::of(entry, loaded, outline))
        })
    }

    /// Take the route at `row`, once the next service step has the card.
    pub(super) fn choose_route(&mut self, row: usize) {
        self.route_choice = match row.checked_sub(1) {
            None => Some(None),
            Some(index) => self.kept_routes().get(index).map(|entry| Some(entry.id)),
        };
    }

    pub(super) fn leave_routes(&mut self) {
        self.route_choice = None;
        self.navigation.go(match self.ride.open() {
            true => To::Page(Page::Ride),
            false => To::Home,
        });
    }

    /// Load the route chosen. A ride under way joins it as any ride does,
    /// though it had arrived or stopped following before.
    pub(super) fn service_routes(&mut self, media: &mut impl ReadWrite, now: u64) {
        let choice = self.route_choice.take();
        let Some(route) = choice.filter(|_| self.routes_open()) else {
            return;
        };
        self.display.redraw();
        // The upload builds its course where the loaded one is.
        if self.phone_uploading() {
            return self.navigation.toast("PHONE UPLOADING", Tone::Warn, now);
        }
        let selected = self.select_course(media, route, now);
        why!("routes.chosen", route, selected);
        if selected.is_err() {
            return self.navigation.toast("ROUTE NOT LOADED", Tone::Alert, now);
        }
        self.leave_routes();
        if self.ride.open() {
            let words = route.map_or("COURSE OFF", |_| "ROUTE LOADED");
            self.navigation.toast(words, Tone::Info, now);
        }
    }
}
