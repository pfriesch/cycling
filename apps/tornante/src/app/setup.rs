//! The settings on the device: how the screens look, how they are worked,
//! which ride pages show, all kept with the options, and what each field of
//! the Ride page reads, kept as the phone's editor keeps it
//! (`super::overrides`). The buttons do everything: MOVE steps, ACT opens or
//! changes, BACK goes up a level. A choice saves at once. A ride keeps its
//! pages and its bike: those stay shut while one records, and the display
//! and the controls stay open, since night falls and rain starts on rides.
//! The Bell page is the same list, with the bells to ring, and opens on a
//! ride too: ringing one there goes back to the ride. The Route page is the
//! same list again: the routes kept (`super::routes`).
use super::looks::{PALETTES, Theme};
use super::navigation::To;
use super::overrides::{Change, NAMED, Saved};
use super::trip::Refused;
use super::{Bell, Runtime};
use crate::compose::builtin::setup::Slot;
use crate::compose::builtin::{self, Nodes, ScreenId};
use crate::compose::input::{self, ListAct, Stop};
use crate::compose::node::{MAX_NODES, Node};
use crate::screens::ride::RidePage;
use crate::screens::setup::{CHOICES, Choice, LARGE_ROWS, Note, ROWS, Row, Setup as Shown, Title};
use crate::screens::workout::Page;
use firmware_services::why;
use tornante_domain::ride::pacer::Partner;
use tornante_draw::chrome::Tone;
use tornante_draw::theme::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Pages,
    Display,
    Controls,
    Bikes,
}

const ENTRIES: [(&str, Entry); 4] = [
    ("Display", Entry::Display),
    ("Controls", Entry::Controls),
    ("Ride pages", Entry::Pages),
    ("Bikes", Entry::Bikes),
];

impl Entry {
    /// A ride keeps these as it began with them.
    const fn waits(self) -> bool {
        matches!(self, Self::Pages | Self::Bikes)
    }
}

/// A choice ACT steps to its next value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choose {
    Theme,
    Backlight,
    Contrast,
    Colors,
    ZoneBlend,
    Glance,
    Large,
    Dwell,
    ButtonsOnly,
}

const DISPLAY: [(&str, Choose); 6] = [
    ("Theme", Choose::Theme),
    ("Backlight", Choose::Backlight),
    ("High contrast", Choose::Contrast),
    ("Colors", Choose::Colors),
    ("Zone blend", Choose::ZoneBlend),
    ("Glance strip", Choose::Glance),
];

const CONTROLS: [(&str, Choose); 3] = [
    ("Large targets", Choose::Large),
    ("Hold to confirm", Choose::Dwell),
    ("Buttons only", Choose::ButtonsOnly),
];

/// What a row of the list of pages is about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Listed {
    Ride,
    Page(RidePage),
    Workout,
    Helpers,
}

const PAGES: [(&str, Listed); 7] = [
    ("Ride", Listed::Ride),
    ("Climb", Listed::Page(RidePage::Climb)),
    ("Climb map", Listed::Page(RidePage::ClimbMap)),
    ("Lap", Listed::Page(RidePage::Lap)),
    ("Map", Listed::Page(RidePage::Map)),
    // It shows while a workout runs: nothing to set, so MOVE passes it.
    ("Workout", Listed::Workout),
    ("Helpers", Listed::Helpers),
];

const PARTNERS: [(&str, Partner); 15] = [
    ("Off", Partner::Off),
    ("Last ride", Partner::LastRide),
    ("16 km/h", Partner::Speed(160)),
    ("18 km/h", Partner::Speed(180)),
    ("20 km/h", Partner::Speed(200)),
    ("22 km/h", Partner::Speed(220)),
    ("24 km/h", Partner::Speed(240)),
    ("26 km/h", Partner::Speed(260)),
    ("28 km/h", Partner::Speed(280)),
    ("30 km/h", Partner::Speed(300)),
    ("32 km/h", Partner::Speed(320)),
    ("34 km/h", Partner::Speed(340)),
    ("36 km/h", Partner::Speed(360)),
    ("38 km/h", Partner::Speed(380)),
    ("40 km/h", Partner::Speed(400)),
];

