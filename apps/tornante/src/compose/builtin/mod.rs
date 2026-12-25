//! The screens the firmware ships: one file per screen, each naming its
//! tree and buttons in `BUILTIN`, and the table that finds them by
//! [`ScreenId`].
use super::data::Data;
use super::input::{self, Buttons, Controls, Focus, Stop};
use super::kit::glance;
use super::node::{Flags, MAX_NODES, Node, What};
use super::parse::{Screen, Screens};
use super::registry;
use super::solve::{MAX_LEAVES, Placed, Rect16, Solved};
use crate::screens::ride::RidePage;
use crate::screens::workout::Page;
use tornante_domain::ride::segment::Terrain;
use tornante_draw::Device;
use tornante_draw::canvas::Canvas;
use tornante_draw::chrome::Rect;
use tornante_draw::cue::Keys;

mod battery;
mod bikes;
mod brand;
mod control_sheet;
mod format;
mod history;
mod home;
mod lose_rides;
mod phone;
mod power;
mod question;
mod ride_climb;
mod ride_climb_map;
mod ride_done;
mod ride_end;
mod ride_lap;
mod ride_main;
mod ride_map;
mod ride_paused;
mod ride_segment;
mod ride_workout;
mod sensors;
pub mod setup;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub use ride_main::layouts;
pub use ride_main::{GLIDES, tree as main_tree};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenId {
    RideMain,
    RideClimb,
    RideWorkout,
    RideMap,
    RideCustom,
    RidePaused,
    RideEnd,
    Home,
    Brand,
    Format,
    LoseRides,
    Sensors,
    FormatWait,
    TurnOff,
    SyncFirst,
    AutoOff,
    TurningOff,
    Charging,
    SensorsNearby,
    SensorDetail,
    PowerMeter,
    ForgetSensor,
    ControlSheet,
    RideDone,
    /// Home with a workout planned for today.
    HomeToday,
    PhoneWindow,
    PhoneDigits,
    PhoneDone,
    PhonePaired,
    ForgetPhone,
    History,
    Bikes,
    RideClimbMap,
    RideLap,
    /// The page settings: a list, and the Ride page with its fields to
    /// change.
    SetupList,
    SetupRide,
    Battery,
    /// `SetupList` with large targets.
    SetupListLarge,
    RideCustom2,
    RideCustom3,
    RideCustom4,
    RideCustom5,
    RideCustom6,
    SpeedSensor,
    /// The Segment page, of a segment that has both flats and climbs.
    RideSegment,
    RideSegmentMountain,
    RideSegmentFlat,
}

/// Which of its screens a page shows where it has more than one: its own,
/// the question it asks over itself, a note in place of what it lists, its
/// owner's work under way, when its buttons rest, or the plan it offers
/// first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Asks {
    #[default]
    Own,
    Question,
    Note,
    Wait,
    /// Home's workout for today, over a free ride.
    Plan,
}

impl ScreenId {
    pub const COUNT: usize = Self::ALL.len();
    pub const ALL: &[Self] = &[
        Self::RideMain,
        Self::RideClimb,
        Self::RideWorkout,
        Self::RideMap,
        Self::RideCustom,
        Self::RidePaused,
        Self::RideEnd,
        Self::Home,
        Self::Brand,
        Self::Format,
        Self::LoseRides,
        Self::Sensors,
        Self::FormatWait,
        Self::TurnOff,
        Self::SyncFirst,
        Self::AutoOff,
        Self::TurningOff,
        Self::Charging,
        Self::SensorsNearby,
        Self::SensorDetail,
        Self::PowerMeter,
        Self::ForgetSensor,
        Self::ControlSheet,
        Self::RideDone,
        Self::HomeToday,
        Self::PhoneWindow,
        Self::PhoneDigits,
        Self::PhoneDone,
        Self::PhonePaired,
        Self::ForgetPhone,
        Self::History,
        Self::Bikes,
        Self::RideClimbMap,
        Self::RideLap,
        Self::SetupList,
        Self::SetupRide,
        Self::Battery,
        Self::SetupListLarge,
        Self::RideCustom2,
        Self::RideCustom3,
        Self::RideCustom4,
        Self::RideCustom5,
        Self::RideCustom6,
        Self::SpeedSensor,
        Self::RideSegment,
        Self::RideSegmentMountain,
        Self::RideSegmentFlat,
    ];

