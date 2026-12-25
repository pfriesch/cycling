//! The ride pages' settings, walked with the buttons and with a finger.
use super::touch::touch;
use super::*;
use crate::app::Overrides;
use crate::compose::builtin::setup::Slot;
use crate::compose::builtin::{ScreenId, main_tree};
use crate::compose::input::{Action, SheetAct};
use crate::compose::kit::field::Field;
use crate::compose::kit::lead::Lead;
use crate::compose::registry::SETUP_ROW;
use crate::screens::ride::RidePage;
use crate::screens::setup::{Note, Title};
use crate::screens::workout::Page;
use device_api::storage::Region;
use std::boxed::Box;
use std::vec::Vec;
use tornante_domain::testing::JournalFlash;

struct Settings {
    runtime: Runtime,
    radio: Radio,
    flash: JournalFlash,
    now: u64,
}

impl Settings {
    /// The ride pages' settings, opened from the sheet over Home.
    fn opened() -> Self {
        let mut settings = Self::at_top();
        settings.enter("Ride pages");
        settings
    }

    fn enter(&mut self, name: &str) {
        self.step_to(name);
        self.press(Role::Act);
    }

    /// Home with the sheet's Settings just tapped.
    fn at_top() -> Self {
        let mut runtime = booted(Profile::HeartRate);
        runtime.attach_screens(Box::leak(Box::new(Overrides::new())));
        runtime.navigation.go(To::Page(Page::Home));
        let mut settings = Self {
            runtime,
            radio: Radio::new(),
            flash: JournalFlash::of(Region::Screens),
            now: 1000,
        };
        settings.pass();
        settings.runtime.open_sheet();
        settings.open();
        settings
    }

    fn open(&mut self) {
        let (action, now) = (Action::Sheet(SheetAct::Settings), self.now);
        self.runtime
            .carry(action, false, (now, now), &mut self.radio);
    }

    /// The steps of a pass the settings take part in.
    fn pass(&mut self) {
        self.runtime.serve_screens(&mut self.flash);
        self.runtime.setup_saved(self.now);
        self.runtime.refresh_setup();
    }

    fn press(&mut self, role: Role) {
        self.now += 400;
        let now = self.now;
        self.runtime
            .input_received(super::press(role), now, now, &mut self.radio);
        self.pass();
    }

    fn title(&self) -> Title {
        self.runtime.setup.shown().title
    }

    fn row(&self, name: &str) -> (Note, bool) {
        let rows = self.runtime.setup.shown().rows.iter().flatten();
        let mut named = rows.filter(|row| row.name == name);
        let row = named.next().unwrap_or_else(|| panic!("no row {name}"));
        (row.note, row.focused)
    }

    fn step_to(&mut self, name: &str) {
        for _ in 0..60 {
            let rows = self.runtime.setup.shown().rows.iter().flatten();
            if rows.into_iter().any(|row| row.focused && row.name == name) {
                return;
            }
            self.press(Role::Move);
        }
        panic!("MOVE never reaches {name}");
    }

    fn fields(&self) -> Vec<Slot> {
        let main = self.runtime.composition.main();
        let nodes = main.screen().tree().nodes().iter();
        nodes.filter_map(|&node| Slot::of(node)).collect()
    }
}

const SHIPPED: [Slot; 5] = [
    Slot::Lead(Lead::Ride),
    Slot::Field(Field::HeartTag),
    Slot::Field(Field::Cad),
    Slot::Field(Field::SpdUnderPower),
    Slot::Field(Field::Dist),
];

#[test]
fn act_turns_a_page_off_and_on_and_move_passes_the_workout() {
    let mut settings = Settings::opened();
    assert_eq!(settings.runtime.navigation.page(), Page::Setup);
    assert!(!settings.runtime.sheet_open());
    assert_eq!(settings.row("Ride"), (Note::Fields(5), true));
    settings.step_to("Lap");
    assert_eq!(settings.row("Lap"), (Note::On, true));
    let off = |settings: &Settings| {
        let options = &settings.runtime.preferences.options;
        options.pages_off.contains(RidePage::Lap)
    };
    settings.press(Role::Act);
    assert_eq!((settings.row("Lap").0, off(&settings)), (Note::Off, true));
    settings.press(Role::Act);
    assert_eq!((settings.row("Lap").0, off(&settings)), (Note::On, false));
    settings.step_to("Map");
    settings.press(Role::Move);
    assert!(settings.row("Helpers").1, "Workout has nothing to set");
    settings.press(Role::Move);
    assert!(settings.row("Ride").1);
    settings.press(Role::Back);
    assert_eq!(settings.title(), Title::Settings);
    settings.press(Role::Back);
    assert_eq!(settings.runtime.navigation.page(), Page::Home);
}