/// The rows of the helpers' list.
const HELPER_PACER: usize = 0;
const HELPER_ALTITUDE: usize = 1;
const HELPER_WEATHER: usize = 2;
const HELPER_SUNSET: usize = 3;
const HELPERS: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Altitude {
    /// As the receiver's fixes say.
    Receiver,
    /// This many metres from the altitude shown.
    By(i32),
    /// Back to the standard atmosphere.
    Standard,
}

const ALTITUDES: [(&str, Altitude); ROWS] = [
    ("Use GPS", Altitude::Receiver),
    ("10 m up", Altitude::By(10)),
    ("10 m down", Altitude::By(-10)),
    ("1 m up", Altitude::By(1)),
    ("1 m down", Altitude::By(-1)),
    ("Reset", Altitude::Standard),
];

const _: () = assert!(Bell::ALL.len() <= ROWS, "every bell shows at once");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    Top,
    Display,
    Controls,
    Pages,
    Bells,
    Ride,
    /// The readings for the field at this node of the Ride page.
    Field {
        node: u8,
        choice: usize,
    },
    /// The ride helpers (`super::trip`), with the focused row.
    Helpers(usize),
    Pacer(usize),
    Altitude(usize),
    /// The route to follow, with the focused row.
    Route(usize),
}

impl Level {
    /// The row MOVE goes to from `focus`: not one with nothing to set.
    fn after(self, focus: usize, count: usize) -> usize {
        let next = (focus + 1) % count;
        if self == Self::Pages && PAGES[next].1 == Listed::Workout {
            (next + 1) % count
        } else {
            next
        }
    }
}

pub(super) struct Setup {
    level: Level,
    /// The focused row of the list of settings, and of the one inside it.
    entry: usize,
    page: usize,
    /// The focused row of the bells: the last one rung stays under ACT.
    bell: usize,
    /// A choice waits for the journal.
    saving: bool,
    shown: Shown,
}

impl Setup {
    pub(super) const EMPTY: Self = Self {
        level: Level::Top,
        entry: 0,
        page: 0,
        bell: 0,
        saving: false,
        shown: Shown::EMPTY,
    };

    #[cfg(test)]
    pub(super) fn show_pages(&mut self) {
        self.level = Level::Pages;
    }

    pub(super) fn shown(&self) -> &Shown {
        &self.shown
    }

    pub(super) fn screen(&self) -> ScreenId {
        match self.level {
            Level::Ride => ScreenId::SetupRide,
            _ if self.shown.large => ScreenId::SetupListLarge,
            _ => ScreenId::SetupList,
        }
    }

    /// Which level shows, so a touch never ends on another.
    pub(super) fn level(&self) -> u32 {
        match self.level {
            Level::Pages => 0,
            Level::Ride => 1,
            Level::Field { .. } => 2,
            Level::Top => 3,
            Level::Display => 4,
            Level::Controls => 5,
            Level::Bells => 6,
            Level::Helpers(_) => 7,
            Level::Pacer(_) => 8,
            Level::Altitude(_) => 9,
            Level::Route(_) => 10,
        }
    }
}

#[cfg(not(target_os = "none"))]
impl firmware_services::why::State for Setup {
    fn fields(&self, out: &mut firmware_services::why::Fields<'_>) {
        out.field("level", &self.level);
        out.field("entry", &self.entry);
        out.field("page", &self.page);
        out.field("bell", &self.bell);
        out.field("saving", &self.saving);
    }
}

fn is_slot(node: &Node) -> bool {
    Slot::of(*node).is_some()
}

/// The choice a field shows now.
fn chosen(slot: Slot) -> Option<usize> {
    let metric = match slot {
        Slot::Field(field) => field.spec().metric,
        Slot::Lead(lead) => lead.reads(),
    };
    CHOICES.iter().position(|choice| choice.metric() == metric)
}