    /// The Segment page laid out for `terrain`.
    pub const fn segment(terrain: Terrain) -> Self {
        match terrain {
            Terrain::Mountain => Self::RideSegmentMountain,
            Terrain::Flat => Self::RideSegmentFlat,
            Terrain::Both => Self::RideSegment,
        }
    }

    pub const fn of(page: Page, ride: RidePage, paused: bool, asks: Asks) -> Self {
        match page {
            Page::Boot => Self::Brand,
            Page::Format if matches!(asks, Asks::Wait) => Self::FormatWait,
            Page::Format => Self::Format,
            Page::Home if matches!(asks, Asks::Plan) => Self::HomeToday,
            Page::Home => Self::Home,
            Page::Sensors => Self::Sensors,
            Page::Ride if paused => Self::RidePaused,
            Page::Ride => match ride {
                RidePage::Main => Self::RideMain,
                RidePage::Climb => Self::RideClimb,
                RidePage::Workout => Self::RideWorkout,
                RidePage::Map => Self::RideMap,
                RidePage::ClimbMap => Self::RideClimbMap,
                RidePage::Segment => Self::RideSegment,
                RidePage::Lap => Self::RideLap,
                RidePage::Custom => Self::RideCustom,
                RidePage::Custom2 => Self::RideCustom2,
                RidePage::Custom3 => Self::RideCustom3,
                RidePage::Custom4 => Self::RideCustom4,
                RidePage::Custom5 => Self::RideCustom5,
                RidePage::Custom6 => Self::RideCustom6,
            },
            Page::EndRide => Self::RideEnd,
            Page::Done => Self::RideDone,
            Page::LoseRides => Self::LoseRides,
            Page::Phone => Self::PhoneWindow,
            Page::History => Self::History,
            Page::Bikes => Self::Bikes,
            Page::Battery => Self::Battery,
            Page::Setup => Self::SetupList,
        }
    }

    /// The key a config names the screen by.
    pub const fn key(self) -> u8 {
        self as u8
    }

    /// The screen a config names by `key`.
    pub fn of_key(key: u8) -> Option<Self> {
        Self::ALL.get(usize::from(key)).copied()
    }

    /// The buttons a changed screen `key` keeps, its built-in's, and the
    /// tabs they show beside `keys`; none for a key that names no screen.
    pub fn controls(key: u8, keys: Keys) -> Controls {
        match Self::of_key(key) {
            Some(id) => Controls::new(id.builtin().buttons, keys),
            None => Controls::FREE,
        }
    }

    /// The screens drawn from the kit, which paint in the theme's colours
    /// rather than through the light transform.
    pub const fn themed(self) -> bool {
        matches!(
            self,
            Self::RideMain
                | Self::RideClimb
                | Self::RideWorkout
                | Self::RideCustom
                | Self::RideCustom2
                | Self::RideCustom3
                | Self::RideCustom4
                | Self::RideCustom5
                | Self::RideCustom6
                | Self::Sensors
                | Self::SensorsNearby
                | Self::SensorDetail
                | Self::PowerMeter
                | Self::SpeedSensor
                | Self::ForgetSensor
                | Self::RidePaused
                | Self::RideEnd
                | Self::RideDone
                | Self::Home
                | Self::HomeToday
                | Self::PhoneWindow
                | Self::PhoneDigits
                | Self::PhoneDone
                | Self::PhonePaired
                | Self::ForgetPhone
                | Self::History
                | Self::Bikes
                | Self::Battery
                | Self::RideMap
                | Self::RideClimbMap
                | Self::RideSegment
                | Self::RideSegmentMountain
                | Self::RideSegmentFlat
                | Self::RideLap
                | Self::SetupList
                | Self::SetupRide
                | Self::SetupListLarge
        )
    }

    /// What the screen is laid out for while the ride shows `flags`.
    const fn flags(self, flags: Flags) -> Flags {
        match self {
            Self::SetupRide => setup::EDITOR_FLAGS,
            _ => flags,
        }
    }

