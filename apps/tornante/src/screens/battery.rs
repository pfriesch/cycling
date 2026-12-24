//! The bike computer's battery: its charge and time left, how long a full
//! charge lasts, health, full charges taken, and one session of its log.

use crate::clock::{Day, Zone};
use core::fmt::Write;
use tornante_domain::kept::battery_log::{Kind, Log};
use tornante_draw::text::Text;

/// The width of one session line or its detail.
pub const ROW_WIDTH: usize = 24;
/// The widest session line and detail a row holds, for their layout.
pub const SESSION_WIDEST: &[u8] = b"31 Dec charge 100-100%";
pub const DETAIL_WIDEST: &[u8] = b"1092:15 h, 600% an hour";

#[derive(Clone)]
pub struct Battery {
    percent: Option<u8>,
    charging: bool,
    minutes_left: Option<u16>,
    /// How long a full charge lasts, in minutes.
    full_minutes: Option<u16>,
    /// Health against the best this device has had, in percent.
    health: Option<u8>,
    /// Full charges taken, in tenths.
    cycles_tenths: u32,
    session: Text<ROW_WIDTH>,
    detail: Text<ROW_WIDTH>,
    /// Sessions back from the newest that the last two rows show.
    back: usize,
    /// The page was opened from the bike computer's row on SENSORS, so BACK
    /// returns there.
    from_sensors: bool,
}

impl Default for Battery {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Battery {
    pub const EMPTY: Self = Self {
        percent: None,
        charging: false,
        minutes_left: None,
        full_minutes: None,
        health: None,
        cycles_tenths: 0,
        session: Text::new(),
        detail: Text::new(),
        back: 0,
        from_sensors: false,
    };

    /// Open on the newest session from Home's swipe; BACK returns Home.
    pub fn open_home(&mut self) {
        self.back = 0;
        self.from_sensors = false;
    }

    /// Open on the newest session from SENSORS; BACK returns to that row.
    pub fn open_device(&mut self) {
        self.back = 0;
        self.from_sensors = true;
    }

    pub fn from_sensors(&self) -> bool {
        self.from_sensors
    }

    /// Show the session before, wrapping to the newest.
    pub fn step(&mut self, log: &Log) {
        self.back = (self.back + 1) % log.sessions().len().max(1);
    }

    pub fn update(
        &mut self,
        log: &Log,
        percent: Option<u8>,
        left: Option<u16>,
        charging: bool,
        zone: Zone,
    ) {
        self.percent = percent;
        self.minutes_left = left;
        self.charging = charging;
        let age = log.health();
        self.full_minutes = age.full_minutes;
        self.health = age.percent;
        self.cycles_tenths = age.cycles_tenths();
        self.session = Text::new();
        self.detail = Text::new();
        let sessions = log.sessions();
        self.back = self.back.min(sessions.len().saturating_sub(1));
        let Some(shown) = sessions.iter().rev().nth(self.back) else {
            return;
        };
        if shown.start_s != 0 {
            let day = zone.local(u64::from(shown.start_s)).day();
            let month = Day::MONTHS[usize::from(day.month - 1)];
            let _ = write!(self.session, "{} {month} ", day.date);
        }
        let kind = match shown.kind {
            Kind::Charge => "charge",
            Kind::Drain => "use",
        };
        let _ = write!(self.session, "{kind} {}-{}%", shown.from, shown.to);
        let _ = match (shown.kind, shown.minutes) {
            (Kind::Charge, 0) => write!(self.detail, "While off"),
            (_, minutes) => {
                let rate = (u32::from(shown.points) * 60).checked_div(u32::from(minutes));
                match rate.filter(|_| minutes >= 10) {
                    Some(rate) => write!(self.detail, "{}, {rate}% an hour", Hours(minutes)),
                    None => write!(self.detail, "{}", Hours(minutes)),
                }
            }
        };
    }

    pub fn percent(&self) -> Option<u8> {
        self.percent
    }

    pub fn charging(&self) -> bool {
        self.charging
    }

    pub fn minutes_left(&self) -> Option<u16> {
        self.minutes_left
    }

    pub fn full_minutes(&self) -> Option<u16> {
        self.full_minutes
    }

    pub fn health(&self) -> Option<u8> {
        self.health
    }

    /// Full charges taken, in tenths.
    pub fn cycles_tenths(&self) -> u32 {
        self.cycles_tenths
    }

    pub fn session(&self) -> &str {
        self.session.as_str()
    }

    pub fn detail(&self) -> &str {
        self.detail.as_str()
    }
}

/// Minutes as hours and minutes, `9:05 h`.
pub struct Hours(pub u16);

impl core::fmt::Display for Hours {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}:{:02} h", self.0 / 60, self.0 % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tornante_domain::kept::battery_log::{Report, Watch};