/// `choice` in place of `slot` on a page of `nodes`; none where a band
/// cannot show it.
pub(super) fn put(choice: &Choice, slot: Slot, nodes: &[Node]) -> Option<Slot> {
    match slot {
        Slot::Lead(lead) => choice.leading(lead).map(Slot::Lead),
        Slot::Field(_) => {
            let banded = |node: &Node| matches!(Slot::of(*node), Some(Slot::Lead(_)));
            let field = if nodes.iter().any(banded) {
                choice.under
            } else {
                choice.alone
            };
            Some(Slot::Field(field))
        }
    }
}

impl Runtime {
    pub(super) fn open_setup(&mut self) {
        self.setup.level = Level::Top;
        self.setup.entry = 0;
        self.navigation.go(To::Page(Page::Setup));
        self.refresh_setup();
    }

    pub(super) fn open_bells(&mut self) {
        self.setup.level = Level::Bells;
        self.navigation.go(To::Page(Page::Setup));
        self.refresh_setup();
    }

    /// The routes, the focus on row `focus`.
    pub(super) fn open_routes(&mut self, focus: usize) {
        self.setup.level = Level::Route(focus);
        self.navigation.go(To::Page(Page::Setup));
        self.refresh_setup();
    }

    pub(super) fn routes_open(&self) -> bool {
        self.navigation.page() == Page::Setup && matches!(self.setup.level, Level::Route(_))
    }

    pub(super) fn bells_open(&self) -> bool {
        self.navigation.page() == Page::Setup && self.setup.level == Level::Bells
    }

    /// From the bells to the page they opened over.
    fn leave_bells(&mut self) {
        self.navigation.go(match self.ride.open() {
            true => To::Page(Page::Ride),
            false => To::Home,
        });
    }

    pub(super) fn setup_back(&mut self) {
        match self.setup.level {
            Level::Bells => self.leave_bells(),
            Level::Route(_) => self.leave_routes(),
            Level::Top if self.ride.recording() => self.navigation.go(To::Ride),
            Level::Top => self.navigation.go(To::Home),
            Level::Pages | Level::Display | Level::Controls => self.setup.level = Level::Top,
            Level::Ride | Level::Helpers(_) => self.setup.level = Level::Pages,
            Level::Field { .. } => self.setup.level = Level::Ride,
            Level::Pacer(_) => self.setup.level = Level::Helpers(HELPER_PACER),
            Level::Altitude(_) => self.setup.level = Level::Helpers(HELPER_ALTITUDE),
        }
        self.refresh_setup();
    }

    fn ride_nodes(&self) -> &[Node] {
        self.composition.main().screen().tree().nodes()
    }

    /// The node of the Ride page the editor's focus is on.
    fn focused_field(&self) -> Option<u8> {
        let laid = self.composition.laids().get(ScreenId::SetupRide)?;
        match input::focused(laid.buttons(), &laid.solved(), laid.focus())? {
            Stop::Tile(placed) => Some(placed.node),
            Stop::Screen(_) => None,
        }
    }

    /// ACT or a tap on a field of the Ride page: the readings it can take,
    /// the focus on the one it has.
    pub(super) fn setup_field(&mut self) {
        let Some(node) = self.focused_field() else {
            return;
        };
        let Some(slot) = Slot::of(self.ride_nodes()[usize::from(node)]) else {
            return;
        };
        self.setup.level = Level::Field {
            node,
            choice: chosen(slot).unwrap_or(0),
        };
        self.refresh_setup();
    }