#[test]
fn a_field_takes_another_reading_at_once_and_after_a_restart() {
    let mut settings = Settings::opened();
    settings.press(Role::Act);
    assert_eq!(settings.title(), Title::Ride);
    assert_eq!(settings.runtime.setup.shown().place, (1, 5));
    settings.press(Role::Move);
    assert_eq!(settings.runtime.setup.shown().place, (2, 5));
    settings.press(Role::Act);
    assert_eq!(settings.title(), Title::Field(2));
    assert_eq!(settings.row("Heart rate"), (Note::Chosen, true));
    settings.step_to("Grade");
    settings.press(Role::Act);
    assert_eq!(settings.title(), Title::Ride, "a choice goes back up");
    let mut graded = SHIPPED;
    graded[1] = Slot::Field(Field::Grade);
    settings.runtime.compose_shown();
    assert_eq!(settings.fields(), graded);
    assert_eq!(settings.runtime.setup.shown().place, (2, 5));

    let mut again = Settings::opened();
    again.flash = settings.flash;
    again
        .runtime
        .attach_screens(Box::leak(Box::new(Overrides::new())));
    again.pass();
    again.runtime.compose_shown();
    assert_eq!(again.fields(), graded, "kept over a restart");
    let screens = again.runtime.screens();
    assert!(screens.screen(ScreenId::RideMain.key()).is_some());

    // The page as shipped is no change of the rider's.
    again.press(Role::Act);
    again.press(Role::Move);
    again.press(Role::Act);
    assert_eq!(again.row("Grade"), (Note::Chosen, true));
    again.step_to("Heart rate");
    again.press(Role::Act);
    again.runtime.compose_shown();
    assert_eq!(again.fields(), SHIPPED);
    let screens = again.runtime.screens();
    assert!(screens.screen(ScreenId::RideMain.key()).is_none());
}

#[test]
fn the_helpers_are_set_from_their_lists() {
    let mut settings = Settings::opened();
    settings.step_to("Helpers");
    settings.press(Role::Act);
    assert_eq!(settings.title(), Title::Helpers);
    assert_eq!(settings.row("Pacer"), (Note::Off, true));
    settings.press(Role::Act);
    assert_eq!(settings.title(), Title::Pacer);
    assert_eq!(settings.row("Off"), (Note::Chosen, true));
    settings.step_to("28 km/h");
    settings.press(Role::Act);
    assert_eq!(settings.title(), Title::Helpers, "a choice goes back up");
    assert_eq!(settings.row("Pacer"), (Note::Speed(280), true));
    settings.press(Role::Act);
    assert_eq!(settings.row("28 km/h"), (Note::Chosen, true));
    settings.press(Role::Back);

    settings.step_to("Sunset");
    settings.press(Role::Act);
    assert_eq!(settings.row("Sunset"), (Note::Off, true));
    settings.press(Role::Act);
    assert_eq!(settings.row("Sunset"), (Note::On, true));

    settings.step_to("Altitude");
    settings.press(Role::Act);
    assert_eq!(settings.title(), Title::Altitude);
    settings.press(Role::Act);
    let toast = settings.runtime.navigation.toast_shown();
    assert!(toast.is_some(), "no fix to set it from");
    settings.press(Role::Back);
    assert_eq!(settings.title(), Title::Helpers);
    settings.press(Role::Back);
    assert_eq!(settings.title(), Title::Pages);
    assert!(settings.row("Helpers").1);
}

#[test]
fn the_leading_number_changes_and_refuses_what_no_band_shows() {
    let mut settings = Settings::opened();
    settings.press(Role::Act);
    settings.press(Role::Act);
    assert_eq!(settings.title(), Title::Field(1));
    assert_eq!(settings.row("Power"), (Note::Chosen, true));
    settings.step_to("Lap time");
    settings.press(Role::Act);
    assert!(settings.runtime.navigation.toast_shown().is_some());
    assert_eq!(settings.fields(), SHIPPED);
    settings.press(Role::Act);
    settings.step_to("Heart rate");
    settings.press(Role::Act);
    settings.runtime.compose_shown();
    assert_eq!(settings.fields()[0], Slot::Lead(Lead::Of(Field::Heart)));
}

#[test]
fn a_tap_on_a_row_acts_on_it() {
    let mut settings = Settings::opened();
    settings.runtime.compose_shown();
    let rect = {
        let laids = settings.runtime.composition.laids();
        let laid = laids.get(ScreenId::SetupList).unwrap();
        let mut rows = laid.tiles().filter(|&(kind, ..)| kind == SETUP_ROW);
        let placed = rows.nth(1).unwrap().2;
        placed.rect.rect()
    };
    let at = (
        rect.center_x() as u16,
        usize::midpoint(rect.top, rect.bottom) as u16,
    );
    settings.now += 400;
    touch(
        &mut settings.runtime,
        &mut settings.radio,
        &[at],
        settings.now,
    );
    settings.pass();
    assert_eq!(settings.row("Climb"), (Note::Off, true));
}