    /// The pages whose built-in must set MOVE to `Go::Next`.
    pub const fn deck(self) -> bool {
        matches!(
            self,
            Self::RideMain
                | Self::RideClimb
                | Self::RideWorkout
                | Self::RideMap
                | Self::RideClimbMap
                | Self::RideSegment
                | Self::RideSegmentMountain
                | Self::RideSegmentFlat
                | Self::RideLap
                | Self::RideCustom
                | Self::RideCustom2
                | Self::RideCustom3
                | Self::RideCustom4
                | Self::RideCustom5
                | Self::RideCustom6
        )
    }

    /// The page over the glance strip, where it leaves the strip's readings
    /// out to keep its room.
    const fn over_strip(self) -> Option<&'static Builtin> {
        match self {
            Self::RideClimbMap => Some(ride_climb_map::OVER_STRIP),
            Self::RideSegment => Some(ride_segment::BOTH_OVER_STRIP),
            Self::RideSegmentMountain => Some(ride_segment::MOUNTAIN_OVER_STRIP),
            Self::RideSegmentFlat => Some(ride_segment::FLAT_OVER_STRIP),
            _ => None,
        }
    }

    pub const fn builtin(self) -> &'static Builtin {
        match self {
            Self::RideMain => ride_main::BUILTIN,

            Self::RideClimb => ride_climb::BUILTIN,

            Self::RideWorkout => ride_workout::BUILTIN,

            Self::RideMap => ride_map::BUILTIN,

            Self::RideCustom
            | Self::RideCustom2
            | Self::RideCustom3
            | Self::RideCustom4
            | Self::RideCustom5
            | Self::RideCustom6 => ride_main::BUILTIN,

            Self::RidePaused => ride_paused::BUILTIN,

            Self::RideEnd => ride_end::BUILTIN,

            Self::Home => home::BUILTIN,

            Self::Brand => brand::BUILTIN,

            Self::Format => format::BUILTIN,

            Self::LoseRides => lose_rides::BUILTIN,

            Self::Sensors => sensors::BUILTIN,

            Self::FormatWait => format::WAIT,

            Self::TurnOff => power::TURN_OFF,

            Self::SyncFirst => power::SYNC_FIRST,

            Self::AutoOff => power::AUTO_OFF,

            Self::TurningOff => power::TURNING_OFF,

            Self::Charging => power::CHARGING,
            Self::SensorsNearby => sensors::NEARBY,

            Self::SensorDetail => sensors::DETAIL,

            Self::PowerMeter => sensors::POWER_METER,

            Self::SpeedSensor => sensors::SPEED_SENSOR,

            Self::ForgetSensor => sensors::FORGET,

            Self::ControlSheet => control_sheet::BUILTIN,

            Self::RideDone => ride_done::BUILTIN,
            Self::HomeToday => home::TODAY,
            Self::PhoneWindow => phone::WINDOW,
            Self::PhoneDigits => phone::DIGITS,
            Self::PhoneDone => phone::DONE,
            Self::PhonePaired => phone::PAIRED,
            Self::ForgetPhone => phone::FORGET,
            Self::History => history::BUILTIN,
            Self::Bikes => bikes::BUILTIN,
            Self::Battery => battery::BUILTIN,
            Self::RideClimbMap => ride_climb_map::BUILTIN,
            Self::RideSegment => ride_segment::BOTH,
            Self::RideSegmentMountain => ride_segment::MOUNTAIN,
            Self::RideSegmentFlat => ride_segment::FLAT,
            Self::RideLap => ride_lap::BUILTIN,
            Self::SetupList => setup::LIST,
            Self::SetupRide => setup::RIDE,
            Self::SetupListLarge => setup::LARGE_LIST,
        }
    }
}

/// A screen's nodes, preorder.
pub type Nodes = heapless::Vec<Node, MAX_NODES>;

/// A shipped screen: its tree, and what its buttons do. A test accepts
/// every one on every panel under every flag combination it mentions.
pub struct Builtin {
    pub tree: fn() -> Nodes,
    pub buttons: Buttons,
}

/// One screen solved on one device for what the ride shows: where each tile
/// goes. Its tree is the rider's when they
/// changed the screen, else the built-in's. A frame draws from it; input
/// solves it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Laid {
    id: ScreenId,
    screen: Screen,
    /// `screen` is the rider's, not the built-in's.
    changed: bool,
    flags: Flags,
    leaves: heapless::Vec<Placed, MAX_LEAVES>,
    focus: Focus,
    /// The rider wants the glance strip under a ride page.
    strip: bool,
    /// The rows it has: none where the page needs them.
    foot: u16,
}

