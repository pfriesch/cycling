//! Touch routing, after UIKit's: hit-testing, and gesture recognizers that
//! see a touch before the control under it.
//!
//! - Hit-testing: when a finger lands, the screen names what lies under it
//!   ([`Hit`]): the control (a card, tile or row), whether the page takes
//!   swipes and which way it pulls. The contact stays bound to that hit
//!   until it lifts, wherever the finger goes (UIKit's `UITouch.view`).
//! - Arbitration: the page's pull, the page's swipe and the control's tap
//!   compete for the contact, and one wins. Ten pixels of travel the way the
//!   page pulls give it to the pull, as much mostly sideways travel to the
//!   page's swipe, and leaving the tap slop any other way loses it for all.
//!   The control under the finger, pressed as it lands, is told it is
//!   cancelled, never activated (`cancelsTouchesInView`).
//!
//! Focus is not touch. Buttons go to the focused control, the press events'
//! first responder; a touch moves focus only by activating a control, and
//! scrolling never does.
//!
//! A contact that outlives its screen ([`Owner`]: a page, a ride page, a
//! sheet opening or closing) is cancelled and gives nothing until the
//! finger lifts. A `Cancel` during a contact blocks it too, because input
//! may have been lost and a later point would otherwise look like a fresh
//! touch; with no contact it changes nothing. Producers end a cancelled
//! contact with a `Release` (see `Input::Cancel`). One that does not still
//! loses only that contact: a `Touch` at least `STALE_CONTACT_MS` after the
//! last touch edge starts a new one, while a finger that keeps reporting
//! stays blocked.
use device_api::input::{Point, STALE_CONTACT_MS};
use firmware_shell::input::Input;
use heapless::Vec;

/// A tap moves less than this in either axis.
const TAP_SLOP: i32 = 16;
/// The finger travels this far along an axis before a pull or a swipe claims
/// the contact (UIScrollView's pan hysteresis).
pub const DRAG_SLOP: i32 = 10;
/// Longer contacts are holds, not taps.
const TAP_MAX_MS: u64 = 600;
/// A contact this long, still within the tap slop, is a long press.
pub const HOLD_MS: u64 = 1_000;
/// A swipe travels at least this far sideways...
const SWIPE_MIN: i32 = 48;
/// ...at least twice as far as up or down, within this time.
const SWIPE_MAX_MS: u64 = 1000;
const PULL_MIN: i32 = 40;

/// With large targets a gloved finger may roll and rest longer: these take
/// the place of `TAP_SLOP`, `DRAG_SLOP` and `TAP_MAX_MS`.
const GLOVE_SLOP: i32 = 28;
const GLOVE_DRAG_SLOP: i32 = 20;
const GLOVE_TAP_MAX_MS: u64 = 950;
/// With hold to confirm, a finger rests this long before its control acts.
pub const DWELL_MS: u64 = 800;
/// The steps the dwell's bar fills in.
pub const DWELL_STEPS: u8 = 8;

/// How touches are judged, as the rider set it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Feel {
    /// Large targets: more slop, longer taps.
    pub large: bool,
    /// Hold to confirm: a control acts once the finger has rested on it,
    /// before it lifts, and a tap does nothing.
    pub dwell: bool,
}

impl Feel {
    const fn tap_slop(self) -> i32 {
        if self.large { GLOVE_SLOP } else { TAP_SLOP }
    }

    const fn drag_slop(self) -> i32 {
        if self.large {
            GLOVE_DRAG_SLOP
        } else {
            DRAG_SLOP
        }
    }

    const fn tap_max_ms(self) -> u64 {
        if self.large {
            GLOVE_TAP_MAX_MS
        } else {
            TAP_MAX_MS
        }
    }
}

/// What the screen showed when an edge arrived; a contact that began under
/// one owner never completes under another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Owner(pub u32);

/// Something a tap acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// The map, which a long press stops following the course.
    Map,
    /// The course sign on a data page, which opens the map.
    Sign,
    /// The sensor menu, which finds its own target where the finger landed.
    Menu(Point),
    /// A tile of a built-in screen: what it asks for, and where focus rests
    /// after.
    Composed(crate::compose::input::Action, crate::compose::input::Focus),
    Key(device_api::input::Role),
    Level {
        left: u16,
        right: u16,
    },
}

