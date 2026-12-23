//! What tiles read: a frame's view, each number in its base unit, and the
//! gliding graphics alone for asking where a glide lands.
use super::ride::{ClimbRoad, GAUGE_WIDTH, Mark, Training, gauges};
use super::workout::{Graphics, View};
use crate::compose::data::{Count, Data, Effort, Metric, OnGauge, PageData, Shares, Vehicle};
use vana_domain::ride::shift_coach::Advice;
use vana_domain::ride::zones::TrainingProfile;

impl Data for View<'_> {
    fn metric(&self, metric: Metric) -> Option<i32> {
        let totals = &self.totals;
        let sample = &self.sample;
        let int = |value: u64| i32::try_from(value).unwrap_or(i32::MAX);
        match metric {
            Metric::Cadence => sample
                .cadence_tenths
                .map(|tenths| i32::from((tenths + 5) / 10)),
            Metric::Distance => Some(int(totals.distance_mm() / 1000)),
            Metric::NormalizedPower => totals.normalized_power().map(i32::from),
            Metric::AvgPower => totals.avg_power().map(i32::from),
            Metric::AvgHeart => totals.avg_heart_bpm().map(i32::from),
            Metric::AvgSpeed => totals.avg_speed_mm_s().map(|mm_s| int(u64::from(mm_s))),
            Metric::Kcal => totals.kcal_for(self.rider).map(|kcal| int(u64::from(kcal))),
            Metric::Work => totals.work_kj().map(|kj| int(u64::from(kj))),
            Metric::Ascent => Some(int(u64::from((totals.ascent_dm() + 5) / 10))),
            Metric::Speed => sample.speed_mm_s.map(|mm_s| int(u64::from(mm_s))),
            Metric::Power => self.power_3s.map(i32::from),
            Metric::Heart => sample.heart_bpm.map(i32::from),
            Metric::Elapsed => Some(int(self.active_secs)),
            Metric::Grade => sample.gradient_tenths.map(i32::from),
            Metric::Moving => Some(int(totals.moving_ms() / 1000)),
            Metric::MaxSpeed => totals.max_speed_mm_s().map(|mm_s| int(u64::from(mm_s))),
            Metric::Intensity => totals
                .intensity_hundredths(self.profile.ftp_watts)
                .map(i32::from),
            Metric::Stress => totals
                .stress_score(self.profile.ftp_watts)
                .map(|score| int(u64::from(score))),
            Metric::Paused => Some(int(u64::from(self.paused_secs))),
            Metric::Altitude => totals
                .altitude_dm()
                .map(|dm| (dm + self.trip.altitude_shift_dm + 5).div_euclid(10)),
            Metric::ClimbDistance | Metric::ClimbGain | Metric::ToTop | Metric::UpToGo => {
                super::ride::climb::reading(self, metric)
            }
            Metric::FrontGear => self.shifting.and_then(|s| s.front).map(i32::from),
            Metric::RearGear => self.shifting.and_then(|s| s.rear).map(i32::from),
            Metric::ShiftBattery => self.shifting.and_then(|s| s.battery_percent).map(i32::from),
            Metric::Sunrise => self.trip.sun.sunrise().map(i32::from),
            Metric::Sunset => self.trip.sun.sunset().map(i32::from),
            Metric::SunsetIn => {
                vana_domain::ride::sun::sunset_in(self.local_minute, self.trip.sun).map(i32::from)
            }
            Metric::VirtualPower => self
                .sample
                .heart_bpm
                .and_then(|bpm| self.rider.virtual_power_watts(bpm))
                .map(i32::from),
            // The climb pages have it with their road; other pages take it plain.
            Metric::ClimbRate => super::ride::climb::reading(self, metric)
                .or(self.trip.climb_rate_m_h.map(i32::from)),
            Metric::VerticalSpeed => self.trip.vertical_m_h,
            Metric::Descent => Some(int(u64::from((totals.descent_dm() + 5) / 10))),
            Metric::LastLight => self.trip.sun.last_light().map(i32::from),
            Metric::LastLightIn => {
                vana_domain::ride::sun::last_light_in(self.local_minute, self.trip.sun)
                    .map(i32::from)
            }
            Metric::PacerTime => self.trip.gap.map(|gap| gap.seconds),
            Metric::PacerGap => self.trip.gap.map(|gap| gap.metres),
            Metric::Balance => self.trip.right_percent.map(i32::from),
            Metric::Smoothness => self.trip.smoothness_percent.map(i32::from),
            Metric::Effectiveness => self.trip.effectiveness_percent.map(i32::from),
            Metric::Headwind => self.trip.wind?.head.map(i32::from),
            Metric::Crosswind => self.trip.wind?.cross.map(i32::from),
            Metric::WindSpeed => self.trip.wind.map(|wind| i32::from(wind.speed)),
            Metric::WindGust => self.trip.wind.map(|wind| i32::from(wind.gust)),
            Metric::NextGrade
            | Metric::TopIn
            | Metric::ClimbLength
            | Metric::ClimbGrade
            | Metric::ClimbHeight => super::ride::climb::reading(self, metric),
            Metric::LapPower => self.lap_sheet()?.now.watts.map(i32::from),
            Metric::LapDelta => self.lap_sheet()?.delta(),
            Metric::LapTime => Some(int(u64::from(self.lap_sheet()?.now.secs))),
            Metric::LapDistance => Some(int(u64::from(self.lap_sheet()?.now.metres))),
            Metric::ToGo => View::map(self)?
                .left_m()
                .map(|metres| int(u64::from(metres))),
            Metric::Shift => self.shifting.and(Some(match self.shift_advice {
                None => 0,
                Some(Advice::Easier(steps)) => -i32::from(steps),
                Some(Advice::Harder(steps)) => i32::from(steps),
                Some(Advice::SmallRing) => -1,
                Some(Advice::BigRing) => 1,
            })),
            Metric::GearRatio => (self.gear_ratio != 0).then_some(i32::from(self.gear_ratio)),
        }
    }

    fn zone(&self, effort: Effort) -> Option<u8> {
        match effort {
            Effort::Power => self.power_3s.map(|watts| self.profile.power_zone(watts)),
            Effort::Heart => self
                .sample
                .heart_bpm
                .map(|bpm| self.profile.heart_zone(bpm)),
        }
    }

    fn sensors(&self) -> Option<&crate::screens::sensors::Menu> {
        self.sensor_pages()
    }

    fn done(&self) -> Option<&crate::screens::done::Done> {
        self.done()
    }

    fn history(&self) -> Option<&crate::screens::history::History> {
        self.history()
    }

    fn bikes(&self) -> Option<&crate::screens::bikes::Bikes> {
        self.bikes()
    }

    fn battery_page(&self) -> Option<&crate::screens::battery::Battery> {
        self.battery_page()
    }

    fn setup(&self) -> Option<&crate::screens::setup::Setup> {
        self.setup()
    }

    fn phone(&self) -> Option<crate::screens::phone::Shown> {
        self.phone()
    }
    fn road(&self) -> Option<ClimbRoad<'_>> {
        super::ride::climb::road(self)
    }

    fn laps(&self) -> Option<&super::ride::LapSheet> {
        self.lap_sheet()
    }

    fn vehicle(&self) -> Option<Vehicle> {
        self.radar_paired
            .then(|| super::ride::vehicle(&self.graphics.radar))
    }

    fn turning(&self) -> bool {
        super::sign::form(self.ride_page, self.nav).is_some()
    }

    fn lap_zone(&self) -> Option<u8> {
        let watts = self.lap_sheet()?.now.watts?;
        Some(self.profile.power_zone(watts))
    }

    fn climb_number(&self) -> Option<u16> {
        super::ride::climb::number(self)
    }

    fn climb_starts_in(&self) -> Option<u32> {
        super::ride::climb::starts_in(self)
    }

    fn powered(&self) -> bool {
        self.power_meter || self.power_3s.is_some() || self.totals.avg_power().is_some()
    }

    fn training(&self) -> Option<&Training> {
        self.training.as_ref()
    }

    fn recording(&self) -> bool {
        self.state == vana_domain::ride::log::Status::Recording
    }

    fn theme(&self) -> &'static vana_draw::theme::Theme {
        self.style.theme()
    }

    fn status(&self) -> crate::compose::data::Status {
        crate::compose::data::Status {
            gps: self.gps,
            battery: self.battery,
        }
    }

    fn clock(&self) -> &str {
        self.time.as_str()
    }

    fn page(&self) -> PageData<'_> {
        use super::workout::Page;
        match self.page {
            Page::Boot => PageData::Brand(self.reveal),
            Page::Home => self.home().map_or(PageData::None, PageData::Home),
            _ => PageData::None,
        }
    }

    fn count(&self, count: Count) -> Option<i32> {
        match count {
            Count::Unsaved => Some(i32::from(self.unsaved)),
            Count::Goes => self.format.goes().map(i32::from),
            Count::Seconds
            | Count::Farewell
            | Count::Charge
            | Count::ChargeFill
            | Count::Charging => None,
        }
    }

    fn map(&self) -> Option<&super::ride::MapFrame> {
        View::map(self)
    }

    fn zone_time(&self, effort: Effort) -> Option<Shares> {
        let time = self.zone_time;
        match effort {
            Effort::Power => shares(&time.power_ms),
            Effort::Heart => shares(&time.heart_ms),
        }
    }

    fn auto_paused(&self) -> bool {
        self.auto_paused
    }

    fn gauge(&self, effort: Effort) -> Option<OnGauge> {
        let [power, heart] = self.marks.gauges();
        on_gauge(match effort {
            Effort::Power => power,
            Effort::Heart => heart,
        })
    }

    fn target(&self, effort: Effort) -> Option<[OnGauge; 2]> {
        use vana_domain::workout::model::Metric as Asked;
        let training = self.training.as_ref().filter(|training| !training.done)?;
        let band = training.now.band?;
        let asked = match band.metric {
            Asked::Power => Effort::Power,
            Asked::Heart => Effort::Heart,
            Asked::Cadence => return None,
        };
        (asked == effort).then(|| {
            [band.low, band.high].map(|value| {
                let profile = &self.profile;
                let (zone, (low, high)) = match effort {
                    Effort::Power => {
                        let zone = profile.power_zone(value);
                        (zone, profile.power_range(zone))
                    }
                    Effort::Heart => {
                        let zone = profile.heart_zone(value);
                        (zone, profile.heart_range(zone))
                    }
                };
                OnGauge {
                    zone,
                    within: u32::from(value).clamp(low, high) - low,
                    range: high - low,
                }
            })
        })
    }
}