impl Laid {
    /// `id` on `device`, if it has a built-in, showing `changed`
    /// when the rider changed it.
    #[inline(never)]
    pub fn new(
        id: ScreenId,
        device: &Device,
        flags: Flags,
        changed: Option<&Screen>,
    ) -> Option<Self> {
        Self::of(id, id.builtin(), device, flags, changed)
    }

    /// `id` with `builtin` in place of its own.
    #[inline(never)]
    fn of(
        id: ScreenId,
        builtin: &Builtin,
        device: &Device,
        flags: Flags,
        changed: Option<&Screen>,
    ) -> Option<Self> {
        let screen = match changed {
            Some(screen) => screen.clone(),
            None => {
                let controls = Controls::new(builtin.buttons, device.keys);
                Screen::builtin(id.key(), &(builtin.tree)(), device.scaled, controls)
            }
        };
        let mut laid = Self {
            id,
            screen,
            changed: changed.is_some(),
            flags: id.flags(flags),
            leaves: heapless::Vec::new(),
            focus: Focus::default(),
            strip: false,
            foot: 0,
        };
        laid.solve();
        Some(laid)
    }

    /// Solve again for `flags` and the rider's `changed` tree; false when
    /// they are what it was solved for.
    #[inline(never)]
    pub fn update(&mut self, flags: Flags, changed: Option<&Screen>) -> bool {
        let flags = self.id.flags(flags);
        let stale = self.changed != changed.is_some()
            || changed.is_some_and(|screen| self.screen != *screen);
        if !stale && flags == self.flags {
            return false;
        }
        if stale {
            self.screen = match changed {
                Some(screen) => screen.clone(),
                None => self.shipped(),
            };
            self.changed = changed.is_some();
            self.focus = Focus::default();
        }
        self.flags = flags;
        self.solve();
        true
    }

    /// The screen as the firmware ships it, with the glance strip's room in
    /// mind where the page needs that.
    #[inline(never)]
    fn shipped(&self) -> Screen {
        let over = self.id.over_strip().filter(|_| self.strip);
        let builtin = over.unwrap_or_else(|| self.id.builtin());
        let controls = self.screen.controls().clone();
        let at = *self.screen.tree().at();
        Screen::builtin(self.id.key(), &(builtin.tree)(), at, controls)
    }

    #[inline(never)]
    fn solve(&mut self) {
        let mut solved = Solved::EMPTY;
        let foot = self.screen.tree().at().unit(glance::UNITS);
        let strips = self.strip && self.id.deck();
        self.foot = 0;
        if strips && self.screen.solve_above(foot, self.flags, &mut solved) {
            self.foot = foot as u16;
        } else {
            solved = Solved::EMPTY;
            self.screen.solve(self.flags, &mut solved);
        }
        self.leaves = solved.leaves().iter().copied().collect();
    }