impl Control {
    pub const fn tracks(self) -> bool {
        matches!(self, Self::Level { .. })
    }
}

/// What lies under a finger as it lands, deepest first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hit {
    pub control: Option<Control>,
    /// The page takes sideways swipes.
    pub swipes: bool,
    pub pull: Option<Pull>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pull {
    Down,
    Up,
}

/// A swipe's direction, named by what it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swipe {
    /// Finger moved right to left: show what comes after.
    Next,
    /// Finger moved left to right: show what came before.
    Previous,
}

/// What a contact tells the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchEvent {
    /// The control shows as pressed.
    Pressed(Control),
    /// It no longer does, and nothing happens.
    Released(Control),
    /// The finger lifted on it: act.
    Activated(Control),
    /// The finger rested a second on it before lifting.
    Hold(Control),
    Swipe(Swipe),
    Pull(Pull),
    Drag(Control, Point),
}

/// The events of one edge: at most a release and an activation.
pub type Events = Vec<TouchEvent, 3>;

/// Who won the contact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Claim {
    /// Still open: a tap, a hold, a pull or a swipe may yet win.
    Open,
    /// Sideways travel: a swipe if it lifts as one.
    Sideways,
    Vertical,
    Track,
    /// A contact control took it, or the finger left the slop with no one
    /// to claim it: nothing more comes of it.
    Spent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Contact {
    #[default]
    Idle,
    Down {
        owner: Owner,
        hit: Hit,
        start: Point,
        last: Point,
        since: u64,
        claim: Claim,
        /// The control shows as pressed.
        pressed: bool,
    },
    /// Ignore everything until the finger lifts.
    Blocked {
        /// The last touch edge of the blocked contact.
        last: u64,
        /// Cancelled input: a `Touch` after a stale gap is a new contact,
        /// for producers that cannot report the lift.
        cancelled: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Touches {
    contact: Contact,
    feel: Feel,
}

impl Default for Touches {
    fn default() -> Self {
        Self::new()
    }
}

impl Touches {
    pub const fn new() -> Self {
        Self {
            contact: Contact::Idle,
            feel: Feel {
                large: false,
                dwell: false,
            },
        }
    }

    pub fn set_feel(&mut self, feel: Feel) {
        self.feel = feel;
    }

    /// Time passes under a resting finger: with hold to confirm, the control
    /// it rests on acts once it has been `DWELL_MS`, and the lift that
    /// follows does nothing.
    pub fn rest(&mut self, now: u64, owner: Owner) -> Events {
        let mut events = Events::new();
        if self.dwelt(now) != Some(DWELL_STEPS) {
            return events;
        }
        let Contact::Down {
            owner: began,
            hit,
            last,
            claim,
            pressed,
            ..
        } = &mut self.contact
        else {
            return events;
        };
        if *began != owner {
            return events;
        }
        *pressed = false;
        if let Some(control) = hit.control {
            let _ = events.push(TouchEvent::Released(control));
            if control.tracks() {
                *claim = Claim::Track;
                let _ = events.push(TouchEvent::Drag(control, *last));
            } else {
                *claim = Claim::Spent;
                let _ = events.push(TouchEvent::Activated(control));
            }
        }
        events
    }

    /// How far a finger waiting for hold to confirm has got, out of
    /// `DWELL_STEPS`; none while no control waits.
    pub fn dwelt(&self, now: u64) -> Option<u8> {
        match self.contact {
            Contact::Down {
                since,
                claim: Claim::Open,
                pressed: true,
                ..
            } if self.feel.dwell => {
                let steps = now.saturating_sub(since) * u64::from(DWELL_STEPS) / DWELL_MS;
                Some(steps.min(u64::from(DWELL_STEPS)) as u8)
            }
            _ => None,
        }
    }

    /// Feed one input edge seen under `owner`; `hit` names what lies under a
    /// landing finger. Buttons pass by.
    pub fn feed(
        &mut self,
        input: Input,
        now: u64,
        owner: Owner,
        hit: impl FnOnce(Point) -> Hit,
    ) -> Events {
        let mut events = Events::new();
        // A contact that outlived its screen is over for this screen.
        if let Contact::Down { owner: began, .. } = self.contact
            && began != owner
        {
            self.cancel_into(&mut events);
            self.contact = Contact::Blocked {
                last: now,
                cancelled: false,
            };
        }
        if let (
            Input::Touch(_),
            Contact::Blocked {
                last,
                cancelled: true,
            },
        ) = (input, self.contact)
            && now.saturating_sub(last) >= STALE_CONTACT_MS
        {
            self.contact = Contact::Idle;
        }
        match (input, self.contact) {
            (Input::Touch(point), Contact::Idle) => {
                self.land(point, now, owner, hit(point), &mut events)
            }
            (Input::Touch(point), Contact::Down { .. }) => self.slide(point, &mut events),
            (Input::Release, Contact::Down { .. }) => self.lift(now, &mut events),
            (Input::Release, _) => self.contact = Contact::Idle,
            // Lost input mid-contact: drop the rest of it.
            (Input::Cancel, Contact::Down { .. } | Contact::Blocked { .. }) => {
                self.cancel_into(&mut events);
                self.contact = Contact::Blocked {
                    last: now,
                    cancelled: true,
                };
            }
            // The blocked contact is still reporting.
            (Input::Touch(_), Contact::Blocked { cancelled, .. }) => {
                self.contact = Contact::Blocked {
                    last: now,
                    cancelled,
                };
            }
            _ => {}
        }
        events
    }

    /// A finger rests on the screen.
    pub fn down(&self) -> bool {
        matches!(self.contact, Contact::Down { .. })
    }

    /// The control shown as pressed.
    pub fn pressed(&self) -> Option<Control> {
        match self.contact {
            Contact::Down {
                hit, pressed: true, ..
            } => hit.control,
            _ => None,
        }
    }

    fn land(&mut self, point: Point, now: u64, owner: Owner, hit: Hit, events: &mut Events) {
        let (mut pressed, mut claim) = (false, Claim::Open);
        match hit.control {
            Some(control) if control.tracks() && !self.feel.dwell => {
                let _ = events.push(TouchEvent::Drag(control, point));
                claim = Claim::Track;
            }
            Some(control) => {
                let _ = events.push(TouchEvent::Pressed(control));
                pressed = true;
            }
            None => {}
        }
        self.contact = Contact::Down {
            owner,
            hit,
            start: point,
            last: point,
            since: now,
            claim,
            pressed,
        };
    }

    fn slide(&mut self, point: Point, events: &mut Events) {
        let (tap_slop, drag_slop) = (self.feel.tap_slop(), self.feel.drag_slop());
        let Contact::Down {
            hit,
            start,
            last,
            claim,
            pressed,
            ..
        } = &mut self.contact
        else {
            return;
        };
        *last = point;
        let dx = i32::from(point.x) - i32::from(start.x);
        let dy = i32::from(point.y) - i32::from(start.y);
        if *claim == Claim::Track {
            if let Some(control) = hit.control {
                let _ = events.push(TouchEvent::Drag(control, point));
            }
            return;
        }
        if *claim == Claim::Open
            && hit.control == Some(Control::Map)
            && dy.abs() >= drag_slop
            && dy.abs() >= dx.abs()
        {
            if core::mem::take(pressed)
                && let Some(control) = hit.control
            {
                let _ = events.push(TouchEvent::Released(control));
            }
            *claim = Claim::Track;
            let _ = events.push(TouchEvent::Drag(Control::Map, *start));
            let _ = events.push(TouchEvent::Drag(Control::Map, point));
            return;
        }
        let pulled = match hit.pull {
            Some(Pull::Down) => dy,
            Some(Pull::Up) => -dy,
            None => 0,
        };
        if *claim == Claim::Open {
            let next = if pulled >= drag_slop && pulled > dx.abs() {
                Claim::Vertical
            } else if hit.swipes && dx.abs() >= drag_slop && dx.abs() > dy.abs() {
                Claim::Sideways
            } else if dx.abs() >= tap_slop || dy.abs() >= tap_slop {
                Claim::Spent
            } else {
                Claim::Open
            };
            if next != Claim::Open {
                *claim = next;
                if core::mem::take(pressed)
                    && let Some(control) = hit.control
                {
                    let _ = events.push(TouchEvent::Released(control));
                }
            }
        }
        if *claim == Claim::Vertical
            && pulled >= PULL_MIN
            && let Some(pull) = hit.pull
        {
            let _ = events.push(TouchEvent::Pull(pull));
            *claim = Claim::Spent;
        }
    }

    fn lift(&mut self, now: u64, events: &mut Events) {
        let Contact::Down {
            hit,
            start,
            last,
            since,
            claim,
            pressed,
            ..
        } = self.contact
        else {
            return;
        };
        self.contact = Contact::Idle;
        let held = now.saturating_sub(since);
        if pressed && let Some(control) = hit.control {
            let _ = events.push(TouchEvent::Released(control));
        }
        match (claim, hit.control) {
            (Claim::Open, _) if self.feel.dwell => {}
            (Claim::Open, Some(control)) if held <= self.feel.tap_max_ms() => {
                let _ = events.push(TouchEvent::Activated(control));
            }
            (Claim::Open, Some(control)) if held >= HOLD_MS => {
                let _ = events.push(TouchEvent::Hold(control));
            }
            (Claim::Sideways, _) => {
                let dx = i32::from(last.x) - i32::from(start.x);
                let dy = i32::from(last.y) - i32::from(start.y);
                if held <= SWIPE_MAX_MS && dx.abs() >= SWIPE_MIN && dx.abs() >= 2 * dy.abs() {
                    let swipe = if dx < 0 { Swipe::Next } else { Swipe::Previous };
                    let _ = events.push(TouchEvent::Swipe(swipe));
                }
            }
            (Claim::Track, Some(Control::Map)) => {
                let _ = events.push(TouchEvent::Released(Control::Map));
            }
            _ => {}
        }
    }

    /// The contact in progress is cancelled: its control is released.
    fn cancel_into(&mut self, events: &mut Events) {
        if let Contact::Down {
            hit,
            claim,
            pressed,
            ..
        } = self.contact
        {
            if pressed && let Some(control) = hit.control {
                let _ = events.push(TouchEvent::Released(control));
            }
            if claim == Claim::Track && hit.control == Some(Control::Map) {
                let _ = events.push(TouchEvent::Released(Control::Map));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TouchEvent::{Activated, Hold, Pressed, Released};

    const A: Owner = Owner(1);
    /// Home's workout card.
    const CARD: Control = Control::Composed(
        crate::compose::input::Action::Start(crate::compose::input::Plan::Today),
        crate::compose::input::Focus::Tile(6),
    );
    /// The workout page's time left, which extends the step.
    const EXTEND: Control = Control::Composed(
        crate::compose::input::Action::ExtendStep,
        crate::compose::input::Focus::Screen,
    );
    /// A card on a page without swipes.
    const STILL: Hit = Hit {
        control: Some(CARD),
        swipes: false,
        pull: None,
    };
    /// A control on a page that swipes.
    const ON_PAGE: Hit = Hit {
        control: Some(EXTEND),
        swipes: true,
        pull: None,
    };

    fn at(x: u16, y: u16) -> Input {
        Input::Touch(Point { x, y })
    }

    /// Land on `hit` at the first point, move through the rest over `ms`,
    /// then lift; every event in order.
    pub(super) fn contact(
        touches: &mut Touches,
        hit: Hit,
        points: &[(u16, u16)],
        ms: u64,
    ) -> std::vec::Vec<TouchEvent> {
        let step = ms / points.len() as u64;
        let mut events = std::vec::Vec::new();
        for (i, &(x, y)) in points.iter().enumerate() {
            events.extend(touches.feed(at(x, y), i as u64 * step, A, |_| hit));
        }
        events.extend(touches.feed(Input::Release, ms, A, |_| hit));
        events
    }

    #[test]
    fn a_quick_tap_activates_the_control_it_landed_on() {
        let mut t = Touches::default();
        let events = contact(&mut t, STILL, &[(100, 200), (104, 203)], 120);
        assert_eq!(events, [Pressed(CARD), Released(CARD), Activated(CARD)]);
        assert_eq!(t.pressed(), None);
        t.feed(at(100, 200), 0, A, |_| STILL);
        assert_eq!(t.pressed(), Some(CARD), "pressed as the finger lands");
        t.feed(Input::Release, 50, A, |_| STILL);
        // A hold between a tap and a long press is nothing.
        assert_eq!(
            contact(&mut t, STILL, &[(100, 200)], 900),
            [Pressed(CARD), Released(CARD)]
        );
    }

    #[test]
    fn sideways_travel_is_the_pages_swipe() {
        let mut t = Touches::default();
        let left = contact(&mut t, ON_PAGE, &[(200, 150), (150, 155), (90, 160)], 300);
        assert_eq!(
            left,
            [
                Pressed(EXTEND),
                Released(EXTEND),
                TouchEvent::Swipe(Swipe::Next)
            ]
        );
        let right = contact(&mut t, ON_PAGE, &[(40, 150), (120, 140)], 300);
        assert_eq!(right.last(), Some(&TouchEvent::Swipe(Swipe::Previous)));
        // Sideways on a page without swipes, past the slop: nothing.
        let none = contact(&mut t, STILL, &[(200, 150), (150, 152), (60, 155)], 200);
        assert_eq!(none, [Pressed(CARD), Released(CARD)]);
    }

    #[test]
    fn short_slow_or_diagonal_drags_are_nothing() {
        let mut t = Touches::default();
        for (points, ms) in [
            (&[(100, 100), (70, 100)][..], 200),
            (&[(200, 100), (100, 100)][..], 1500),
            (&[(200, 100), (140, 140)][..], 200),
            // Out and back is a drag that returned, not a tap.
            (&[(40, 80), (180, 80), (40, 80)][..], 150),
        ] {
            let events = contact(&mut t, ON_PAGE, points, ms);
            assert!(
                !events
                    .iter()
                    .any(|e| matches!(e, Activated(_) | TouchEvent::Swipe(_))),
                "{points:?} {events:?}"
            );
        }
    }

    #[test]
    fn a_still_second_is_a_long_press_and_a_wandering_one_is_nothing() {
        let mut t = Touches::default();
        let map = Hit {
            control: Some(Control::Map),
            swipes: true,
            pull: None,
        };
        let events = contact(&mut t, map, &[(100, 200), (103, 202), (101, 199)], 1_200);
        assert_eq!(events.last(), Some(&Hold(Control::Map)));
        let wandering = contact(&mut t, map, &[(100, 200), (130, 200), (100, 200)], 1_200);
        assert!(!wandering.contains(&Hold(Control::Map)));
    }

    #[test]
    fn a_drag_the_way_the_hit_pulls_pulls_the_sheet_once_and_spends_the_contact() {
        let mut t = Touches::default();
        let top = Hit {
            pull: Some(Pull::Down),
            ..ON_PAGE
        };
        let events = contact(
            &mut t,
            top,
            &[(120, 4), (122, 30), (124, 60), (124, 120)],
            300,
        );
        assert_eq!(
            events,
            [
                Pressed(EXTEND),
                Released(EXTEND),
                TouchEvent::Pull(Pull::Down)
            ],
            "the control under the finger lets go, and the pull comes once"
        );
        let up = contact(&mut t, top, &[(120, 200), (120, 100)], 200);
        assert!(!up.iter().any(|e| matches!(e, TouchEvent::Pull(_))));
        let sideways = contact(&mut t, top, &[(200, 4), (150, 20), (60, 30)], 200);
        assert_eq!(sideways.last(), Some(&TouchEvent::Swipe(Swipe::Next)));
        let close = Hit {
            pull: Some(Pull::Up),
            ..STILL
        };
        let events = contact(&mut t, close, &[(100, 250), (100, 230), (100, 190)], 200);
        assert!(events.contains(&TouchEvent::Pull(Pull::Up)));
    }

    #[test]
    fn a_tracking_control_follows_the_finger_from_where_it_lands() {
        let mut t = Touches::default();
        let bar = Control::Level {
            left: 10,
            right: 230,
        };
        let level = Hit {
            control: Some(bar),
            pull: Some(Pull::Up),
            ..Hit::default()
        };
        let events = contact(&mut t, level, &[(40, 50), (90, 52), (90, 10)], 200);
        assert_eq!(
            events,
            [
                TouchEvent::Drag(bar, Point { x: 40, y: 50 }),
                TouchEvent::Drag(bar, Point { x: 90, y: 52 }),
                TouchEvent::Drag(bar, Point { x: 90, y: 10 }),
            ],
            "no tap, no pull: the bar keeps the finger"
        );
    }

    #[test]
    fn cancel_blocks_until_the_finger_lifts() {
        let mut t = Touches::default();
        t.feed(at(200, 150), 0, A, |_| STILL);
        let cancelled = t.feed(Input::Cancel, 250, A, |_| STILL);
        assert_eq!(cancelled.to_vec(), [Released(CARD)]);
        // The rest of a swipe that lost its start must not read as a tap.
        assert!(t.feed(at(80, 150), 300, A, |_| ON_PAGE).is_empty());
        assert!(t.feed(Input::Release, 350, A, |_| ON_PAGE).is_empty());
        // The next contact is whole again.
        let tap = contact(&mut t, ON_PAGE, &[(50, 50)], 100);
        assert_eq!(tap.last(), Some(&Activated(EXTEND)));
        // A stray release or a button changes nothing.
        let button = Input::Press {
            role: device_api::input::Role::Move,
            code: 1,
        };
        assert!(t.feed(Input::Release, 200, A, |_| ON_PAGE).is_empty());
        assert!(t.feed(button, 210, A, |_| ON_PAGE).is_empty());
    }

    /// Each row: edges in order, each with the owner on screen then and its
    /// time, and whether the last edge activates the control.
    #[test]
    fn contacts_belong_to_the_screen_they_began_on() {
        const B: Owner = Owner(2);
        let stale = STALE_CONTACT_MS;
        type Row<'a> = (&'a str, &'a [(Input, Owner, u64)], bool);
        let table: &[Row] = &[
            (
                "begin on A, a button opens page or subview B, release",
                &[(at(50, 50), A, 0), (Input::Release, B, 100)],
                false,
            ),
            (
                "begin on A, move after navigating, release",
                &[
                    (at(50, 50), A, 0),
                    (at(52, 50), B, 50),
                    (Input::Release, B, 100),
                ],
                false,
            ),
            (
                "navigate, the finger rests past the stale time, moves, lifts",
                &[
                    (at(50, 50), A, 0),
                    (at(51, 50), B, 50),
                    (at(52, 50), B, 50 + 2 * stale),
                    (Input::Release, B, 60 + 2 * stale),
                ],
                false,
            ),
            (
                "begin, a sheet opens, release over it, dismiss, tap",
                &[
                    (at(50, 50), A, 0),
                    (Input::Release, B, 100),
                    (at(50, 50), A, 200),
                    (Input::Release, A, 300),
                ],
                true,
            ),
            (
                "begin on the sheet, it closes, release",
                &[(at(50, 50), B, 0), (Input::Release, A, 100)],
                false,
            ),
            (
                "idle Cancel, then a tap",
                &[
                    (Input::Cancel, A, 0),
                    (at(50, 50), A, 10),
                    (Input::Release, A, 100),
                ],
                true,
            ),
            (
                "Touch, Cancel, Touch without a gap, Release",
                &[
                    (at(50, 50), A, 0),
                    (Input::Cancel, A, 10),
                    (at(50, 50), A, 20),
                    (Input::Release, A, 100),
                ],
                false,
            ),
            (
                "Touch, Cancel, Release, then a tap",
                &[
                    (at(200, 50), A, 0),
                    (Input::Cancel, A, 10),
                    (Input::Release, A, 20),
                    (at(50, 50), A, 30),
                    (Input::Release, A, 100),
                ],
                true,
            ),
            (
                "Touch, Cancel, Touch after a stale gap, Release",
                &[
                    (at(200, 50), A, 0),
                    (Input::Cancel, A, 10),
                    (at(50, 50), A, 10 + stale),
                    (Input::Release, A, 100 + stale),
                ],
                true,
            ),
            (
                "Touch, Cancel, the release suppressed, a new Touch, Release",
                &[
                    (at(200, 50), A, 0),
                    (at(120, 50), A, 50),
                    (Input::Cancel, A, 60),
                    (at(50, 50), A, 60 + 3 * stale),
                    (Input::Release, A, 160 + 3 * stale),
                ],
                true,
            ),
            (
                "Cancel on a stale contact, then a tap",
                &[
                    (at(200, 50), A, 0),
                    (Input::Cancel, B, 10),
                    (Input::Release, B, 20),
                    (at(50, 50), B, 30),
                    (Input::Release, B, 100),
                ],
                true,
            ),
        ];
        for (what, edges, want) in table {
            let mut t = Touches::default();
            let mut last = Events::new();
            for &(input, owner, now) in edges.iter() {
                last = t.feed(input, now, owner, |_| ON_PAGE);
            }
            assert_eq!(last.contains(&Activated(EXTEND)), *want, "{what}");
        }
    }

    /// A cancelled finger that keeps sliding never fires on lift, however
    /// long it slides, as long as it keeps reporting.
    #[test]
    fn a_cancelled_finger_that_keeps_sliding_never_fires() {
        let mut t = Touches::default();
        t.feed(at(100, 100), 0, A, |_| ON_PAGE);
        t.feed(Input::Cancel, 10, A, |_| ON_PAGE);
        for step in 1..=200u16 {
            let x = 100 + step % 3;
            assert!(
                t.feed(at(x, 100), 10 + 10 * u64::from(step), A, |_| ON_PAGE)
                    .is_empty()
            );
        }
        assert!(t.feed(Input::Release, 2020, A, |_| ON_PAGE).is_empty());
        let tap = contact(&mut t, ON_PAGE, &[(60, 60)], 100);
        assert_eq!(tap.last(), Some(&Activated(EXTEND)));
    }

    /// The driver's contact, the bounded queue and the arbiter together, as
    /// on the device: a slow consumer whose queue overflows mid-contact never
    /// sees a retained move as a fresh touch.
    #[test]
    fn an_overflowing_queue_never_turns_a_cancelled_contact_into_a_tap() {
        use firmware_services::input::{Edges, Poll, TouchContact};
        fn produce(contact: &mut TouchContact, edges: &mut Edges, poll: Poll, now: u64) {
            for input in contact.poll(poll, now).into_iter().flatten() {
                if edges.push(now, input) {
                    contact.cancel(now);
                }
            }
        }
        fn consume(touches: &mut Touches, edges: &mut Edges) -> std::vec::Vec<TouchEvent> {
            use device_api::input::Input as Device;
            core::iter::from_fn(|| edges.pop())
                .map(|edge| {
                    let input = match edge.input {
                        Device::Touch(point) => Input::Touch(point),
                        Device::Release => Input::Release,
                        Device::Cancel => Input::Cancel,
                        Device::Button { .. } => unreachable!("only the panel produces here"),
                    };
                    (input, edge.received_ms)
                })
                .flat_map(|(input, at)| touches.feed(input, at, A, |_| ON_PAGE))
                .filter(|event| matches!(event, Activated(_)))
                .collect()
        }
        let point = |x| Poll::Press(Point { x, y: 100 });
        for consumed_down in [false, true] {
            let (mut contact, mut edges, mut touches) =
                (TouchContact::default(), Edges::new(), Touches::default());
            produce(&mut contact, &mut edges, point(100), 0);
            if consumed_down {
                assert_eq!(consume(&mut touches, &mut edges), []);
            }
            // The consumer stalls while the finger wobbles in place, and the
            // queue overflows; then the finger lifts.
            for step in 1..40u16 {
                produce(
                    &mut contact,
                    &mut edges,
                    point(100 + step % 2),
                    u64::from(step) * 10,
                );
            }
            produce(&mut contact, &mut edges, Poll::Release, 400);
            assert_eq!(
                consume(&mut touches, &mut edges),
                [],
                "down consumed: {consumed_down}"
            );
            // The next tap is whole.
            produce(&mut contact, &mut edges, point(60), 500);
            produce(&mut contact, &mut edges, Poll::Release, 550);
            assert_eq!(consume(&mut touches, &mut edges), [Activated(EXTEND)]);
        }
    }
}

#[cfg(test)]
mod map_drag_tests {
    use super::tests::*;
    use super::*;

    #[test]
    fn dragging_the_map_vertically_pans_it_while_a_sideways_swipe_still_pages() {
        let mut t = Touches::default();
        let map = Hit {
            control: Some(Control::Map),
            swipes: true,
            pull: None,
        };
        let events = contact(&mut t, map, &[(100, 200), (104, 230), (108, 260)], 300);
        assert!(!events.iter().any(|e| matches!(e, TouchEvent::Swipe(_))));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, TouchEvent::Drag(Control::Map, Point { x: 100, y: 200 }))),
            "{events:?}"
        );
        assert_eq!(
            events.last(),
            Some(&TouchEvent::Released(Control::Map)),
            "the drag ends when the finger lifts"
        );
        let swipe = contact(&mut t, map, &[(200, 160), (150, 160), (50, 160)], 300);
        assert!(
            swipe
                .iter()
                .any(|e| matches!(e, TouchEvent::Swipe(Swipe::Next))),
            "{swipe:?}"
        );
        assert!(
            !swipe.iter().any(|e| matches!(e, TouchEvent::Drag(..))),
            "{swipe:?}"
        );
        let tap = contact(&mut t, map, &[(100, 200)], 100);
        assert_eq!(
            tap,
            [
                TouchEvent::Pressed(Control::Map),
                TouchEvent::Released(Control::Map),
                TouchEvent::Activated(Control::Map),
            ]
        );
    }
}

#[cfg(test)]
mod feels {
    use super::*;

    const OWNER: Owner = Owner(1);

    fn down(x: u16, y: u16) -> Input {
        Input::Touch(Point { x, y })
    }

    fn on(control: Control) -> Hit {
        Hit {
            control: Some(control),
            ..Hit::default()
        }
    }

    const HOLDS: Feel = Feel {
        large: false,
        dwell: true,
    };

    #[test]
    fn with_hold_to_confirm_a_control_acts_under_the_finger_and_once() {
        let mut touches = Touches::new();
        touches.set_feel(HOLDS);
        let hit = on(Control::Sign);
        let feed = |touches: &mut Touches, input, now| touches.feed(input, now, OWNER, |_| hit);
        feed(&mut touches, down(50, 50), 1_000);
        assert_eq!(touches.dwelt(1_400), Some(DWELL_STEPS / 2));
        assert!(touches.rest(1_799, OWNER).is_empty());
        assert_eq!(
            touches.rest(1_800, OWNER)[..],
            [
                TouchEvent::Released(Control::Sign),
                TouchEvent::Activated(Control::Sign)
            ]
        );
        assert_eq!(touches.dwelt(1_900), None);
        assert!(touches.rest(2_900, OWNER).is_empty(), "it acts once");
        assert!(feed(&mut touches, Input::Release, 3_000).is_empty());
    }

    #[test]
    fn with_hold_to_confirm_taps_brushes_and_other_screens_do_nothing() {
        let hit = on(Control::Sign);
        let acts = |events: &[TouchEvent]| {
            let acts = |event: &TouchEvent| !matches!(event, TouchEvent::Released(_));
            events.iter().any(acts)
        };
        let mut touches = Touches::new();
        touches.set_feel(HOLDS);
        touches.feed(down(50, 50), 0, OWNER, |_| hit);
        assert!(!acts(&touches.feed(Input::Release, 200, OWNER, |_| hit)));
        // Drops running down the glass leave the slop.
        touches.feed(down(50, 50), 1_000, OWNER, |_| hit);
        touches.feed(down(50, 50 + TAP_SLOP as u16), 1_300, OWNER, |_| hit);
        assert!(touches.rest(2_500, OWNER).is_empty());
        touches.feed(Input::Release, 2_600, OWNER, |_| hit);
        // The screen changed under the finger.
        touches.feed(down(50, 50), 3_000, OWNER, |_| hit);
        assert!(touches.rest(4_000, Owner(OWNER.0 + 1)).is_empty());
    }

    #[test]
    fn with_hold_to_confirm_the_brightness_bar_moves_after_the_hold() {
        let bar = Control::Level {
            left: 10,
            right: 230,
        };
        let mut touches = Touches::new();
        touches.set_feel(HOLDS);
        let first = touches.feed(down(120, 50), 0, OWNER, |_| on(bar));
        assert_eq!(first[..], [TouchEvent::Pressed(bar)]);
        let held = touches.rest(DWELL_MS, OWNER);
        assert!(matches!(held.last(), Some(TouchEvent::Drag(_, _))));
        let dragged = touches.feed(down(200, 50), DWELL_MS + 50, OWNER, |_| on(bar));
        assert!(matches!(dragged[..], [TouchEvent::Drag(_, _)]));
    }

    #[test]
    fn a_gloved_finger_may_roll_and_rest_longer() {
        let hit = on(Control::Sign);
        let tapped = |large: bool| {
            let mut touches = Touches::new();
            touches.set_feel(Feel {
                large,
                dwell: false,
            });
            touches.feed(down(50, 50), 0, OWNER, |_| hit);
            touches.feed(down(50, 70), 400, OWNER, |_| hit);
            let lifted = touches.feed(Input::Release, 900, OWNER, |_| hit);
            lifted.contains(&TouchEvent::Activated(Control::Sign))
        };
        assert!(tapped(true));
        assert!(!tapped(false));
    }
}