/// A ride recording, with the settings opened from the sheet.
fn settings_on_a_ride() -> (Runtime, Radio) {
    let mut journal = Journal::erased();
    let mut radio = Radio::new();
    let mut runtime = ready_runtime(&mut journal, &mut radio);
    runtime.navigation.go(To::Page(Page::Ride));
    runtime.input_received(press(Role::Act), 1000, 1000, &mut radio);
    tick(&mut runtime, &mut journal, &mut radio, 1000);
    assert!(runtime.ride.recording());
    runtime.open_sheet();
    let action = Action::Sheet(SheetAct::Settings);
    runtime.carry(action, false, (2000, 2000), &mut radio);
    (runtime, radio)
}

#[test]
fn a_ride_keeps_its_pages_but_not_how_they_look() {
    let (mut runtime, mut radio) = settings_on_a_ride();
    assert_eq!(runtime.navigation.page(), Page::Setup);
    let mut now = 2000;
    let mut press = |runtime: &mut Runtime, role| {
        now += 400;
        runtime.input_received(super::press(role), now, now, &mut radio);
        runtime.refresh_setup();
    };
    let title = |runtime: &Runtime| runtime.setup.shown().title;
    let row = |runtime: &Runtime, at: usize| runtime.setup.shown().rows[at].unwrap();
    runtime.refresh_setup();
    assert_eq!(row(&runtime, 2).note, Note::Word("After ride"));
    press(&mut runtime, Role::Move);
    press(&mut runtime, Role::Move);
    press(&mut runtime, Role::Act);
    assert_eq!(title(&runtime), Title::Settings, "the pages wait");
    press(&mut runtime, Role::Move);
    press(&mut runtime, Role::Move);
    press(&mut runtime, Role::Act);
    assert_eq!(title(&runtime), Title::Display);
    press(&mut runtime, Role::Act);
    assert_eq!(row(&runtime, 0).note, Note::Word("Day"));
    assert!(runtime.style().is_day());
    press(&mut runtime, Role::Back);
    press(&mut runtime, Role::Back);
    assert_eq!(runtime.navigation.page(), Page::Ride);
    // A ride that starts over the ride pages' settings takes the screen.
    runtime.navigation.go(To::Page(Page::Setup));
    runtime.setup.show_pages();
    runtime.refresh_setup();
    assert_eq!(runtime.navigation.page(), Page::Ride);
}

#[test]
fn every_choice_comes_round_again_and_is_kept_with_the_options() {
    let mut settings = Settings::at_top();
    for (list, names) in [
        (
            "Display",
            &[
                "Theme",
                "Backlight",
                "High contrast",
                "Colors",
                "Zone blend",
                "Glance strip",
            ][..],
        ),
        (
            "Controls",
            &["Large targets", "Hold to confirm", "Buttons only"],
        ),
    ] {
        settings.enter(list);
        for name in names {
            settings.step_to(name);
            let (first, options) = (settings.row(name).0, settings.runtime.preferences.options);
            let mut steps = 0;
            loop {
                settings.press(Role::Act);
                steps += 1;
                if settings.row(name).0 == first {
                    break;
                }
                assert_ne!(settings.runtime.preferences.options, options, "{name}");
                assert!(steps < 6, "{name} never comes round");
            }
            assert!(steps > 1, "{name}");
            assert_eq!(settings.runtime.preferences.options, options, "{name}");
        }
        settings.press(Role::Back);
    }
}

#[test]
fn large_targets_show_four_rows_and_move_scrolls_to_the_rest() {
    let mut settings = Settings::at_top();
    settings.enter("Controls");
    settings.press(Role::Act);
    settings.press(Role::Back);
    settings.step_to("Display");
    settings.press(Role::Act);
    assert_eq!(settings.runtime.setup.screen(), ScreenId::SetupListLarge);
    assert_eq!(
        settings.runtime.setup.shown().rows.iter().flatten().count(),
        4
    );
    settings.step_to("Glance strip");
    settings.press(Role::Act);
    assert!(settings.runtime.preferences.options.strip);
}

#[test]
fn every_choice_fits_every_field_of_each_layout_on_every_panel() {
    use crate::compose::Screen;
    use crate::compose::builtin::{editor, layouts};
    use crate::screens::setup::CHOICES;
    let key = ScreenId::RideMain.key();
    for device in tornante_draw::panels::ALL {
        for tree in [main_tree(), layouts::three(), layouts::eight()] {
            for at in 0..tree.len() {
                let Some(slot) = Slot::of(tree[at]) else {
                    continue;
                };
                for choice in &CHOICES {
                    let Some(put) = crate::app::setup::put(choice, slot, &tree) else {
                        continue;
                    };
                    let mut nodes = tree.clone();
                    nodes[at] = put.at(nodes[at]);
                    let bytes: Vec<u8> = nodes.iter().flat_map(|node| node.bytes()).collect();
                    let controls = ScreenId::controls(key, device.keys);
                    let screen = Screen::parse(key, &bytes, &device.scaled, controls)
                        .unwrap_or_else(|why| panic!("{choice:?} at {at}: {why}"));
                    assert!(editor(&screen).is_some(), "{choice:?} at {at}: no editor");
                }
            }
        }
    }
}