    pub fn solved(&self) -> Solved<'_> {
        let mut solved = Solved::EMPTY;
        let foot = usize::from(self.foot);
        if foot == 0 || !self.screen.solve_above(foot, self.flags, &mut solved) {
            self.screen.solve(self.flags, &mut solved);
        }
        solved
    }

    /// Show the glance strip under a ride page, or not; true when that
    /// moved the tiles.
    fn set_strip(&mut self, strip: bool) -> bool {
        if self.strip == strip {
            return false;
        }
        self.strip = strip;
        if !self.changed && self.id.over_strip().is_some() {
            self.screen = self.shipped();
        }
        self.solve();
        self.id.deck()
    }

    /// The rows at the bottom the glance strip has.
    pub fn foot(&self) -> usize {
        usize::from(self.foot)
    }

    pub const fn id(&self) -> ScreenId {
        self.id
    }

    pub const fn flags(&self) -> Flags {
        self.flags
    }

    pub const fn buttons(&self) -> &Buttons {
        self.screen.controls().buttons()
    }

    pub const fn controls(&self) -> &Controls {
        self.screen.controls()
    }

    pub const fn screen(&self) -> &Screen {
        &self.screen
    }

    pub fn leaves(&self) -> &[Placed] {
        &self.leaves
    }

    pub const fn focus(&self) -> Focus {
        self.focus
    }

    pub fn focus_mut(&mut self) -> &mut Focus {
        &mut self.focus
    }

    /// The tiles placed, each with its component and arg.
    pub fn tiles(&self) -> impl Iterator<Item = (u8, u8, &Placed)> {
        let nodes = self.screen.tree().nodes();
        self.leaves.iter().filter_map(move |placed| {
            match nodes[usize::from(placed.node)].what()? {
                What::Leaf { component, arg } => Some((component, arg, placed)),
                _ => None,
            }
        })
    }

    /// Draw every tile onto `out`, the focused one by its focused look.
    pub fn prepare(&self, data: &dyn Data, out: &mut Canvas) {
        let tree = self.screen.tree();
        let focused = self.focused();
        super::solve::prepare(tree, &self.leaves, focused, data, out);
    }

    /// The node of the tile ACT runs, if the focus is on a tile.
    #[inline(never)]
    fn focused(&self) -> Option<u8> {
        match input::focused(self.buttons(), &self.solved(), self.focus)? {
            Stop::Tile(placed) => Some(placed.node),
            Stop::Screen(_) => None,
        }
    }

    /// Where each gliding tile lands for `data`, in the tree's order.
    pub fn glides(&self, data: &dyn Data) -> [Option<Rect16>; GLIDES] {
        let at = self.screen.tree().at();
        let mut landed = [None; GLIDES];
        let glides = self.tiles().filter_map(|(component, arg, placed)| {
            registry::tile(component).glide(arg, placed, at, data)
        });
        for (slot, glide) in landed.iter_mut().zip(glides) {
            *slot = Some(glide.0);
        }
        landed
    }

    /// The box of the first tile of kind `component`, if one shows.
    pub fn box_of(&self, component: u8) -> Option<Rect> {
        self.tiles()
            .find(|(shown, _, _)| *shown == component)
            .map(|(_, _, placed)| placed.rect.rect())
    }
}

/// The Ride page `main` with its fields to change; none for a page of the
/// phone's with no room for the editor's title.
#[inline(never)]
pub fn editor(main: &Screen) -> Option<Screen> {
    let nodes = setup::editor(main.tree().nodes());
    let bytes: heapless::Vec<u8, { 4 * MAX_NODES }> =
        nodes.iter().flat_map(|node| node.bytes()).collect();
    let controls = Controls::plain(ScreenId::SetupRide.builtin().buttons);
    let key = ScreenId::SetupRide.key();
    Screen::parse(key, &bytes, main.tree().at(), controls).ok()
}

/// The main ride page, which every ride page's sign and bar read, and the
/// built-in shown, solved when it opens: two screens' room in the runtime
/// however many screens have trees. A screen that leaves ACT free keeps its
/// focus for the next time it opens, as Home keeps its card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Laids {
    main: Laid,
    shown: Option<Laid>,
    sheet: Option<Laid>,
    /// Kept here rather than in the frame's `View`, whose stack room is
    /// spent.
    facts: crate::screens::sheet::Facts,
    open: Option<ScreenId>,
    strip: bool,
    kept: [Focus; ScreenId::COUNT],
}

impl Laids {
    #[inline(never)]
    pub fn new(device: &Device, flags: Flags, changed: &Screens) -> Self {
        let main = ScreenId::RideMain;
        Self {
            main: Laid::new(main, device, flags, changed.screen(main.key()))
                .expect("the main page has a tree"),
            shown: None,
            sheet: None,
            facts: Default::default(),
            open: None,
            strip: false,
            kept: [Focus::default(); ScreenId::COUNT],
        }
    }

    /// The main page solved from `screen`, an accepted tree, in place of
    /// the built-in.
    #[cfg(test)]
    pub fn with_main(screen: Screen, flags: Flags) -> Self {
        let mut main = Laid {
            id: ScreenId::RideMain,
            screen,
            changed: true,
            flags,
            leaves: heapless::Vec::new(),
            focus: Focus::default(),
            strip: false,
            foot: 0,
        };
        main.solve();
        Self {
            main,
            shown: None,
            sheet: None,
            facts: Default::default(),
            open: None,
            strip: false,
            kept: [Focus::default(); ScreenId::COUNT],
        }
    }