    pub(super) fn setup_list(&mut self, act: ListAct, now: u64) {
        let (focus, count) = match self.setup.level {
            Level::Top => (self.setup.entry, ENTRIES.len()),
            Level::Display => (self.setup.page, DISPLAY.len()),
            Level::Controls => (self.setup.page, CONTROLS.len()),
            Level::Pages => (self.setup.page, PAGES.len()),
            Level::Bells => (self.setup.bell, Bell::ALL.len()),
            Level::Helpers(row) => (row, HELPERS),
            Level::Pacer(row) => (row, PARTNERS.len()),
            Level::Altitude(row) => (row, ALTITUDES.len()),
            Level::Route(row) => self.route_focus(row),
            Level::Field { choice, .. } => (choice, CHOICES.len()),
            Level::Ride => return,
        };
        let (focus, acts) = match act {
            ListAct::Step => (self.setup.level.after(focus, count), false),
            ListAct::Enter => (0, false),
            ListAct::Act => (focus, true),
            ListAct::Tap(row) => (self.first(focus) + usize::from(row), true),
        };
        if focus >= count {
            return;
        }
        match &mut self.setup.level {
            Level::Field { choice, .. } => *choice = focus,
            Level::Bells => self.setup.bell = focus,
            Level::Top => self.setup.entry = focus,
            Level::Helpers(row) | Level::Pacer(row) | Level::Altitude(row) | Level::Route(row) => {
                *row = focus
            }
            Level::Pages | Level::Display | Level::Controls | Level::Ride => {
                self.setup.page = focus;
            }
        }
        match self.setup.level {
            Level::Top if acts => self.enter(ENTRIES[focus].1, now),
            Level::Display if acts => self.step_choice(DISPLAY[focus].1, now),
            Level::Controls if acts => self.step_choice(CONTROLS[focus].1, now),
            Level::Pages if acts => self.set_page(PAGES[focus].1, now),
            Level::Bells if acts => {
                self.ring_bell(Bell::ALL[focus], now);
                if self.ride.open() {
                    self.leave_bells();
                }
            }
            Level::Field { node, .. } if acts => self.choose(node, &CHOICES[focus], now),
            Level::Helpers(_) if acts => self.set_helper(focus),
            Level::Pacer(_) if acts => self.choose_partner(PARTNERS[focus].1),
            Level::Altitude(_) if acts => self.change_altitude(ALTITUDES[focus].1, now),
            Level::Route(_) if acts => self.choose_route(focus),
            _ => {}
        }
        self.refresh_setup();
    }

    /// Rows the list shows at a time.
    fn list_rows(&self) -> usize {
        if self.preferences.options.controls.large {
            LARGE_ROWS
        } else {
            ROWS
        }
    }

    /// The first row a list shows with its row `focus` in sight.
    fn first(&self, focus: usize) -> usize {
        (focus + 1).saturating_sub(self.list_rows())
    }

    fn enter(&mut self, entry: Entry, now: u64) {
        if entry.waits() && self.ride.recording() {
            self.navigation.toast("AFTER THE RIDE", Tone::Info, now);
            return;
        }
        self.setup.page = 0;
        match entry {
            Entry::Pages => self.setup.level = Level::Pages,
            Entry::Display => self.setup.level = Level::Display,
            Entry::Controls => self.setup.level = Level::Controls,
            Entry::Bikes => self.navigation.go(To::Page(Page::Bikes)),
        }
    }

    /// Step `option` to its next value.
    fn step_choice(&mut self, option: Choose, now: u64) {
        let mut options = self.preferences.options;
        let (looks, controls) = (&mut options.looks, &mut options.controls);
        match option {
            Choose::Theme => looks.theme = after(&Theme::ALL, looks.theme),
            Choose::Backlight => looks.auto_brightness = !looks.auto_brightness,
            Choose::Contrast => looks.contrast = !looks.contrast,
            Choose::Colors => looks.palette = after(&PALETTES, looks.palette),
            Choose::ZoneBlend => looks.blends = !looks.blends,
            Choose::Glance => options.strip = !options.strip,
            Choose::Large => controls.large = !controls.large,
            Choose::Dwell => controls.dwell = !controls.dwell,
            Choose::ButtonsOnly => {
                controls.buttons_only = !controls.buttons_only;
                if controls.buttons_only {
                    self.navigation.toast("HOLD PAGE FOR MENU", Tone::Info, now);
                }
            }
        }
        self.set_options(options, now);
    }

