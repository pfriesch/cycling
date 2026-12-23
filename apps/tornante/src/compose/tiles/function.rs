//! Function-key widgets for a ride page: a small labelled tile that runs a
//! ride action when it has the focus. These are the first three actions the
//! C606 already knows; light controls need a connected light transport.
use crate::compose::data::Data;
use crate::compose::input::{Action, Go, SheetAct};
use crate::compose::solve::Placed;
use crate::compose::tile::{Arg, Form, Forms, Tile, forms};
use device_api::input::Role;
use firmware_shell::rendering::font::FaceRole;
use tornante_draw::canvas::Canvas;
use tornante_draw::chrome::{ACCENT, Align, SECONDARY};
use tornante_draw::scaled::Scaled;

/// The action a function-key widget runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    Lap,
    Pause,
    Page,
    Theme,
    CourseOff,
    ExtendStep,
    Dimmer,
    Brighter,
    Sensors,
    Phone,
    Power,
    BackToStart,
    Auto,
    Lock,
    Place,
    Climb,
    Bell,
}

impl Arg for Function {
    fn decode(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Lap),
            1 => Some(Self::Pause),
            2 => Some(Self::Page),
            3 => Some(Self::Theme),
            4 => Some(Self::CourseOff),
            5 => Some(Self::ExtendStep),
            6 => Some(Self::Dimmer),
            7 => Some(Self::Brighter),
            8 => Some(Self::Sensors),
            9 => Some(Self::Phone),
            10 => Some(Self::Power),
            11 => Some(Self::BackToStart),
            12 => Some(Self::Auto),
            13 => Some(Self::Lock),
            14 => Some(Self::Place),
            15 => Some(Self::Climb),
            16 => Some(Self::Bell),
            _ => None,
        }
    }

    fn encode(self) -> u8 {
        match self {
            Self::Lap => 0,
            Self::Pause => 1,
            Self::Page => 2,
            Self::Theme => 3,
            Self::CourseOff => 4,
            Self::ExtendStep => 5,
            Self::Dimmer => 6,
            Self::Brighter => 7,
            Self::Sensors => 8,
            Self::Phone => 9,
            Self::Power => 10,
            Self::BackToStart => 11,
            Self::Auto => 12,
            Self::Lock => 13,
            Self::Place => 14,
            Self::Climb => 15,
            Self::Bell => 16,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Lap => "LAP",
            Self::Pause => "PAUSE",
            Self::Page => "PAGE",
            Self::Theme => "THEME",
            Self::CourseOff => "COURSE",
            Self::ExtendStep => "EXTEND",
            Self::Dimmer => "DIM",
            Self::Brighter => "BRIGHT",
            Self::Sensors => "SENSORS",
            Self::Phone => "PHONE",
            Self::Power => "POWER",
            Self::BackToStart => "BACK",
            Self::Auto => "AUTO",
            Self::Lock => "LOCK",
            Self::Place => "PLACE",
            Self::Climb => "CLIMB",
            Self::Bell => "BELL",
        }
    }
}

pub struct FunctionKey;

impl Tile for FunctionKey {
    type Arg = Function;
    const NAME: &'static str = "function";

    fn forms(function: Function, at: &Scaled) -> Forms {
        let face = at.face(FaceRole::Caption);
        forms(&[Form::text(face, function.label().as_bytes())])
    }

    fn prepare(function: Function, placed: &Placed, at: &Scaled, _: &dyn Data, out: &mut Canvas) {
        let face = at.face(FaceRole::Caption);
        let rect = placed.rect;
        out.fit(
            &[face],
            function.label().as_bytes(),
            usize::from(rect.width()),
            usize::from(rect.left),
            usize::from(rect.bottom),
            Align::Left,
            SECONDARY,
        );
    }

    fn focused(function: Function, placed: &Placed, at: &Scaled, _: &dyn Data, out: &mut Canvas) {
        let face = at.face(FaceRole::Caption);
        let rect = placed.rect;
        out.fit(
            &[face],
            function.label().as_bytes(),
            usize::from(rect.width()),
            usize::from(rect.left),
            usize::from(rect.bottom),
            Align::Left,
            ACCENT,
        );
    }