    pub fn get(&self, id: ScreenId) -> Option<&Laid> {
        match id {
            ScreenId::RideMain => Some(&self.main),
            ScreenId::ControlSheet => self.sheet.as_ref(),
            _ => self.shown.as_ref().filter(|laid| laid.id == id),
        }
    }

    pub fn get_mut(&mut self, id: ScreenId) -> Option<&mut Laid> {
        match id {
            ScreenId::RideMain => Some(&mut self.main),
            ScreenId::ControlSheet => self.sheet.as_mut(),
            _ => self.shown.as_mut().filter(|laid| laid.id == id),
        }
    }

    pub fn main(&self) -> &Laid {
        &self.main
    }

    pub fn sheet(&self) -> Option<&Laid> {
        self.sheet.as_ref()
    }

    /// Open the sheet the way the rider's controls ask for it.
    pub fn open_sheet(&mut self, device: &Device, large: bool, buttons_only: bool) {
        if self.sheet.is_none() {
            let builtin = control_sheet::with(large, buttons_only);
            let id = ScreenId::ControlSheet;
            self.sheet = Laid::of(id, builtin, device, self.main.flags, None);
        }
    }

    /// Show the glance strip under the ride pages, or not; true when that
    /// moved any tiles.
    pub fn set_strip(&mut self, strip: bool) -> bool {
        self.strip = strip;
        let main = self.main.set_strip(strip);
        let shown = self.shown.as_mut().map(|laid| laid.set_strip(strip));
        main || shown.unwrap_or(false)
    }

    /// The rows the glance strip has under ride page `id`.
    pub fn foot(&self, id: ScreenId) -> usize {
        self.get(id).map_or(0, Laid::foot)
    }

    pub fn close_sheet(&mut self) {
        self.sheet = None;
    }

    pub fn sheet_with_facts(&self) -> Option<(&Laid, &crate::screens::sheet::Facts)> {
        Some((self.sheet.as_ref()?, &self.facts))
    }

    pub fn set_sheet_facts(&mut self, facts: crate::screens::sheet::Facts) {
        self.facts = facts;
    }

    /// Solve the main page and the screen shown again if the flags or the
    /// screens the rider `changed` did; true when any did.
    pub fn update(&mut self, flags: Flags, changed: &Screens) -> bool {
        let tree = |id: ScreenId| changed.screen(id.key());
        let main = self.main.update(flags, tree(ScreenId::RideMain));
        let Some(laid) = self.shown.as_mut() else {
            return main;
        };
        let shown = match laid.id {
            // A field keeps its node, so the focus stays on it.
            ScreenId::SetupRide if main => {
                let focus = laid.focus;
                let stale = laid.update(flags, editor(&self.main.screen).as_ref());
                laid.focus = focus;
                stale
            }
            ScreenId::SetupRide => false,
            id => laid.update(flags, tree(id)),
        };
        main || shown
    }

    /// Show `id`: a screen opened afresh is solved, if it has a tree. One
    /// with an ACT of its own starts on it; one that leaves ACT free starts
    /// where its focus was when it last closed, its first stop at first.
    #[inline(never)]
    pub fn show(&mut self, id: ScreenId, device: &Device, changed: &Screens) {
        if self.open == Some(id) {
            return;
        }
        self.open = Some(id);
        self.main.focus = Focus::default();
        if let Some(closed) = &self.shown {
            self.kept[closed.id as usize] = closed.focus;
        }
        self.shown = match id {
            ScreenId::RideMain => None,
            _ => {
                let editor = match id {
                    ScreenId::SetupRide => editor(&self.main.screen),
                    _ => None,
                };
                let screen = editor.as_ref().or_else(|| changed.screen(id.key()));
                Laid::new(id, device, self.main.flags, screen)
            }
        };
        if let Some(laid) = &mut self.shown {
            laid.set_strip(self.strip);
        }
        if let Some(laid) = self
            .shown
            .as_mut()
            .filter(|laid| laid.buttons().act.is_none())
            .filter(|laid| laid.solved().opening().is_none())
        {
            laid.focus = self.kept[id as usize];
        }
    }
}