    fn value(&self, option: Choose) -> Note {
        let options = &self.preferences.options;
        let on = |on| if on { Note::On } else { Note::Off };
        match option {
            Choose::Theme => Note::Word(match options.looks.theme {
                Theme::Night => "Night",
                Theme::Day => "Day",
                Theme::Red => "Red",
                Theme::Auto => "Auto",
                Theme::AutoRed => "Auto red",
            }),
            Choose::Backlight if options.looks.auto_brightness => Note::Word("Auto"),
            Choose::Backlight => Note::Percent(self.preferences.display.brightness),
            Choose::Contrast => on(options.looks.contrast),
            Choose::Colors => Note::Word(match options.looks.palette {
                Palette::Standard => "Standard",
                Palette::RedGreen => "Red-green",
                Palette::BlueYellow => "Blue-yellow",
            }),
            Choose::ZoneBlend => on(options.looks.blends),
            Choose::Glance => on(options.strip),
            Choose::Large => on(options.controls.large),
            Choose::Dwell => on(options.controls.dwell),
            Choose::ButtonsOnly => on(options.controls.buttons_only),
        }
    }

    fn set_page(&mut self, listed: Listed, now: u64) {
        match listed {
            Listed::Workout => {}
            Listed::Helpers => self.setup.level = Level::Helpers(HELPER_PACER),
            Listed::Ride if builtin::editor(self.composition.main().screen()).is_none() => {
                self.navigation.toast("EDIT IN THE APP", Tone::Info, now);
            }
            Listed::Ride => self.setup.level = Level::Ride,
            Listed::Page(page) => {
                let mut options = self.preferences.options;
                let off = options.pages_off.contains(page);
                options.pages_off.set(page, !off);
                self.set_options(options, now);
            }
        }
    }

    fn set_helper(&mut self, row: usize) {
        match row {
            HELPER_PACER => {
                let has = |&(_, partner): &(_, Partner)| partner == self.trip.pacer.partner;
                self.setup.level = Level::Pacer(PARTNERS.iter().position(has).unwrap_or(0));
            }
            HELPER_ALTITUDE => self.setup.level = Level::Altitude(0),
            HELPER_WEATHER => self.trip.set_weather(!self.trip.weather_on()),
            HELPER_SUNSET => self.trip.set_sunset(!self.trip.sunset_on()),
            _ => self.trip.set_wind(!self.trip.winds.on()),
        }
    }

    fn choose_partner(&mut self, partner: Partner) {
        // Every listed speed is one the pacer rides.
        let _ = self.trip.set_partner(partner);
        self.setup.level = Level::Helpers(HELPER_PACER);
    }

    fn change_altitude(&mut self, change: Altitude, now: u64) {
        let result = match change {
            Altitude::Receiver => self.trip.set_from_receiver(),
            Altitude::By(metres) => match self.trip.altitude_m() {
                Some(altitude) => self.trip.set_altitude_m(altitude + metres),
                None => Err(Refused::NoReading),
            },
            Altitude::Standard => {
                self.trip.reset_altimeter();
                Ok(())
            }
        };
        let words = match (result, change) {
            (Ok(()), _) => return,
            (Err(Refused::NoReading), Altitude::Receiver) => "WAIT FOR GPS",
            (Err(Refused::NoReading), _) => "NO BAROMETER",
            (Err(Refused::Invalid), _) => "OUT OF RANGE",
        };
        self.navigation.toast(words, Tone::Warn, now);
    }

    fn choose(&mut self, node: u8, choice: &Choice, now: u64) {
        self.setup.level = Level::Ride;
        let mut nodes: Nodes = self.ride_nodes().iter().copied().collect();
        let at = usize::from(node);
        let Some(slot) = nodes.get(at).copied().and_then(Slot::of) else {
            return;
        };
        if chosen(slot).is_some_and(|now| core::ptr::eq(&CHOICES[now], choice)) {
            return;
        }
        let saves = put(choice, slot, &nodes).is_some_and(|slot| {
            nodes[at] = slot.at(nodes[at]);
            self.save_ride_page(&nodes)
        });
        if !saves {
            self.navigation.toast("CAN'T SHOW THAT", Tone::Warn, now);
        }
    }