    fn action(function: Function) -> Option<Action> {
        Some(match function {
            Function::Lap => Action::Ride(Role::Back),
            Function::Pause => Action::Ride(Role::Act),
            Function::Page => Action::Go(Go::Next),
            Function::Theme => Action::Sheet(SheetAct::DayNight),
            Function::CourseOff => Action::CourseOff,
            Function::ExtendStep => Action::ExtendStep,
            Function::Dimmer => Action::Sheet(SheetAct::Dimmer),
            Function::Brighter => Action::Sheet(SheetAct::Brighter),
            Function::Sensors => Action::Sheet(SheetAct::Sensors),
            Function::Phone => Action::Sheet(SheetAct::Phone),
            Function::Power => Action::Go(Go::TurnOff),
            Function::BackToStart => Action::BackToStart,
            Function::Auto => Action::AutoBrightness,
            Function::Lock => Action::LockScreen,
            Function::Place => Action::NextPlace,
            Function::Climb => Action::NextClimb,
            Function::Bell => Action::Bell,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_function_key_runs_the_named_ride_action() {
        assert_eq!(
            FunctionKey::action(Function::Lap),
            Some(Action::Ride(Role::Back))
        );
        assert_eq!(
            FunctionKey::action(Function::Pause),
            Some(Action::Ride(Role::Act))
        );
        assert_eq!(
            FunctionKey::action(Function::Page),
            Some(Action::Go(Go::Next))
        );
        assert_eq!(
            FunctionKey::action(Function::CourseOff),
            Some(Action::CourseOff)
        );
        assert_eq!(
            FunctionKey::action(Function::ExtendStep),
            Some(Action::ExtendStep)
        );
        assert_eq!(
            FunctionKey::action(Function::Dimmer),
            Some(Action::Sheet(SheetAct::Dimmer))
        );
        assert_eq!(
            FunctionKey::action(Function::Brighter),
            Some(Action::Sheet(SheetAct::Brighter))
        );
        assert_eq!(
            FunctionKey::action(Function::Sensors),
            Some(Action::Sheet(SheetAct::Sensors))
        );
        assert_eq!(
            FunctionKey::action(Function::Phone),
            Some(Action::Sheet(SheetAct::Phone))
        );
        assert_eq!(
            FunctionKey::action(Function::Power),
            Some(Action::Go(Go::TurnOff))
        );
        assert_eq!(
            FunctionKey::action(Function::BackToStart),
            Some(Action::BackToStart)
        );
        assert_eq!(
            FunctionKey::action(Function::Auto),
            Some(Action::AutoBrightness)
        );
        assert_eq!(
            FunctionKey::action(Function::Lock),
            Some(Action::LockScreen)
        );
        assert_eq!(
            FunctionKey::action(Function::Place),
            Some(Action::NextPlace)
        );
        assert_eq!(
            FunctionKey::action(Function::Climb),
            Some(Action::NextClimb)
        );
        assert_eq!(FunctionKey::action(Function::Bell), Some(Action::Bell));
        assert_eq!(Function::Lap.label(), "LAP");
        assert_eq!(Function::Bell.label(), "BELL");
    }

    #[test]
    fn every_function_key_is_accepted_on_a_ride_page() {
        use crate::compose::builtin::ScreenId;
        use crate::compose::input::Controls;
        use crate::compose::node::{Node, Size};
        use crate::compose::parse::Screen;
        use crate::compose::registry::FUNCTION;
        use tornante_draw::scaled::BASE;

        for raw in 0..=16u8 {
            let controls = Controls::new(
                ScreenId::RideMain.builtin().buttons,
                tornante_draw::C606.keys,
            );
            let node = Node::leaf(FUNCTION, raw, Size::CONTENT);
            let bytes = node.bytes();
            Screen::parse(0, &bytes, &BASE, controls)
                .unwrap_or_else(|why| panic!("function {raw}: {why}"));
        }
    }
}