    #[test]
    fn the_page_holds_the_age_and_one_session_at_a_time() {
        let mut watch = Watch::new();
        let mut battery = Battery::default();
        battery.update(watch.log(), None, None, false, Zone::utc(0));
        assert_eq!(battery.percent(), None);
        assert_eq!(battery.minutes_left(), None);
        assert!(!battery.charging());
        assert_eq!(battery.full_minutes(), None);
        assert_eq!(battery.health(), None);
        assert_eq!(battery.cycles_tenths(), 0);
        assert_eq!(battery.session(), "");
        assert_eq!(battery.detail(), "");
        let mut now = 0;
        let mut go = |from: u8, to: u8, minutes: u64| {
            for step in 0..=from.abs_diff(to) {
                let charging = to > from;
                watch.observe(
                    Report {
                        percent: if charging { from + step } else { from - step },
                        millivolts: 3_900,
                        charging,
                        utc_s: Some(20_778 * 86_400),
                    },
                    now,
                );
                now += minutes * 60_000;
            }
        };
        for _ in 0..3 {
            go(90, 50, 9);
            go(50, 90, 2);
        }
        battery.update(watch.log(), Some(84), Some(605), false, Zone::utc(0));
        assert_eq!(battery.percent(), Some(84));
        assert_eq!(battery.minutes_left(), Some(605));
        assert_eq!(battery.full_minutes(), Some(900));
        assert_eq!(battery.health(), Some(100));
        assert_eq!(battery.cycles_tenths(), 12);
        assert_eq!(battery.session(), "21 Nov charge 50-90%");
        assert_eq!(battery.detail(), "1:20 h, 30% an hour");
        battery.step(watch.log());
        battery.update(watch.log(), Some(84), None, false, Zone::utc(0));
        assert_eq!(battery.session(), "21 Nov use 90-50%");
        for _ in 0..5 {
            battery.step(watch.log());
        }
        battery.update(watch.log(), Some(84), None, true, Zone::utc(0));
        assert_eq!(battery.session(), "21 Nov charge 50-90%", "wraps");
        assert!(battery.charging());
        assert_eq!(battery.session().len(), 20);
        assert!(battery.detail().len() <= ROW_WIDTH);
        assert!(SESSION_WIDEST.len() <= ROW_WIDTH);
        assert!(DETAIL_WIDEST.len() <= ROW_WIDTH);
    }

    #[test]
    fn the_page_remembers_whether_it_opened_from_sensors_or_home() {
        let mut battery = Battery::default();
        assert!(!battery.from_sensors());
        battery.open_device();
        assert!(battery.from_sensors());
        battery.open_home();
        assert!(!battery.from_sensors());
    }

    fn logged() -> Watch {
        let mut watch = Watch::new();
        let mut now = 0;
        for (from, to, minutes) in [(90u8, 50u8, 9u64), (50, 90, 2)].repeat(3) {
            for step in 0..=from.abs_diff(to) {
                let charging = to > from;
                watch.observe(
                    Report {
                        percent: if charging { from + step } else { from - step },
                        millivolts: 3_900,
                        charging,
                        utc_s: Some(20_778 * 86_400),
                    },
                    now,
                );
                now += minutes * 60_000;
            }
        }
        watch
    }