    /// Ask for `nodes` as the Ride page; the journal answers on the next
    /// pass. A page back as shipped drops the rider's.
    #[inline(never)]
    fn save_ride_page(&mut self, nodes: &Nodes) -> bool {
        let named = &NAMED[0];
        let Some(overrides) = self.overrides.as_deref_mut() else {
            return false;
        };
        let Some(revision) = overrides.revision().filter(|_| !self.setup.saving) else {
            return false;
        };
        let bytes: heapless::Vec<u8, { 4 * MAX_NODES }> =
            nodes.iter().flat_map(|node| node.bytes()).collect();
        let change = if *nodes == named.builtin() {
            Change::Reset(named.key())
        } else {
            Change::Set {
                key: named.key(),
                nodes: &bytes,
            }
        };
        if let Err(reject) = overrides.propose(change, self.device) {
            why!("setup.refused", reject);
            return false;
        }
        overrides.save(revision);
        self.setup.saving = true;
        true
    }

    /// Take the journal's answer to a choice made here.
    pub(super) fn setup_saved(&mut self, now: u64) {
        if !self.setup.saving {
            return;
        }
        let Some(saved) = self.overrides.as_deref_mut().and_then(|o| o.saved()) else {
            return;
        };
        self.setup.saving = false;
        if !matches!(saved, Saved::Revision(_)) {
            self.navigation.toast("NOT SAVED", Tone::Warn, now);
        }
        self.display.redraw();
    }

