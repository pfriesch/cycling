//! The analysis the phone shows for its rides: the history list, calendar
//! and range totals, the fitness/fatigue chart, and one ride's detail.

use crate::device::Civil;
use crate::fit::{self, Fit, Metrics, Rider};
use crate::shapes::{ActivityDetail, Calendar, Chart, Curve, Day, HistoryRide, Pmc, RoutePoint, Stats, Zone};

fn finite(v: f64) -> bool {
    v.is_finite()
}

fn number(v: f64, digits: usize) -> String {
    if !finite(v) {
        return "–".into();
    }
    format!("{:.*}", digits, v)
}

fn whole(v: f64) -> String {
    if !finite(v) {
        "–".into()
    } else {
        format!("{}", v.round() as i64)
    }
}

pub fn duration(secs: f64) -> String {
    if !finite(secs) || secs < 0.0 {
        return "–".into();
    }
    let total = secs.round() as u64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn distance(km: f64) -> String {
    if !finite(km) {
        "–".into()
    } else {
        format!("{km:.1} km")
    }
}

fn ride_name_number(name: &str) -> Option<u64> {
    name.strip_prefix("ride")?.split('-').next()?.parse().ok()
}

/// The start a ride file names when its records have no usable timestamp.
pub fn start_of(fit: &Fit, name: &str) -> Option<i64> {
    fit.start.or_else(|| {
        let tail = name.rsplit('-').next()?;
        if tail.len() >= 9 && tail.bytes().all(|b| b.is_ascii_digit()) {
            tail.parse::<i64>().ok()
        } else {
            None
        }
    })
}

fn local_civil(start: i64, tz_min: i64) -> Civil {
    Civil::of(start + tz_min * 60)
}

fn iso_date(c: &Civil) -> String {
    format!("{:04}-{:02}-{:02}", c.year, c.month, c.day)
}

pub fn short_date(c: &Civil) -> String {
    format!("{} {} {}", c.weekday(), c.day, c.month_name())
}

fn long_date(c: &Civil) -> String {
    format!("{} {} {} {}", c.weekday(), c.day, c.month_name(), c.year)
}

pub fn history_ride(id: String, name: String, fit: &Fit, rider: Rider, tz_min: i64) -> HistoryRide {
    let start = start_of(fit, &name);
    let m = fit::metrics(fit, rider);
    let local = start.map(|s| local_civil(s, tz_min));
    let number = ride_name_number(&name);
    HistoryRide {
        id,
        name: match number {
            Some(n) => format!("Ride {n}"),
            None => name,
        },
        date: local.as_ref().map_or("No date".into(), short_date),
        time: local.as_ref().map_or(String::new(), Civil::clock),
        day: local.as_ref().map_or(String::new(), iso_date),
        start: start.unwrap_or(0) as f64,
        duration: duration(m.duration_s),
        duration_s: m.duration_s,
        distance: distance(m.distance_km),
        distance_km: m.distance_km,
        ascent: m.ascent_m.round(),
        calories: m.calories.unwrap_or(0.0).round(),
        tss: if m.tss.is_finite() { m.tss } else { 0.0 },
        np: if m.np.is_finite() { m.np } else { 0.0 },
        has_power: m.has_power,
        has_ftp: rider.ftp > 0.0 && m.tss.is_finite(),
        dated: start.is_some(),
    }
}

pub fn history(mut rides: Vec<HistoryRide>) -> crate::shapes::History {
    rides.sort_by(|a, b| b.start.total_cmp(&a.start));
    let empty = rides.is_empty();
    crate::shapes::History { rides, empty }
}

pub fn stats(label: &str, rides: &[HistoryRide], now_ms: f64, tz_min: i64) -> Stats {
    let today = finite(now_ms) && now_ms > 0.0;
    let now_day = if today {
        (now_ms / 1000.0 + tz_min as f64 * 60.0).floor() as i64
    } else {
        0
    };
    let days = match label {
        "7d" => 7,
        "4w" => 28,
        "12w" => 84,
        "1y" => 365,
        _ => 0,
    };
    let cutoff = now_day - days * 86_400;
    let in_range: Vec<&HistoryRide> = rides
        .iter()
        .filter(|r| {
            label == "all"
                || (r.dated
                    && r.start as i64 >= cutoff
                    && (now_day == 0 || r.start as i64 <= now_day + 86_400))
        })
        .collect();
    let mut seconds = 0.0;
    let mut km = 0.0;
    let mut ascent = 0.0;
    let mut calories = 0.0;
    let mut tss = 0.0;
    let mut tss_rides = 0;
    let mut day_keys = std::collections::BTreeSet::new();
    for r in &in_range {
        seconds += r.duration_s;
        km += r.distance_km;
        ascent += r.ascent;
        calories += r.calories;
        if r.has_ftp {
            tss += r.tss;
            tss_rides += 1;
        }
        if !r.day.is_empty() {
            day_keys.insert(r.day.clone());
        }
    }
    let count = in_range.len();
    Stats {
        label: label.into(),
        rides: count as f64,
        days: day_keys.len() as f64,
        time: duration(seconds),
        distance: distance(km),
        ascent: format!("{} m", ascent.round() as i64),
        calories: format!("{} kcal", calories.round() as i64),
        tss: if tss_rides > 0 {
            whole(tss)
        } else {
            "–".into()
        },
        avg_tss: if tss_rides > 0 {
            whole(tss / tss_rides as f64)
        } else {
            "–".into()
        },
        avg_distance: if count > 0 {
            distance(km / count as f64)
        } else {
            "–".into()
        },
        has_ftp: tss_rides > 0,
    }
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn month_name(month: i64) -> &'static str {
    [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ][(month - 1).clamp(0, 11) as usize]
}

pub fn calendar(offset: i64, rides: &[HistoryRide], now_ms: f64, tz_min: i64) -> Calendar {
    let now_local = if finite(now_ms) && now_ms > 0.0 {
        (now_ms / 1000.0 + tz_min as f64 * 60.0).floor() as i64
    } else {
        0
    };
    let now = Civil::of(now_local);
    let total = now.year * 12 + (now.month as i64 - 1) + offset;
    let (year, month) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    let today_key = if now_ms > 0.0 {
        iso_date(&now)
    } else {
        String::new()
    };
    let first_day = days_from_civil(year, month, 1);
    let weekday = (first_day + 3).rem_euclid(7); // Monday = 0
    let count = days_in_month(year, month);
    let mut days = Vec::with_capacity(42);
    for i in 0..42i64 {
        let ordinal = i - weekday;
        if ordinal < 0 || ordinal >= count {
            days.push(Day {
                date: String::new(),
                label: String::new(),
                rides: 0.0,
                tss: 0.0,
                km: 0.0,
                today: false,
                blank: true,
            });
            continue;
        }
        let day = ordinal + 1;
        let key = format!("{year:04}-{month:02}-{day:02}");
        let mut rides_on = 0.0;
        let mut tss = 0.0;
        let mut km = 0.0;
        for r in rides.iter().filter(|r| r.day == key) {
            rides_on += 1.0;
            if r.has_ftp {
                tss += r.tss;
            }
            km += r.distance_km;
        }
        days.push(Day {
            date: key.clone(),
            label: format!("{day}"),
            rides: rides_on,
            tss,
            km,
            today: key == today_key,
            blank: false,
        });
    }
    Calendar {
        title: format!("{} {}", month_name(month), year),
        offset: offset as f64,
        can_next: offset < 0,
        days,
    }
}

fn chart(
    label: &str,
    unit: &str,
    ink: &str,
    xs: &[f64],
    ys: &[f64],
    start: &str,
    end: &str,
) -> Option<Chart> {
    let mut points: Vec<(f64, f64)> = Vec::new();
    for i in 0..xs.len().min(ys.len()) {
        if finite(xs[i]) && finite(ys[i]) {
            points.push((xs[i], ys[i]));
        }
    }
    if points.len() < 2 {
        return None;
    }
    let x0 = points.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let x1 = points.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    let lo = points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let hi = points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    let span_x = if x1 > x0 { x1 - x0 } else { 1.0 };
    let span_y = if hi > lo { hi - lo } else { 1.0 };
    let mut sum = 0.0;
    for p in &points {
        sum += p.1;
    }
    let avg = sum / points.len() as f64;
    // One column per few pixels: mean the values that land in each column.
    const COLUMNS: usize = 120;
    let mut columns: Vec<Option<f64>> = vec![None; COLUMNS];
    let mut totals = vec![0.0; COLUMNS];
    let mut counts = vec![0usize; COLUMNS];
    for (x, y) in &points {
        let col = (((x - x0) / span_x) * (COLUMNS - 1) as f64).round() as usize;
        let col = col.min(COLUMNS - 1);
        totals[col] += *y;
        counts[col] += 1;
    }
    for i in 0..COLUMNS {
        if counts[i] > 0 {
            columns[i] = Some(totals[i] / counts[i] as f64);
        }
    }
    let px = |i: usize| 2.0 + (i as f64 / (COLUMNS - 1) as f64) * 296.0;
    let py = |v: f64| 96.0 - ((v - lo) / span_y) * 88.0;
    let mut line = String::new();
    let mut area = String::new();
    let mut open = false;
    let mut first_x = 0.0;
    let mut last_x = 0.0;
    let mut last_y = 0.0;
    let close = |line: &mut String,
                 area: &mut String,
                 open: &mut bool,
                 first_x: f64,
                 last_x: f64,
                 last_y: f64| {
        if *open {
            area.push_str(&format!(" L{last_x:.1} 100 L{first_x:.1} 100 Z"));
            *open = false;
        }
        let _ = line;
        let _ = last_y;
    };
    for (i, value) in columns.iter().enumerate() {
        let Some(v) = value else {
            close(&mut line, &mut area, &mut open, first_x, last_x, last_y);
            continue;
        };
        let x = px(i);
        let y = py(*v);
        if !open {
            line.push_str(&format!("M{x:.1} {y:.1}"));
            area.push_str(&format!("M{x:.1} {y:.1}"));
            first_x = x;
            open = true;
        } else {
            line.push_str(&format!(" L{x:.1} {y:.1}"));
            area.push_str(&format!(" L{x:.1} {y:.1}"));
        }
        last_x = x;
        last_y = y;
    }
    close(&mut line, &mut area, &mut open, first_x, last_x, last_y);
    let peak = points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    Some(Chart {
        key: label.to_lowercase().replace(' ', "-"),
        label: label.into(),
        unit: unit.into(),
        ink: ink.into(),
        line,
        area,
        avg: if unit == "km/h" {
            format!("{avg:.1}")
        } else {
            whole(avg)
        },
        peak: if unit == "km/h" {
            format!("{peak:.1}")
        } else {
            whole(peak)
        },
        start: start.into(),
        end: end.into(),
    })
}

fn curves(curve: &[(u32, f64)], unit: &str) -> Vec<Curve> {
    let max = curve.iter().map(|(_, v)| *v).fold(0.0, f64::max);
    curve
        .iter()
        .map(|(span, value)| Curve {
            label: match span {
                1 => "1 s".into(),
                5 => "5 s".into(),
                10 => "10 s".into(),
                30 => "30 s".into(),
                60 => "1 min".into(),
                300 => "5 min".into(),
                600 => "10 min".into(),
                1200 => "20 min".into(),
                3600 => "1 h".into(),
                other => format!("{other} s"),
            },
            value: format!("{} {unit}", whole(*value)),
            share: if max > 0.0 { value / max * 100.0 } else { 0.0 },
        })
        .collect()
}

fn zones(seconds: &[f64], names: &[&str], inks: &[&str]) -> Vec<Zone> {
    let total: f64 = seconds.iter().sum();
    seconds
        .iter()
        .enumerate()
        .map(|(i, s)| Zone {
            label: names[i].into(),
            ink: inks[i].into(),
            time: duration(*s),
            share: if total > 0.0 { s / total * 100.0 } else { 0.0 },
        })
        .collect()
}

const POWER_NAMES: [&str; 7] = [
    "Z1 Recovery",
    "Z2 Endurance",
    "Z3 Tempo",
    "Z4 Threshold",
    "Z5 VO2 max",
    "Z6 Anaerobic",
    "Z7 Sprint",
];
const HEART_NAMES: [&str; 6] = [
    "Z1 Recovery",
    "Z2 Endurance",
    "Z3 Tempo",
    "Z4 Threshold",
    "Z5 VO2 max",
    "Z6 Anaerobic",
];
const ZONE_INKS: [&str; 7] = [
    "tornante.zone1",
    "tornante.accent",
    "tornante.green",
    "tornante.power",
    "tornante.amber",
    "tornante.red",
    "tornante.z7",
];

pub fn activity(id: &str, name: &str, fit: &Fit, rider: Rider, tz_min: i64) -> ActivityDetail {
    let start = start_of(fit, name);
    let local = start.map(|s| local_civil(s, tz_min));
    let m: Metrics = fit::metrics(fit, rider);
    let has_ftp = rider.ftp > 0.0 && m.tss.is_finite();
    let (route, map_latitude, map_longitude, map_zoom) = route_view(fit);
    let mut charts = Vec::new();
    let by_distance = fit.has(&fit.dist) && fit.last(&fit.dist) > 0.0;
    let xs: Vec<f64> = if by_distance {
        fit.dist.clone()
    } else {
        fit.t.clone()
    };
    let (start_label, end_label) = if by_distance {
        (
            "0.0 km".to_string(),
            format!("{:.1} km", fit.last(&fit.dist).max(0.0)),
        )
    } else {
        ("0:00".to_string(), duration(fit.last(&fit.t)))
    };
    let add = |charts: &mut Vec<Chart>, label: &str, unit: &str, ink: &str, ys: &[f64]| {
        if let Some(c) = chart(label, unit, ink, &xs, ys, &start_label, &end_label) {
            charts.push(c);
        }
    };
    add(&mut charts, "Speed", "km/h", "tornante.speed", &fit.speed);
    add(&mut charts, "Power", "W", "tornante.power", &fit.power);
    add(&mut charts, "Heart rate", "bpm", "tornante.heart", &fit.heart);
    add(&mut charts, "Cadence", "rpm", "tornante.green", &fit.cadence);
    add(&mut charts, "Left/right balance", "% left", "tornante.accent", &fit.balance);
    if fit.has(&fit.altitude) && fit.iter_finite(&fit.altitude) > 1 {
        add(&mut charts, "Altitude", "m", "tornante.amber", &fit.altitude);
    } else if fit.has(&fit.grade) {
        add(&mut charts, "Grade", "%", "tornante.amber", &fit.grade);
    } else {
        // Keep the two core charts even when the ride has only power.
    }
    ActivityDetail {
        id: id.into(),
        title: local.as_ref().map_or("Ride".into(), short_date),
        date: local.as_ref().map_or("No date".into(), long_date),
        time: local.as_ref().map_or(String::new(), Civil::clock),
        duration: duration(m.duration_s),
        distance: distance(m.distance_km),
        ascent: format!("{} m", m.ascent_m.round() as i64),
        calories: match m.calories {
            Some(c) => format!("{} kcal", c.round() as i64),
            None => "–".into(),
        },
        avg_power: if m.has_power {
            format!("{} W", whole(m.avg_power))
        } else {
            "–".into()
        },
        avg_heart: if m.has_heart {
            format!("{} bpm", whole(m.avg_heart))
        } else {
            "–".into()
        },
        np: if m.np.is_finite() {
            format!("{} W", whole(m.np))
        } else {
            "–".into()
        },
        tss: if has_ftp { whole(m.tss) } else { "–".into() },
        ifactor: if has_ftp {
            number(m.ifactor, 2)
        } else {
            "–".into()
        },
        vi: if has_ftp && m.vi.is_finite() {
            number(m.vi, 2)
        } else {
            "–".into()
        },
        wkg: if m.wkg.is_finite() && rider.weight > 0.0 {
            number(m.wkg, 1)
        } else {
            "–".into()
        },
        has_power: m.has_power,
        has_heart: m.has_heart,
        has_ftp,
        truncated: fit.truncated,
        charts,
        power_zones: if m.has_power {
            zones(&m.power_zones, &POWER_NAMES, &ZONE_INKS)
        } else {
            Vec::new()
        },
        heart_zones: if m.has_heart {
            zones(&m.heart_zones, &HEART_NAMES, &ZONE_INKS[..6])
        } else {
            Vec::new()
        },
        power_curve: if m.has_power {
            curves(&m.power_curve, "W")
        } else {
            Vec::new()
        },
        heart_curve: if m.has_heart {
            curves(&m.heart_curve, "bpm")
        } else {
            Vec::new()
        },
        route,
        map_latitude,
        map_longitude,
        map_zoom,
    }
}

/// The ride's GPS track, thinned for the map, and a camera that frames it.
fn route_view(fit: &Fit) -> (Vec<RoutePoint>, f64, f64, f64) {
    let mut points: Vec<(f64, f64)> = Vec::new();
    for index in 0..fit.lat.len().min(fit.lon.len()) {
        let (lat, lon) = (fit.lat[index], fit.lon[index]);
        if !lat.is_finite() || !lon.is_finite() || lat.abs() > 90.0 || lon.abs() > 180.0 {
            continue;
        }
        if lat == 0.0 && lon == 0.0 {
            continue;
        }
        if let Some(&(previous_lat, previous_lon)) = points.last() {
            if (previous_lat - lat).abs() < 1e-7 && (previous_lon - lon).abs() < 1e-7 {
                continue;
            }
        }
        points.push((lat, lon));
    }
    if points.len() < 2 {
        return (Vec::new(), 0.0, 0.0, 2.0);
    }
    let mut route: Vec<RoutePoint> = Vec::new();
    let stride = ((points.len() as f64) / 300.0).ceil().max(1.0) as usize;
    for point in points.iter().step_by(stride) {
        route.push(RoutePoint {
            latitude: point.0,
            longitude: point.1,
        });
    }
    if let Some(&(lat, lon)) = points.last() {
        if route.last().map_or(true, |last| last.latitude != lat || last.longitude != lon) {
            route.push(RoutePoint {
                latitude: lat,
                longitude: lon,
            });
        }
    }
    let (mut min_lat, mut max_lat, mut min_lon, mut max_lon) = (90.0_f64, -90.0_f64, 180.0_f64, -180.0_f64);
    for &(lat, lon) in &points {
        min_lat = min_lat.min(lat);
        max_lat = max_lat.max(lat);
        min_lon = min_lon.min(lon);
        max_lon = max_lon.max(lon);
    }
    let center_lat = (min_lat + max_lat) / 2.0;
    let center_lon = (min_lon + max_lon) / 2.0;
    let longitude_span = (max_lon - min_lon).max(0.0002);
    let latitude_span = ((max_lat - min_lat).max(0.0002)) / center_lat.to_radians().cos().abs().max(0.2);
    let zoom_x = (320.0 * 360.0 / (256.0 * longitude_span)).log2();
    let zoom_y = (220.0 * 360.0 / (256.0 * latitude_span)).log2();
    let zoom = zoom_x.min(zoom_y).clamp(2.0, 16.0);
    (route, center_lat, center_lon, zoom)
}

fn metric_path(values: &[f64], lo: f64, hi: f64) -> String {
    if values.is_empty() {
        return String::new();
    }
    let span = if hi > lo { hi - lo } else { 1.0 };
    let mut out = String::new();
    for (i, v) in values.iter().enumerate() {
        if !finite(*v) {
            continue;
        }
        let x = 2.0 + (i as f64 / (values.len().saturating_sub(1).max(1)) as f64) * 296.0;
        let y = 96.0 - ((*v - lo) / span) * 88.0;
        if out.is_empty() {
            out.push_str(&format!("M{x:.1} {y:.1}"));
        } else {
            out.push_str(&format!(" L{x:.1} {y:.1}"));
        }
    }
    out
}

pub fn pmc(rides: &[HistoryRide], now_ms: f64, tz_min: i64) -> Pmc {
    let now_local = if finite(now_ms) && now_ms > 0.0 {
        (now_ms / 1000.0 + tz_min as f64 * 60.0).floor() as i64
    } else {
        0
    };
    let today = now_local.div_euclid(86_400);
    let start_day = today - 90;
    let end_day = today + 21;
    let days = (end_day - start_day + 1) as usize;
    let mut daily = vec![0.0f64; days];
    let mut any = false;
    for r in rides {
        if !r.dated || !r.has_ftp {
            continue;
        }
        let day = (r.start as i64 + tz_min * 60).div_euclid(86_400);
        let idx = day - start_day;
        if (0..days as i64).contains(&idx) {
            daily[idx as usize] += r.tss;
            any = true;
        }
    }
    let has_data = any && rides.iter().any(|r| r.has_ftp);
    let mut ctl = vec![0.0; days];
    let mut atl = vec![0.0; days];
    let mut tsb = vec![0.0; days];
    let mut c = 0.0;
    let mut a = 0.0;
    for i in 0..days {
        c += (daily[i] - c) / 42.0;
        a += (daily[i] - a) / 7.0;
        ctl[i] = c;
        atl[i] = a;
        tsb[i] = c - a;
    }
    let lo = ctl
        .iter()
        .chain(&atl)
        .chain(&tsb)
        .copied()
        .fold(f64::INFINITY, f64::min)
        .min(0.0);
    let hi = ctl
        .iter()
        .chain(&atl)
        .chain(&tsb)
        .copied()
        .fold(f64::NEG_INFINITY, f64::max)
        .max(1.0);
    let today_idx = (today - start_day) as usize;
    let total_today = daily.get(today_idx).copied().unwrap_or(0.0);
    let label = |day: i64| {
        let c = Civil::of(day * 86_400 + tz_min * 60);
        format!("{} {}", c.day, c.month_name())
    };
    Pmc {
        has_data,
        note: if has_data {
            String::new()
        } else {
            "Set FTP in Profile and record a ride with power to see PMC.".into()
        },
        tss: if has_data {
            whole(total_today)
        } else {
            "–".into()
        },
        ctl: if has_data {
            whole(ctl[today_idx])
        } else {
            "–".into()
        },
        atl: if has_data {
            whole(atl[today_idx])
        } else {
            "–".into()
        },
        tsb: if has_data {
            whole(tsb[today_idx])
        } else {
            "–".into()
        },
        ctl_line: metric_path(&ctl, lo, hi),
        atl_line: metric_path(&atl, lo, hi),
        tsb_line: metric_path(&tsb, lo, hi),
        start_label: label(start_day),
        mid_label: label(start_day + 55),
        end_label: label(end_day),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ride(start: i64, tss: f64) -> HistoryRide {
        HistoryRide {
            id: "x".into(),
            name: "Ride 1".into(),
            date: "Tue 24 Nov".into(),
            time: "07:12".into(),
            day: "2026-11-24".into(),
            start: start as f64,
            duration: "10:00".into(),
            duration_s: 600.0,
            distance: "10.0 km".into(),
            distance_km: 10.0,
            ascent: 100.0,
            calories: 300.0,
            tss,
            np: 200.0,
            has_power: true,
            has_ftp: true,
            dated: true,
        }
    }

    #[test]
    fn stats_filter_by_range() {
        let now = 1_795_500_720_000.0;
        let rides = vec![
            ride(1_795_500_000, 50.0),
            ride(1_795_500_000 - 31 * 86_400, 100.0),
        ];
        let week = stats("7d", &rides, now, 60);
        assert_eq!(week.rides, 1.0);
        assert_eq!(week.tss, "50");
        let all = stats("all", &rides, now, 60);
        assert_eq!(all.rides, 2.0);
        assert_eq!(all.tss, "150");
    }

    #[test]
    fn calendar_has_a_month_grid() {
        let now = 1_795_500_720_000.0;
        let rides = vec![ride(1_795_500_000, 50.0)];
        let cal = calendar(0, &rides, now, 60);
        assert_eq!(cal.days.len(), 42);
        assert!(cal.days.iter().any(|d| d.today));
        assert!(cal.days.iter().any(|d| d.rides == 1.0));
        assert!(!cal.can_next);
        assert!(calendar(-1, &rides, now, 60).can_next);
    }

    #[test]
    fn pmc_shows_fitness_and_fatigue() {
        let now = 1_795_500_720_000.0;
        let rides = vec![ride(1_795_500_000, 100.0)];
        let pmc = pmc(&rides, now, 60);
        assert!(pmc.has_data);
        assert!(pmc.ctl_line.starts_with('M'));
    }

    #[test]
    fn route_view_drops_missing_positions_and_frames_the_track() {
        let fit = Fit {
            lat: vec![f64::NAN, 48.0, 48.01, 0.0],
            lon: vec![f64::NAN, 11.0, 11.01, 0.0],
            ..Fit::default()
        };
        let (route, lat, lon, zoom) = route_view(&fit);
        assert_eq!(route.len(), 2);
        assert_eq!(route[0].latitude, 48.0);
        assert_eq!(route[1].longitude, 11.01);
        assert!((lat - 48.005).abs() < 1e-9);
        assert!((lon - 11.005).abs() < 1e-9);
        assert!(zoom > 2.0 && zoom <= 16.0);
    }
}
