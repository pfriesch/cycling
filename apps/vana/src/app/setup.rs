//! The ride pages' settings on the device: which pages show, kept with the
//! options, and what each field of the Ride page reads, kept as the phone's
//! editor keeps it (`super::overrides`). The buttons do everything: MOVE
//! steps, ACT opens or changes, BACK goes up a level. A choice saves at
//! once. A ride keeps its pages: the settings stay shut while one records.
//! The Bell page is the same list, with the bells to ring, and opens on a
//! ride too: ringing one there goes back to the ride.
use super::navigation::To;
use super::overrides::{Change, NAMED, Saved};
use super::{Bell, Runtime};
use crate::compose::builtin::setup::Slot;
use crate::compose::builtin::{self, Nodes, ScreenId};
use crate::compose::input::{self, ListAct, Stop};
use crate::compose::node::{MAX_NODES, Node};
use crate::screens::ride::RidePage;
use crate::screens::setup::{CHOICES, Choice, Note, ROWS, Row, Setup as Shown, Title};
use crate::screens::workout::Page;
use firmware_services::why;
use vana_draw::chrome::Tone;

/// What a row of the list of pages is about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Listed {
    Ride,
    Page(RidePage),
    Workout,
}

const PAGES: [(&str, Listed); ROWS] = [
    ("Ride", Listed::Ride),
    ("Climb", Listed::Page(RidePage::Climb)),
    ("Climb map", Listed::Page(RidePage::ClimbMap)),
    ("Lap", Listed::Page(RidePage::Lap)),
    ("Map", Listed::Page(RidePage::Map)),
    // It shows while a workout runs: nothing to set, so MOVE passes it.
    ("Workout", Listed::Workout),
];

/// The rows of `PAGES` MOVE steps through.
const SETTABLE: usize = PAGES.len() - 1;

const _: () = assert!(Bell::ALL.len() <= ROWS, "every bell shows at once");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    Pages,
    Bells,
    Ride,
    /// The readings for the field at this node of the Ride page.
    Field {
        node: u8,
        choice: usize,
    },
}

pub(super) struct Setup {
    level: Level,
    /// The focused row of the list of pages.
    page: usize,
    /// The focused row of the bells: the last one rung stays under ACT.
    bell: usize,
    /// A choice waits for the journal.
    saving: bool,
    shown: Shown,
}

impl Setup {
    pub(super) const EMPTY: Self = Self {
        level: Level::Pages,
        page: 0,
        bell: 0,
        saving: false,
        shown: Shown::EMPTY,
    };

    pub(super) fn shown(&self) -> &Shown {
        &self.shown
    }

    pub(super) fn screen(&self) -> ScreenId {
        match self.level {
            Level::Ride => ScreenId::SetupRide,
            Level::Pages | Level::Bells | Level::Field { .. } => ScreenId::SetupList,
        }
    }

    /// Which level shows, so a touch never ends on another.
    pub(super) fn level(&self) -> u32 {
        match self.level {
            Level::Pages => 0,
            Level::Ride => 1,
            Level::Field { .. } => 2,
            Level::Bells => 3,
        }
    }
}

#[cfg(not(target_os = "none"))]
impl firmware_services::why::State for Setup {
    fn fields(&self, out: &mut firmware_services::why::Fields<'_>) {
        out.field("level", &self.level);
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
        self.setup.level = Level::Pages;
        self.setup.page = 0;
        self.navigation.go(To::Page(Page::Setup));
        self.refresh_setup();
    }

    pub(super) fn open_bells(&mut self) {
        self.setup.level = Level::Bells;
        self.navigation.go(To::Page(Page::Setup));
        self.refresh_setup();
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
            Level::Pages => self.navigation.go(To::Home),
            Level::Ride => self.setup.level = Level::Pages,
            Level::Field { .. } => self.setup.level = Level::Ride,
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
            Level::Pages => (self.setup.page, SETTABLE),
            Level::Bells => (self.setup.bell, Bell::ALL.len()),
            Level::Field { choice, .. } => (choice, CHOICES.len()),
            Level::Ride => return,
        };
        let (focus, acts) = match act {
            ListAct::Step => ((focus + 1) % count, false),
            ListAct::Enter => (0, false),
            ListAct::Act => (focus, true),
            ListAct::Tap(row) => (first(focus) + usize::from(row), true),
        };
        if focus >= count {
            return;
        }
        match &mut self.setup.level {
            Level::Field { choice, .. } => *choice = focus,
            Level::Bells => self.setup.bell = focus,
            _ => self.setup.page = focus,
        }
        match self.setup.level {
            Level::Pages if acts => self.set_page(PAGES[focus].1, now),
            Level::Bells if acts => {
                self.ring_bell(Bell::ALL[focus], now);
                if self.ride.open() {
                    self.leave_bells();
                }
            }
            Level::Field { node, .. } if acts => self.choose(node, &CHOICES[focus], now),
            _ => {}
        }
        self.refresh_setup();
    }

    fn set_page(&mut self, listed: Listed, now: u64) {
        match listed {
            Listed::Workout => {}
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
        if self.ride.recording() && self.setup.level != Level::Bells {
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
        match self.setup.level {
            Level::Pages => {
                shown.title = Title::Pages;
                for (index, (name, listed)) in PAGES.into_iter().enumerate() {
                    let note = match listed {
                        Listed::Ride => Note::Fields(fields),
                        Listed::Workout => Note::Auto,
                        Listed::Page(page) if self.preferences.options.pages_off.contains(page) => {
                            Note::Off
                        }
                        Listed::Page(_) => Note::On,
                    };
                    shown.rows[index] = Some(Row {
                        name,
                        note,
                        focused: index == self.setup.page,
                    });
                }
            }
            Level::Bells => {
                shown.title = Title::Bells;
                for (index, bell) in Bell::ALL.into_iter().enumerate() {
                    shown.rows[index] = Some(Row {
                        name: bell.label(),
                        note: Note::None,
                        focused: index == self.setup.bell,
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
                let window = CHOICES.iter().enumerate().skip(first(choice));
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

/// The first row a list shows with its row `focus` in sight.
const fn first(focus: usize) -> usize {
    (focus + 1).saturating_sub(ROWS)
}
