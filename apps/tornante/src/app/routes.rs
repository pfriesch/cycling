//! Which route to ride, asked as a ride starts from Home while the library
//! (`kept::library`) keeps any: "No route", then each route, the focus on
//! the one loaded. ACT or a tap loads the choice and starts the ride; BACK
//! goes Home and starts nothing. The list is a level of `super::setup`.
use super::Runtime;
use super::course::course_changed;
use super::navigation::To;
use crate::compose::input::Plan;
use crate::screens::setup::Route;
use device_api::bulk::ReadWrite;
use device_api::input::Role;
use firmware_services::why;
use tornante_domain::kept::library::{COURSES, Entry};
use tornante_draw::chrome::Tone;

/// The ride the rider is starting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Starting {
    plan: Plan,
    /// The route chosen (`Some(None)` for no route), until the next service
    /// step, which has the card.
    chosen: Option<Option<u32>>,
}

impl Runtime {
    /// Start `plan` from Home, once the rider has said on which route.
    pub(super) fn start_from_home(&mut self, plan: Plan, held: bool, pressed_at: u64, now: u64) {
        if held || !self.can_start() || self.kept_routes().is_empty() {
            return self.start_plan(plan, held, pressed_at, now);
        }
        self.starting = Some(Starting { plan, chosen: None });
        let loaded = self.courses().and_then(|library| {
            let id = library.active()?.id;
            library.entries().iter().position(|entry| entry.id == id)
        });
        self.open_routes(loaded.map_or(0, |index| index + 1));
        self.display.redraw();
    }

    fn start_plan(&mut self, plan: Plan, held: bool, pressed_at: u64, now: u64) {
        match plan {
            Plan::Today => self.ride_workout(held, pressed_at, now),
            Plan::Free => self.ride_press(Role::Act, held, pressed_at, now),
        }
    }

    fn kept_routes(&self) -> &[Entry] {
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
            Some(Route::of(entry, loaded))
        })
    }

    pub(super) fn choose_route(&mut self, row: usize) {
        let route = match row.checked_sub(1) {
            None => None,
            Some(index) => match self.kept_routes().get(index) {
                Some(entry) => Some(entry.id),
                None => return,
            },
        };
        if let Some(starting) = &mut self.starting {
            starting.chosen = Some(route);
        }
    }

    pub(super) fn leave_routes(&mut self) {
        self.starting = None;
        self.navigation.go(To::Home);
    }

    /// Load the route chosen and start the ride.
    pub(super) fn service_routes(&mut self, media: &mut impl ReadWrite, now: u64) {
        // The terminal starts rides too.
        if !self.routes_open() || self.recorder_busy() {
            self.starting = None;
            return;
        }
        let Some(Starting {
            plan,
            chosen: Some(route),
        }) = self.starting
        else {
            return;
        };
        self.starting = Some(Starting { plan, chosen: None });
        self.display.redraw();
        // The upload builds its course where the loaded one is. The ride
        // that starts without a route refuses it.
        if route.is_some() && self.phone_uploading() {
            return self.navigation.toast("PHONE UPLOADING", Tone::Warn, now);
        }
        let selected = self.select_course(media, route, now);
        why!("routes.ride", route, selected);
        if selected.is_err() {
            if route.is_some() {
                return self.navigation.toast("ROUTE NOT LOADED", Tone::Alert, now);
            }
            // A card that takes no write never keeps the rider from riding.
            if let Some(track) = self.track.as_deref_mut() {
                track.kept.unload(track.course);
                course_changed(track, media);
            }
        }
        self.leave_routes();
        self.start_plan(plan, false, now, now);
    }
}