fn shares<const N: usize>(time: &[u64; N]) -> Option<Shares> {
    let total: u64 = time.iter().sum();
    if total == 0 {
        return None;
    }
    let mut ends = [Shares::WHOLE; 7];
    let mut so_far = 0;
    for (end, ms) in ends.iter_mut().zip(time) {
        so_far += ms;
        *end = (so_far * u64::from(Shares::WHOLE) / total) as u16;
    }
    Some(Shares(ends))
}

fn on_gauge(mark: Option<Mark>) -> Option<OnGauge> {
    mark.map(|mark| OnGauge {
        zone: mark.zone,
        within: u32::from(mark.fill),
        range: GAUGE_WIDTH as u32,
    })
}

/// The gliding graphics alone: where a glide lands, without a frame's view.
pub struct Gliding<'a> {
    pub graphics: &'a Graphics,
    pub profile: &'a TrainingProfile,
}

impl Data for Gliding<'_> {
    fn metric(&self, _: Metric) -> Option<i32> {
        None
    }

    fn zone(&self, _: Effort) -> Option<u8> {
        None
    }

    fn gauge(&self, effort: Effort) -> Option<OnGauge> {
        let [power, heart] = gauges(self.graphics, self.profile);
        on_gauge(match effort {
            Effort::Power => power,
            Effort::Heart => heart,
        })
    }
}