    fn page_canvas_on<'a>(
        device: &'static tornante_draw::Device,
        battery: &'a Battery,
    ) -> tornante_draw::canvas::Canvas<'a> {
        use crate::screens::workout::{Page, View};
        let mut view = View::new(Page::Battery, 0, None);
        view.device = device;
        view.show_battery(battery);
        view.compose_main();
        view.prepare();
        view.canvas().clone()
    }

    fn page_canvas(battery: &Battery) -> tornante_draw::canvas::Canvas<'_> {
        page_canvas_on(&tornante_draw::C606, battery)
    }

    #[test]
    fn the_page_shows_its_charge_age_and_one_session() {
        let watch = logged();
        let mut battery = Battery::default();
        battery.update(watch.log(), Some(84), Some(605), false, Zone::utc(0));
        let canvas = page_canvas(&battery);
        use tornante_draw::theme::DARK;
        assert!(canvas.shows("Battery"));
        assert!(canvas.shows("--:--"), "the header keeps its clock");
        assert_eq!(canvas.find("84").map(|run| run.color), Some(DARK.text));
        assert_eq!(canvas.find("%").map(|run| run.color), Some(DARK.text));
        assert_eq!(
            canvas.find("10:05 h left").map(|run| run.color),
            Some(DARK.text)
        );
        for text in [
            "Full charge lasts",
            "15:00 h",
            "Health",
            "about 100%",
            "Full charges",
            "1.2",
            "21 Nov charge 50-90%",
            "1:20 h, 30% an hour",
        ] {
            assert!(canvas.shows(text), "{text}");
        }
    }

    #[test]
    fn the_page_is_green_while_charging_and_red_when_low() {
        use tornante_draw::canvas::Shape;
        use tornante_draw::theme::DARK;
        let watch = logged();
        let mut battery = Battery::default();
        battery.update(watch.log(), Some(50), None, true, Zone::utc(0));
        let canvas = page_canvas(&battery);
        assert_eq!(
            canvas.find("Charging").map(|run| run.color),
            Some(DARK.good)
        );
        assert_eq!(canvas.find("50").map(|run| run.color), Some(DARK.good));
        assert!(canvas.shapes.iter().any(|shape| matches!(
            shape,
            Shape::Split { colors: [color, _], .. } if *color == DARK.good
        )));
        drop(canvas);
        battery.update(watch.log(), Some(12), None, false, Zone::utc(0));
        let canvas = page_canvas(&battery);
        assert_eq!(canvas.find("12").map(|run| run.color), Some(DARK.bad));
        assert_eq!(
            canvas.find("Time left not known yet").map(|run| run.color),
            Some(DARK.sub)
        );
        assert!(canvas.shapes.iter().any(|shape| matches!(
            shape,
            Shape::Split { colors: [color, _], .. } if *color == DARK.bad
        )));
    }

    #[test]
    fn an_unknown_charge_leaves_the_graphic_empty_and_says_time_is_not_known() {
        use tornante_draw::canvas::Shape;
        use tornante_draw::theme::DARK;
        let watch = Watch::new();
        let mut battery = Battery::default();
        battery.update(watch.log(), None, None, false, Zone::utc(0));
        let canvas = page_canvas(&battery);
        assert_eq!(canvas.find("--").map(|run| run.color), Some(DARK.sub));
        assert_eq!(
            canvas.find("Time left not known yet").map(|run| run.color),
            Some(DARK.sub)
        );
        for text in [
            "Full charge lasts",
            "--",
            "Health",
            "after 3 rides",
            "Full charges",
            "0.0",
        ] {
            assert!(canvas.shows(text), "{text}");
        }
        assert!(!canvas.shapes.iter().any(|shape| match shape {
            Shape::Bar { color, .. } => {
                *color == DARK.good || *color == DARK.warn || *color == DARK.bad
            }
            Shape::Split { colors, .. } => {
                colors
                    .iter()
                    .any(|color| *color == DARK.good || *color == DARK.warn || *color == DARK.bad)
            }
            _ => false,
        }));
    }

    #[test]
    fn every_panel_shows_the_battery_page_whole() {
        crate::screens::check::enable(true);
        let watch = logged();
        let mut discharging = Battery::default();
        discharging.update(watch.log(), Some(84), Some(605), false, Zone::utc(0));
        let mut charging = Battery::default();
        charging.update(watch.log(), Some(50), None, true, Zone::utc(0));
        let mut low = Battery::default();
        low.update(watch.log(), Some(12), None, false, Zone::utc(0));
        let mut unknown = Battery::default();
        unknown.update(Watch::new().log(), None, None, false, Zone::utc(0));
        let cases = [
            (
                discharging,
                &[
                    "Battery",
                    "84",
                    "%",
                    "10:05 h left",
                    "Full charge lasts",
                    "15:00 h",
                    "Health",
                    "about 100%",
                    "Full charges",
                    "1.2",
                    "21 Nov charge 50-90%",
                    "1:20 h, 30% an hour",
                ][..],
            ),
            (charging, &["Battery", "50", "%", "Charging"][..]),
            (low, &["Battery", "12", "%", "Time left not known yet"][..]),
            (
                unknown,
                &[
                    "Battery",
                    "--",
                    "Time left not known yet",
                    "Full charge lasts",
                    "Health",
                    "after 3 rides",
                    "Full charges",
                    "0.0",
                ][..],
            ),
        ];
        for device in tornante_draw::panels::ALL {
            for (battery, want) in &cases {
                let mut view = {
                    use crate::screens::workout::{Page, View};
                    let mut view = View::new(Page::Battery, 0, None);
                    view.device = device;
                    view.show_battery(battery);
                    view.compose_main();
                    view
                };
                view.prepare();
                let panel = device.scaled.screen();
                let margin = device
                    .scaled
                    .unit(tornante_draw::theme::LAYOUT.space.gap as usize);
                let radius = device
                    .scaled
                    .unit(tornante_draw::theme::LAYOUT.radius.card as usize);
                let canvas = view.canvas();
                let card = canvas
                    .shapes
                    .iter()
                    .find_map(|shape| match *shape {
                        tornante_draw::canvas::Shape::Panel {
                            rect,
                            radius: r,
                            color,
                        } if r == radius && color == tornante_draw::theme::DARK.raised => {
                            Some(rect)
                        }
                        _ => None,
                    })
                    .expect("the card");
                assert_eq!(card.left, margin);
                assert_eq!(panel.right - card.right, margin);
                canvas.assert_laid_out_at(&device.scaled, panel, want, "battery page");
            }
        }
    }
}
