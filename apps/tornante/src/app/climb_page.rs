//! The climb and segment pages that follow the road: near a climb, or once
//! one is under way, the ride screen turns to Climb map on a course and to
//! Climb elsewhere, and goes back to the page the rider was on once the road
//! is clear. A segment near or under way turns it to Segment, before any
//! climb. A rider who pages away keeps the page they chose until the next
//! climb or segment.
use super::Runtime;
use super::navigation::To;
use crate::screens::ride::RidePage;
use crate::screens::workout::Page;
use firmware_services::why;
use tornante_domain::ride::log::Status;

/// The climb or segment the pages last turned for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Near {
    /// The map's, up to this odometer distance.
    Course { top_mm: u64 },
    /// The barometer's.
    Barometer,
    /// A segment, by its place in the list.
    Segment { index: u8 },
}

#[derive(Default)]
#[cfg_attr(not(target_os = "none"), derive(Debug))]
pub(super) struct ClimbPages {
    near: Option<Near>,
    /// The page the road took the rider from, while they stay on its page.
    from: Option<RidePage>,
}

state!(ClimbPages { near, from });

impl ClimbPages {
    pub(super) const fn new() -> Self {
        Self {
            near: None,
            from: None,
        }
    }
}

const fn follows_road(page: RidePage) -> bool {
    matches!(
        page,
        RidePage::Climb | RidePage::ClimbMap | RidePage::Segment
    )
}

impl Runtime {
    /// The course followed has a climb near or under way.
    pub(super) fn course_climb(&self) -> bool {
        self.following() && super::lookahead::pinned_of(&self.lookahead).is_some()
    }

    fn near(&self) -> Option<Near> {
        if let Some(index) = self.race.index() {
            return Some(Near::Segment { index });
        }
        if let Some(pin) = super::lookahead::pinned_of(&self.lookahead) {
            return Some(Near::Course { top_mm: pin.top_mm });
        }
        let climbing = self.ride.climbs().climbing().is_some();
        climbing.then_some(Near::Barometer)
    }

    /// Turn to the climb's page or back. Paused or off the ride screen
    /// nothing turns, and what the road did meanwhile counts on return.
    pub(super) fn follow_climb(&mut self) {
        let shown = self.navigation.page() == Page::Ride
            && self.ride.active().status() == Status::Recording;
        if !shown {
            if !self.recorder_busy() {
                self.climb_pages = ClimbPages::new();
            }
            return;
        }
        let page = self.navigation.ride_page();
        let deck = self.ride_pages();
        if !follows_road(page) {
            self.climb_pages.from = None;
        }
        let near = self.near();
        let before = core::mem::replace(&mut self.climb_pages.near, near);
        let new = match (before, near) {
            (None, Some(_)) => true,
            (Some(before), Some(near @ Near::Segment { .. })) => before != near,
            // Over the top and straight into the next one.
            (Some(Near::Course { top_mm: last }), Some(Near::Course { top_mm })) => {
                last < self.ride.totals().distance_mm() && top_mm > last
            }
            _ => false,
        };
        let segment = matches!(near, Some(Near::Segment { .. }));
        let opens = [RidePage::Segment, RidePage::ClimbMap, RidePage::Climb]
            .into_iter()
            .find(|&page| deck.contains(page));
        let to = if near.is_none() {
            before.and(self.climb_pages.from.take())
        } else if new && !follows_road(page) {
            self.climb_pages.from = opens.and(Some(page));
            opens
        } else if new && segment {
            // From a climb's page; one the rider chose is where they return.
            self.climb_pages.from.get_or_insert(page);
            opens
        } else if follows_road(page) && !deck.contains(page) {
            // The map lost the climb, or the segment ended on one: the next
            // page still follows it.
            opens
        } else {
            None
        };
        if let Some(to) = to.filter(|&to| to != page && deck.contains(to)) {
            why!("ride_page.climb", from = page, to);
            self.navigation.go(To::RidePage(to));
        }
    }
}