    /// Fill what the settings show; a ride that started leaves them.
    #[inline(never)]
    pub(super) fn refresh_setup(&mut self) {
        if self.navigation.page() != Page::Setup {
            return;
        }
        let pages = matches!(
            self.setup.level,
            Level::Pages
                | Level::Ride
                | Level::Field { .. }
                | Level::Helpers(_)
                | Level::Pacer(_)
                | Level::Altitude(_)
        );
        if pages && self.ride.recording() {
            self.navigation.go(To::Ride);
            return;
        }
        if self.setup.level == Level::Ride {
            self.compose_shown();
        }
        let nodes = self.ride_nodes();
        let fields = nodes.iter().filter(|node| is_slot(node)).count() as u8;
        let number = |node: u8| {
            let before = nodes.iter().take(usize::from(node) + 1);
            before.filter(|node| is_slot(node)).count() as u8
        };
        let mut shown = Shown::EMPTY;
        shown.large = self.preferences.options.controls.large;
        let rows = self.list_rows();
        let from = self.first(self.setup.page);
        let options = |list: &[(&'static str, Choose)], shown: &mut Shown| {
            let window = list.iter().enumerate().skip(from).take(rows);
            for (row, (index, &(name, option))) in shown.rows.iter_mut().zip(window) {
                *row = Some(Row {
                    name,
                    note: self.value(option),
                    focused: index == self.setup.page,
                });
            }
        };
        match self.setup.level {
            Level::Top => {
                shown.title = Title::Settings;
                for (index, (name, entry)) in ENTRIES.into_iter().enumerate() {
                    let shut = entry.waits() && self.ride.recording();
                    shown.rows[index] = Some(Row {
                        name,
                        note: if shut {
                            Note::Word("After ride")
                        } else {
                            Note::None
                        },
                        focused: index == self.setup.entry,
                    });
                }
            }
            Level::Display => {
                shown.title = Title::Display;
                options(&DISPLAY, &mut shown);
            }
            Level::Controls => {
                shown.title = Title::Controls;
                options(&CONTROLS, &mut shown);
            }
            Level::Pages => {
                shown.title = Title::Pages;
                let window = PAGES.into_iter().enumerate().skip(from).take(rows);
                for (row, (index, (name, listed))) in shown.rows.iter_mut().zip(window) {
                    let note = match listed {
                        Listed::Ride => Note::Fields(fields),
                        Listed::Workout => Note::Auto,
                        Listed::Helpers => Note::None,
                        Listed::Page(page) if self.preferences.options.pages_off.contains(page) => {
                            Note::Off
                        }
                        Listed::Page(_) => Note::On,
                    };
                    *row = Some(Row {
                        name,
                        note,
                        focused: index == self.setup.page,
                    });
                }
            }
            Level::Bells => {
                shown.title = Title::Bells;
                let window = Bell::ALL
                    .into_iter()
                    .enumerate()
                    .skip(self.first(self.setup.bell))
                    .take(rows);
                for (row, (index, bell)) in shown.rows.iter_mut().zip(window) {
                    *row = Some(Row {
                        name: bell.label(),
                        note: Note::None,
                        focused: index == self.setup.bell,
                    });
                }
            }
            Level::Helpers(focus) => {
                shown.title = Title::Helpers;
                let on = |on| if on { Note::On } else { Note::Off };
                let pacer = match self.trip.pacer.partner {
                    Partner::Off => Note::Off,
                    Partner::Speed(tenths) => Note::Speed(tenths),
                    Partner::LastRide => Note::LastRide,
                };
                let altitude = self.trip.altitude_m().map_or(Note::None, Note::Metres);
                let helpers = [
                    ("Pacer", pacer),
                    ("Altitude", altitude),
                    ("Weather", on(self.trip.weather_on())),
                    ("Sunset", on(self.trip.sunset_on())),
                    ("Wind", on(self.trip.winds.on())),
                ];
                let window = helpers
                    .into_iter()
                    .enumerate()
                    .skip(self.first(focus))
                    .take(rows);
                for (row, (index, (name, note))) in shown.rows.iter_mut().zip(window) {
                    *row = Some(Row {
                        name,
                        note,
                        focused: index == focus,
                    });
                }
            }
            Level::Pacer(focus) => {
                shown.title = Title::Pacer;
                let window = PARTNERS
                    .into_iter()
                    .enumerate()
                    .skip(self.first(focus))
                    .take(rows);
                for (row, (index, (name, partner))) in shown.rows.iter_mut().zip(window) {
                    let chosen = partner == self.trip.pacer.partner;
                    *row = Some(Row {
                        name,
                        note: if chosen { Note::Chosen } else { Note::None },
                        focused: index == focus,
                    });
                }
            }
            Level::Altitude(focus) => {
                shown.title = Title::Altitude;
                let window = ALTITUDES
                    .into_iter()
                    .enumerate()
                    .skip(self.first(focus))
                    .take(rows);
                for (row, (index, (name, change))) in shown.rows.iter_mut().zip(window) {
                    // The receiver's own altitude, and the one in use where
                    // the rider is changing it.
                    let metres = match change {
                        Altitude::Receiver => self.trip.receiver_m(),
                        _ if index == focus => self.trip.altitude_m(),
                        _ => None,
                    };
                    *row = Some(Row {
                        name,
                        note: metres.map_or(Note::None, Note::Metres),
                        focused: index == focus,
                    });
                }
            }
            Level::Route(focus) => {
                shown.title = Title::Route;
                let (focus, count) = self.route_focus(focus);
                shown.routes = self.routes();
                let window = (0..count).skip(self.first(focus)).take(rows);
                for (row, index) in shown.rows.iter_mut().zip(window) {
                    let note = match index.checked_sub(1) {
                        None if shown.routes.iter().flatten().any(|route| route.loaded) => {
                            Note::None
                        }
                        None => Note::Chosen,
                        Some(route) => Note::Route(route as u8),
                    };
                    *row = Some(Row {
                        name: "No route",
                        note,
                        focused: index == focus,
                    });
                }
            }
            Level::Ride => {
                shown.title = Title::Ride;
                let focused = self.focused_field().map_or(0, number);
                shown.place = (focused, fields);
            }
            Level::Field { node, choice } => {
                shown.title = Title::Field(number(node));
                let has = Slot::of(nodes[usize::from(node)]).and_then(chosen);
                let window = CHOICES
                    .iter()
                    .enumerate()
                    .skip(self.first(choice))
                    .take(rows);
                for (row, (index, offered)) in shown.rows.iter_mut().zip(window) {
                    *row = Some(Row {
                        name: offered.name,
                        note: if has == Some(index) {
                            Note::Chosen
                        } else {
                            Note::None
                        },
                        focused: index == choice,
                    });
                }
            }
        }
        self.setup.shown = shown;
    }
}

/// The value of `all` after `current`, wrapping.
fn after<T: Copy + PartialEq>(all: &[T], current: T) -> T {
    let at = all.iter().position(|value| *value == current).unwrap_or(0);
    all[(at + 1) % all.len()]
}
