//! What tiles read: a frame's view, each number in its base unit, and the
//! gliding graphics alone for asking where a glide lands.
use super::ride::{ClimbRoad, GAUGE_WIDTH, Mark, Training, gauges};
use super::workout::{Graphics, View};
use crate::compose::data::{Count, Data, Effort, Metric, OnGauge, PageData, Shares, Vehicle};
use core::fmt::Write;
use tornante_domain::ride::shift_coach::Advice;
use tornante_domain::ride::zones::TrainingProfile;

impl Data for View<'_> {
    fn units(&self) -> crate::app::Units {
        self.units
    }

    fn metric(&self, metric: Metric) -> Option<i32> {
        let totals = self.totals;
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
                tornante_domain::ride::sun::sunset_in(self.local_minute, self.trip.sun)
                    .map(i32::from)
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
            Metric::LastLight => self.trip.sun.last_light().map(i32::from),
            Metric::LastLightIn => {
                tornante_domain::ride::sun::last_light_in(self.local_minute, self.trip.sun)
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
            Metric::Battery => sample.battery_percent.map(i32::from),
            Metric::Radar => self.radar_range_m.map(i32::from),
            Metric::Temperature => self.temperature_centi_c.map(|centi| {
                let centi = i32::from(centi);
                (centi + if centi >= 0 { 50 } else { -50 }) / 100
            }),
            Metric::MaxPower => totals.max_power().map(i32::from),
            Metric::MaxHeart => totals.max_heart_bpm().map(i32::from),
            Metric::AvgCadence => totals.avg_cadence_rpm().map(i32::from),
            Metric::Descent => Some(int(u64::from((totals.descent_dm() + 5) / 10))),
            Metric::AvgGrade => (totals.distance_mm() != 0).then(|| {
                ((u64::from(totals.ascent_dm()) * 1_000_000) / totals.distance_mm())
                    .min(i32::MAX as u64) as i32
            }),
            Metric::Vam => {
                let moving = totals.moving_ms();
                (moving != 0).then(|| {
                    ((u64::from(totals.ascent_dm()) * 3_600_000) / (moving * 10))
                        .min(i32::MAX as u64) as i32
                })
            }
            Metric::Wkg => totals
                .avg_power()
                .and_then(|watts| self.rider.watts_per_kg_tenths(u32::from(watts)))
                .map(|wkg| wkg as i32),
            Metric::Pace => sample.speed_mm_s.filter(|&mm_s| mm_s > 0).map(|mm_s| {
                let seconds = 1_000_000u64 / u64::from(mm_s);
                i32::try_from(seconds).unwrap_or(i32::MAX)
            }),
            Metric::MaxWkg => totals
                .max_power()
                .and_then(|watts| self.rider.watts_per_kg_tenths(u32::from(watts)))
                .map(|wkg| wkg as i32),
            Metric::DescentRate => {
                let moving = totals.moving_ms();
                (moving != 0).then(|| {
                    ((u64::from(totals.descent_dm()) * 3_600_000) / (moving * 10))
                        .min(i32::MAX as u64) as i32
                })
            }
            Metric::KcalPerHour => {
                let moving = totals.moving_ms();
                (moving != 0)
                    .then(|| totals.kcal_for(self.rider))
                    .flatten()
                    .map(|kcal| {
                        ((u64::from(kcal) * 3_600_000) / moving).min(i32::MAX as u64) as i32
                    })
            }
            Metric::AvgPace => (totals.distance_mm() != 0).then(|| {
                ((totals.moving_ms() * 1_000_000) / totals.distance_mm()).min(i32::MAX as u64)
                    as i32
            }),
            Metric::MovingPercent => (self.active_secs != 0)
                .then(|| ((totals.moving_ms() * 100) / (self.active_secs * 1000)).min(100) as i32),
            Metric::AscentPerKm => (totals.distance_mm() != 0).then(|| {
                ((u64::from(totals.ascent_dm()) * 100_000) / totals.distance_mm())
                    .min(i32::MAX as u64) as i32
            }),
            Metric::DescentPerKm => (totals.distance_mm() != 0).then(|| {
                ((u64::from(totals.descent_dm()) * 100_000) / totals.distance_mm())
                    .min(i32::MAX as u64) as i32
            }),
            Metric::KcalPerKm => (totals.distance_mm() != 0)
                .then(|| totals.kcal_for(self.rider))
                .flatten()
                .map(|kcal| {
                    ((u64::from(kcal) * 1_000_000) / totals.distance_mm()).min(i32::MAX as u64)
                        as i32
                }),
            Metric::WorkPerHour => {
                let moving = totals.moving_ms();
                (moving != 0)
                    .then(|| totals.work_kj())
                    .flatten()
                    .map(|kj| ((u64::from(kj) * 3_600_000) / moving).min(i32::MAX as u64) as i32)
            }
            Metric::NpWkg => totals
                .normalized_power()
                .and_then(|watts| self.rider.watts_per_kg_tenths(u32::from(watts)))
                .map(|wkg| wkg as i32),
            Metric::StressPerHour => {
                let moving = totals.moving_ms();
                (moving != 0)
                    .then(|| totals.stress_score(self.profile.ftp_watts))
                    .flatten()
                    .map(|score| {
                        ((u64::from(score) * 3_600_000) / moving).min(i32::MAX as u64) as i32
                    })
            }
            Metric::WorkPerKm => (totals.distance_mm() != 0)
                .then(|| totals.work_kj())
                .flatten()
                .map(|kj| ((u64::from(kj) * 1_000_000) / totals.distance_mm()) as i32),
            Metric::StressPerKm => (totals.distance_mm() != 0)
                .then(|| totals.stress_score(self.profile.ftp_watts))
                .flatten()
                .map(|score| ((u64::from(score) * 1_000_000) / totals.distance_mm()) as i32),
            Metric::KcalPerMin => {
                let moving = totals.moving_ms();
                (moving != 0)
                    .then(|| totals.kcal_for(self.rider))
                    .flatten()
                    .map(|kcal| ((u64::from(kcal) * 60_000) / moving) as i32)
            }
            Metric::WorkPerMin => {
                let moving = totals.moving_ms();
                (moving != 0)
                    .then(|| totals.work_kj())
                    .flatten()
                    .map(|kj| ((u64::from(kj) * 60_000) / moving) as i32)
            }
            Metric::AvgHeartPercent => totals
                .avg_heart_bpm()
                .map(|bpm| (u32::from(bpm) * 100 / u32::from(self.profile.lthr_bpm)) as i32),
            Metric::MaxHeartPercent => totals
                .max_heart_bpm()
                .map(|bpm| (u32::from(bpm) * 100 / u32::from(self.profile.lthr_bpm)) as i32),
            Metric::AvgPowerFtpPercent => totals
                .avg_power()
                .map(|watts| (u32::from(watts) * 100 / u32::from(self.profile.ftp_watts)) as i32),
            Metric::WorkPerKg => totals
                .work_kj()
                .zip(self.rider.weight_kg())
                .map(|(kj, kg)| (kj / u32::from(kg)) as i32),
            Metric::PausedPercent => (self.active_secs != 0)
                .then(|| (u64::from(self.paused_secs) * 100 / self.active_secs).min(100) as i32),
            Metric::PowerPerHeart => totals
                .avg_power()
                .zip(totals.avg_heart_bpm())
                .map(|(watts, bpm)| (u32::from(watts) * 100 / u32::from(bpm)) as i32),
            Metric::KcalPerKg => totals
                .kcal_for(self.rider)
                .zip(self.rider.weight_kg())
                .map(|(kcal, kg)| (kcal / u32::from(kg)) as i32),
            Metric::DistancePerKcal => totals
                .kcal_for(self.rider)
                .filter(|&kcal| kcal != 0)
                .map(|kcal| (totals.distance_mm() / (u64::from(kcal) * 1000)) as i32),
            Metric::MaxPowerFtpPercent => totals
                .max_power()
                .map(|watts| (u32::from(watts) * 100 / u32::from(self.profile.ftp_watts)) as i32),
            Metric::StressPerKg => totals
                .stress_score(self.profile.ftp_watts)
                .zip(self.rider.weight_kg())
                .map(|(score, kg)| (score / u32::from(kg)) as i32),
            Metric::PowerZone => self.zone(Effort::Power).map(i32::from),
            Metric::Lean => self.handled.now.lean_deg.map(|deg| i32::from(deg).abs()),
            Metric::MaxLean => Some(i32::from(self.handled.max_lean_deg)),
            Metric::Acceleration => self.handled.now.accel_cg.map(i32::from),
            Metric::MaxBraking => Some(i32::from(self.handled.max_brake_cg)),
            Metric::Roughness => self.handled.roughness_cg.map(i32::from),
            Metric::Potholes => Some(i32::from(self.handled.potholes)),
        }
    }

    fn temperature(&self) -> crate::app::Temperature {
        self.temperature
    }

    fn write_metric(
        &self,
        metric: Metric,
        value: Option<i32>,
        out: &mut tornante_draw::text::Text<12>,
    ) {
        if metric == Metric::Temperature {
            let _ = match value {
                Some(celsius) => {
                    let shown = match self.temperature {
                        crate::app::Temperature::Celsius => celsius,
                        crate::app::Temperature::Fahrenheit => celsius * 9 / 5 + 32,
                    };
                    write!(out, "{shown}")
                }
                None => out.push_str("--"),
            };
        } else {
            metric.write_units(value, out, self.units());
        }
    }

    fn unit_metric(&self, metric: Metric) -> &'static str {
        if metric == Metric::Temperature {
            match self.temperature {
                crate::app::Temperature::Celsius => "°C",
                crate::app::Temperature::Fahrenheit => "°F",
            }
        } else {
            metric.unit_units(self.units())
        }
    }

    fn caption_metric(&self, metric: Metric) -> &'static str {
        if metric == Metric::Temperature {
            "TEMP"
        } else {
            metric.caption_units(self.units())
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
        self.lap_place().map(|place| place.zone)
    }

    fn lap_place(&self) -> Option<OnGauge> {
        let watts = self.lap_sheet()?.now.watts?;
        Some(place(&self.profile, Effort::Power, watts))
    }

    fn place(&self, effort: Effort) -> Option<OnGauge> {
        let value = match effort {
            Effort::Power => self.power_3s,
            Effort::Heart => self.sample.heart_bpm,
        }?;
        Some(place(&self.profile, effort, value))
    }

    fn blends(&self) -> bool {
        self.blends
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
        self.training
    }

    fn recording(&self) -> bool {
        self.state == tornante_domain::ride::log::Status::Recording
    }

    fn theme(&self) -> &'static tornante_draw::theme::Theme {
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
        use tornante_domain::workout::model::Metric as Asked;
        let training = self.training.filter(|training| !training.done)?;
        let band = training.now.band?;
        let asked = match band.metric {
            Asked::Power => Effort::Power,
            Asked::Heart => Effort::Heart,
            Asked::Cadence => return None,
        };
        (asked == effort)
            .then(|| [band.low, band.high].map(|value| place(&self.profile, effort, value)))
    }
}

/// Where `value` watts or beats a minute sits in the rider's zones.
fn place(profile: &TrainingProfile, effort: Effort, value: u16) -> OnGauge {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::workout::{Page, View};

    #[test]
    fn battery_and_radar_metrics_read_the_live_view_values() {
        let mut view = View::new(Page::Ride, 0, None);
        view.sample.battery_percent = Some(64);
        view.radar_range_m = Some(42);
        assert_eq!(view.metric(Metric::Battery), Some(64));
        assert_eq!(view.metric(Metric::Radar), Some(42));
    }
}
