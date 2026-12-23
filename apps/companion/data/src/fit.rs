//! A small FIT reader for the rides the bike computer sends to the phone.
//!
//! It reads the record messages (position, speed, heart rate, cadence, power,
//! grade, altitude) and the session totals the firmware writes, then computes
//! the analysis numbers the rider sees: duration, distance, ascent, power
//! averages, normalized power, training stress and the series for the charts.
//! It is deliberately independent of the firmware crates: the phone reads a
//! file already on this iPhone.

/// Seconds from the Unix epoch to the FIT epoch, 1989-12-31T00:00:00Z.
const FIT_EPOCH_UNIX_S: i64 = 631_065_600;

#[derive(Clone, Copy, Debug, Default)]
pub struct RecordValues {
    pub stamp: f64,
    pub lat: f64,
    pub lon: f64,
    pub dist: f64,
    pub speed: f64,
    pub heart: f64,
    pub cadence: f64,
    pub power: f64,
    pub grade: f64,
    /// Left power contribution in percent, decoded from record field 30.
    pub balance: f64,
    pub altitude_low: f64,
    pub altitude_high: f64,
    /// Whole degrees Celsius, record field 13.
    pub temperature: f64,
    pub developed: Developed,
}

/// The developer fields Tornante's firmware writes in each record, matched by
/// name in the file's own field descriptions. NaN without a reading.
#[derive(Clone, Copy, Debug)]
pub struct Developed {
    pub light: f64,
    /// Tenths of a degree Celsius.
    pub temperature: f64,
    pub vehicles: f64,
    pub road: f64,
    pub pothole: f64,
}

impl Default for Developed {
    fn default() -> Self {
        Self { light: f64::NAN, temperature: f64::NAN, vehicles: f64::NAN, road: f64::NAN, pothole: f64::NAN }
    }
}

impl Developed {
    fn named(&mut self, name: &str) -> Option<&mut f64> {
        Some(match name {
            "light" => &mut self.light,
            "temperature" => &mut self.temperature,
            "vehicles" => &mut self.vehicles,
            "road" => &mut self.road,
            "pothole" => &mut self.pothole,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Fit {
    /// Seconds since the first record's timestamp, or record indices when the
    /// file has no trustworthy timestamps.
    pub t: Vec<f64>,
    pub lat: Vec<f64>,
    pub lon: Vec<f64>,
    /// Kilometres.
    pub dist: Vec<f64>,
    /// Kilometres per hour.
    pub speed: Vec<f64>,
    pub heart: Vec<f64>,
    pub cadence: Vec<f64>,
    pub power: Vec<f64>,
    /// Left/right power balance as the left percentage.
    pub balance: Vec<f64>,
    pub grade: Vec<f64>,
    /// Metres above sea level.
    pub altitude: Vec<f64>,
    /// Ambient light in the bike computer's own unit; larger is brighter.
    pub light: Vec<f64>,
    /// Degrees Celsius inside the bike computer's case.
    pub temperature: Vec<f64>,
    /// Vehicles the radar tracked.
    pub vehicles: Vec<f64>,
    /// Road surface: 0 smooth, 1 rough, 2 cobbles, 3 gravel.
    pub road: Vec<f64>,
    /// A pothole's jolt in quarters of g, only where one was hit.
    pub pothole: Vec<f64>,
    pub session_timer_s: Option<f64>,
    pub session_distance_km: Option<f64>,
    pub session_ascent_m: Option<f64>,
    pub session_calories: Option<f64>,
    pub start: Option<i64>,
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rider {
    pub ftp: f64,
    pub lthr: f64,
    pub max_hr: f64,
    pub weight: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metrics {
    pub duration_s: f64,
    pub distance_km: f64,
    pub ascent_m: f64,
    pub calories: Option<f64>,
    pub has_power: bool,
    pub has_heart: bool,
    pub avg_power: f64,
    pub avg_heart: f64,
    pub np: f64,
    pub tss: f64,
    pub ifactor: f64,
    pub vi: f64,
    pub wkg: f64,
    pub power_zones: [f64; 7],
    pub heart_zones: [f64; 6],
    pub power_curve: Vec<(u32, f64)>,
    pub heart_curve: Vec<(u32, f64)>,
}

impl Fit {
    pub fn parse(bytes: &[u8]) -> Result<Fit, String> {
        if bytes.len() < 12 {
            return Err("this is not a FIT file".into());
        }
        let header_size = bytes[0] as usize;
        if header_size < 12 || header_size > bytes.len() {
            return Err("the FIT header is not readable".into());
        }
        let data_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        let end = (header_size + data_size).min(bytes.len());
        if &bytes[8..12] != b".FIT" {
            return Err("this is not a FIT file".into());
        }

        let mut fit = Fit::default();
        let mut defs: Vec<Option<Definition>> = (0..16).map(|_| None).collect();
        let mut described = Vec::new();
        let mut session = [f64::NAN; 64];
        let mut raw: Vec<RecordValues> = Vec::new();
        let mut stamp = f64::NAN;
        let mut pos = header_size;
        let mut truncated = false;

        while pos < end {
            let header = bytes[pos];
            pos += 1;
            let def = if header & 0x80 != 0 {
                let local = ((header >> 5) & 3) as usize;
                let offset = header & 31;
                let Some(def) = defs[local].clone() else {
                    break;
                };
                if stamp.is_finite() {
                    stamp += (offset as f64 - (stamp % 32.0) + 32.0) % 32.0;
                }
                if pos + def.size > end {
                    truncated = true;
                    break;
                }
                let start = pos;
                pos += def.size;
                read_values(
                    bytes,
                    &def,
                    start,
                    &mut described,
                    &mut raw,
                    &mut session,
                    &mut stamp,
                    Some(offset as f64),
                );
                continue;
            } else if header & 0x40 != 0 {
                if pos + 5 > end {
                    truncated = true;
                    break;
                }
                let little = bytes[pos + 1] == 0;
                let global = if little {
                    u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]])
                } else {
                    u16::from_be_bytes([bytes[pos + 2], bytes[pos + 3]])
                };
                let n = bytes[pos + 4] as usize;
                pos += 5;
                if pos + n * 3 > end {
                    truncated = true;
                    break;
                }
                let mut fields = Vec::with_capacity(n);
                let mut size = 0usize;
                for _ in 0..n {
                    let number = bytes[pos];
                    let len = bytes[pos + 1];
                    let base = bytes[pos + 2] & 31;
                    fields.push(Field {
                        number,
                        len,
                        base,
                        offset: size,
                    });
                    size += len as usize;
                    pos += 3;
                }
                let mut developed = Vec::new();
                if header & 0x20 != 0 {
                    if pos >= end {
                        truncated = true;
                        break;
                    }
                    let dn = bytes[pos] as usize;
                    pos += 1;
                    if pos + dn * 3 > end {
                        truncated = true;
                        break;
                    }
                    for i in 0..dn {
                        let len = bytes[pos + i * 3 + 1];
                        developed.push(DeveloperField {
                            number: bytes[pos + i * 3],
                            index: bytes[pos + i * 3 + 2],
                            len,
                            offset: size,
                        });
                        size += len as usize;
                    }
                    pos += dn * 3;
                }
                defs[(header & 15) as usize] = Some(Definition {
                    global,
                    fields,
                    developed,
                    size,
                    le: little,
                });
                continue;
            } else {
                defs[(header & 15) as usize].clone()
            };
            let Some(def) = def else { break };
            if pos + def.size > end {
                truncated = true;
                break;
            }
            let start = pos;
            pos += def.size;
            read_values(bytes, &def, start, &mut described, &mut raw, &mut session, &mut stamp, None);
        }

        fit.truncated = truncated;
        let base_stamp = raw.iter().map(|r| r.stamp).find(|s| s.is_finite());
        let mut any_timestamp = false;
        for (i, r) in raw.iter().enumerate() {
            let t = match (r.stamp, base_stamp) {
                (s, Some(base)) if s.is_finite() => {
                    any_timestamp = true;
                    s - base
                }
                _ => i as f64,
            };
            fit.t.push(t);
            fit.lat.push(r.lat * 180.0 / 2_147_483_648.0);
            fit.lon.push(r.lon * 180.0 / 2_147_483_648.0);
            fit.dist.push(r.dist / 100_000.0);
            fit.speed.push(r.speed * 3.6 / 1000.0);
            fit.heart.push(r.heart);
            fit.cadence.push(r.cadence);
            fit.power.push(r.power);
            fit.balance.push(r.balance);
            fit.grade.push(r.grade / 100.0);
            let alt = if r.altitude_high.is_finite() {
                r.altitude_high / 5.0 - 500.0
            } else {
                r.altitude_low / 5.0 - 500.0
            };
            fit.altitude.push(alt);
            let around = r.developed;
            fit.light.push(around.light);
            fit.temperature.push(if around.temperature.is_finite() {
                around.temperature / 10.0
            } else {
                r.temperature
            });
            fit.vehicles.push(around.vehicles);
            fit.road.push(around.road);
            fit.pothole.push(around.pothole);
        }
        if any_timestamp {
            if let Some(first) = raw
                .iter()
                .map(|r| r.stamp)
                .find(|s| s.is_finite() && *s > 268_435_456.0 && *s != 4_294_967_295.0)
            {
                fit.start = Some(first as i64 + FIT_EPOCH_UNIX_S);
            }
        }
        if session[8].is_finite() {
            fit.session_timer_s = Some(session[8] / 1000.0);
        }
        if session[9].is_finite() {
            fit.session_distance_km = Some(session[9] / 100_000.0);
        }
        if session[22].is_finite() {
            fit.session_ascent_m = Some(session[22]);
        }
        if session[11].is_finite() {
            fit.session_calories = Some(session[11]);
        }
        Ok(fit)
    }

    pub fn last(&self, values: &[f64]) -> f64 {
        values
            .iter()
            .rev()
            .copied()
            .find(|v| v.is_finite())
            .unwrap_or(f64::NAN)
    }

    pub fn has(&self, values: &[f64]) -> bool {
        values.iter().any(|v| v.is_finite())
    }

    pub fn iter_finite(&self, values: &[f64]) -> usize {
        values.iter().filter(|v| v.is_finite()).count()
    }
}

#[derive(Clone, Debug)]
struct Field {
    number: u8,
    len: u8,
    base: u8,
    offset: usize,
}

#[derive(Clone, Debug)]
struct Definition {
    global: u16,
    fields: Vec<Field>,
    developed: Vec<DeveloperField>,
    size: usize,
    le: bool,
}

#[derive(Clone, Debug)]
struct DeveloperField {
    number: u8,
    index: u8,
    len: u8,
    offset: usize,
}

/// What a `field_description` message says of one developer field.
#[derive(Debug)]
struct Description {
    index: u8,
    number: u8,
    base: u8,
    name: String,
}

fn read_values(
    bytes: &[u8],
    def: &Definition,
    start: usize,
    described: &mut Vec<Description>,
    raw: &mut Vec<RecordValues>,
    session: &mut [f64; 64],
    stamp: &mut f64,
    compressed: Option<f64>,
) {
    match def.global {
        20 => {
            let mut values = RecordValues {
                stamp: compressed.unwrap_or(f64::NAN),
                lat: f64::NAN,
                lon: f64::NAN,
                dist: f64::NAN,
                speed: f64::NAN,
                heart: f64::NAN,
                cadence: f64::NAN,
                power: f64::NAN,
                balance: f64::NAN,
                grade: f64::NAN,
                altitude_low: f64::NAN,
                altitude_high: f64::NAN,
                temperature: f64::NAN,
                developed: Developed::default(),
            };
            if compressed.is_some() {
                values.stamp = *stamp;
            }
            for field in &def.fields {
                let value = read_number(bytes, start + field.offset, field.len, field.base, def.le);
                match field.number {
                    253 => {
                        if value.is_finite() {
                            *stamp = value;
                            values.stamp = value;
                        }
                    }
                    0 => values.lat = value,
                    1 => values.lon = value,
                    5 => values.dist = value,
                    6 => values.speed = value,
                    3 => values.heart = value,
                    4 => values.cadence = value,
                    7 => values.power = value,
                    30 => {
                        let raw = value.round() as i64;
                        if (0..=255).contains(&raw) {
                            let percent = (raw & 0x7f) as f64;
                            values.balance = if raw & 0x80 != 0 { 100.0 - percent } else { percent };
                        }
                    }
                    9 => values.grade = value,
                    2 => values.altitude_low = value,
                    78 => values.altitude_high = value,
                    13 => values.temperature = value,
                    _ => {}
                }
            }
            for field in &def.developed {
                // A later description of the same field replaces the earlier.
                let description = described.iter().rev().find(|d| d.index == field.index && d.number == field.number);
                let Some(description) = description else { continue };
                if let Some(slot) = values.developed.named(&description.name) {
                    *slot = read_number(bytes, start + field.offset, field.len, description.base, def.le);
                }
            }
            raw.push(values);
        }
        206 => {
            let text = |number: u8| def.fields.iter().find(|f| f.number == number).and_then(|f| {
                let raw = bytes.get(start + f.offset..start + f.offset + f.len as usize)?;
                Some(String::from_utf8_lossy(raw.split(|b| *b == 0).next()?).into_owned())
            });
            let byte = |number: u8| def.fields.iter().find(|f| f.number == number).and_then(|f| bytes.get(start + f.offset).copied());
            if let (Some(index), Some(number), Some(base), Some(name)) = (byte(0), byte(1), byte(2), text(3)) {
                described.push(Description { index, number, base: base & 31, name });
            }
        }
        18 => {
            for field in &def.fields {
                let value = read_number(bytes, start + field.offset, field.len, field.base, def.le);
                if (field.number as usize) < session.len() {
                    session[field.number as usize] = value;
                }
            }
        }
        _ => {}
    }
}

fn read_number(bytes: &[u8], at: usize, len: u8, base: u8, le: bool) -> f64 {
    let end = match at.checked_add(len as usize) {
        Some(end) if end <= bytes.len() => end,
        _ => return f64::NAN,
    };
    let slice = &bytes[at..end];
    let signed = matches!(base, 1 | 3 | 5);
    let zero_invalid = matches!(base, 10..=12);
    let value = match len {
        1 => {
            if signed {
                let v = slice[0] as i8 as f64;
                if v == i8::MAX as f64 {
                    return f64::NAN;
                }
                v
            } else {
                let v = slice[0] as f64;
                if zero_invalid && v == 0.0 {
                    return f64::NAN;
                }
                if v == 255.0 {
                    return f64::NAN;
                }
                v
            }
        }
        2 => {
            if signed {
                let v = if le {
                    i16::from_le_bytes([slice[0], slice[1]])
                } else {
                    i16::from_be_bytes([slice[0], slice[1]])
                } as f64;
                if v == i16::MAX as f64 {
                    return f64::NAN;
                }
                v
            } else {
                let v = if le {
                    u16::from_le_bytes([slice[0], slice[1]])
                } else {
                    u16::from_be_bytes([slice[0], slice[1]])
                } as f64;
                if zero_invalid && v == 0.0 {
                    return f64::NAN;
                }
                if v == 65535.0 {
                    return f64::NAN;
                }
                v
            }
        }
        4 => {
            if signed {
                let v = if le {
                    i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])
                } else {
                    i32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]])
                } as f64;
                if v == i32::MAX as f64 {
                    return f64::NAN;
                }
                v
            } else {
                let v = if le {
                    u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])
                } else {
                    u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]])
                } as f64;
                if zero_invalid && v == 0.0 {
                    return f64::NAN;
                }
                if v == u32::MAX as f64 {
                    return f64::NAN;
                }
                v
            }
        }
        _ => return f64::NAN,
    };
    if value.is_finite() {
        value
    } else {
        f64::NAN
    }
}

/// A session's metrics with `rider`'s thresholds. A missing FTP or HR base
/// leaves the derived numbers empty rather than inventing zones.
pub fn metrics(fit: &Fit, rider: Rider) -> Metrics {
    let mut m = Metrics::default();
    let duration = fit
        .session_timer_s
        .or_else(|| fit.t.last().copied())
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(0.0);
    m.duration_s = duration;
    m.distance_km = fit
        .session_distance_km
        .unwrap_or_else(|| fit.last(&fit.dist));
    if !m.distance_km.is_finite() {
        m.distance_km = 0.0;
    }
    m.ascent_m = fit
        .session_ascent_m
        .filter(|v| v.is_finite())
        .unwrap_or_else(|| ascent(&fit.altitude));
    m.calories = fit.session_calories.filter(|v| v.is_finite());
    let avg_power = mean(&fit.power);
    let avg_heart = mean(&fit.heart);
    m.has_power = avg_power.is_finite();
    m.has_heart = avg_heart.is_finite();
    m.avg_power = avg_power;
    m.avg_heart = avg_heart;

    let grid = power_grid(fit);
    let np = normalized(&grid);
    m.np = np;
    if rider.ftp > 0.0 && np.is_finite() {
        let ifactor = np / rider.ftp;
        m.ifactor = ifactor;
        m.tss = duration * np * ifactor / (rider.ftp * 36.0);
        if avg_power > 0.0 {
            m.vi = np / avg_power;
        }
    }
    if rider.weight > 0.0 && avg_power.is_finite() {
        m.wkg = avg_power / rider.weight;
    }
    m.power_zones = power_zones(fit, rider.ftp);
    m.heart_zones = heart_zones(fit, rider);
    m.power_curve = curve(&grid, &[1, 5, 10, 30, 60, 300, 600, 1200, 3600]);
    m.heart_curve = curve(
        &grid_values(&fit.heart),
        &[1, 5, 10, 30, 60, 300, 600, 1200, 3600],
    );
    m
}

pub fn mean(values: &[f64]) -> f64 {
    let mut count = 0.0;
    let mut sum = 0.0;
    for v in values.iter().copied().filter(|v| v.is_finite()) {
        count += 1.0;
        sum += v;
    }
    if count == 0.0 {
        f64::NAN
    } else {
        sum / count
    }
}

fn power_grid(fit: &Fit) -> Vec<f32> {
    let n = fit.t.len();
    let mut total = 0usize;
    for i in 0..n {
        total += step_seconds(&fit.t, i);
    }
    let mut out = Vec::with_capacity(total);
    for i in 0..n {
        let power = if fit.power[i].is_finite() {
            fit.power[i] as f32
        } else {
            0.0
        };
        for _ in 0..step_seconds(&fit.t, i) {
            out.push(power);
        }
    }
    out
}

fn step_seconds(t: &[f64], i: usize) -> usize {
    let dt = if i + 1 < t.len() {
        (t[i + 1] - t[i]).round()
    } else {
        1.0
    };
    if (1.0..=10.0).contains(&dt) {
        dt as usize
    } else {
        1
    }
}

/// Raw samples laid on a one-second grid, invalid readings counted as zero
/// only where a second has no reading.
fn grid_values(values: &[f64]) -> Vec<f32> {
    let mut out = Vec::with_capacity(values.len());
    for v in values {
        out.push(if v.is_finite() { *v as f32 } else { 0.0 });
    }
    out
}

pub fn normalized(watts: &[f32]) -> f64 {
    if watts.len() < 30 {
        return f64::NAN;
    }
    let mut sum = 0.0f64;
    let mut run = 0.0f64;
    let mut count = 0.0f64;
    for i in 0..watts.len() {
        run += watts[i] as f64;
        if i >= 30 {
            run -= watts[i - 30] as f64;
        }
        if i >= 29 {
            let avg = run / 30.0;
            sum += avg.powf(4.0);
            count += 1.0;
        }
    }
    (sum / count).powf(0.25)
}

pub fn ascent(altitude: &[f64]) -> f64 {
    let mut up = 0.0;
    let mut reference = f64::NAN;
    for a in altitude.iter().copied().filter(|a| a.is_finite()) {
        if !reference.is_finite() {
            reference = a;
        }
        if a > reference + 2.0 {
            up += a - reference;
            reference = a;
        } else if a < reference - 2.0 {
            reference = a;
        }
    }
    up
}

const POWER_BOUNDS: [f64; 6] = [55.0, 75.0, 90.0, 105.0, 120.0, 150.0];
const HEART_BOUNDS: [f64; 5] = [60.0, 70.0, 80.0, 90.0, 95.0];

pub fn power_zones(fit: &Fit, ftp: f64) -> [f64; 7] {
    let mut out = [0.0; 7];
    if ftp <= 0.0 {
        return out;
    }
    for v in fit.power.iter().copied().filter(|v| v.is_finite()) {
        let mut z = 0;
        while z + 1 < POWER_BOUNDS.len() + 1 && z < 6 && v > (ftp * POWER_BOUNDS[z] / 100.0).round()
        {
            z += 1;
        }
        out[z.min(6)] += 1.0;
    }
    out
}

pub fn heart_zones(fit: &Fit, rider: Rider) -> [f64; 6] {
    let mut out = [0.0; 6];
    let base = if rider.max_hr > 0.0 {
        rider.max_hr
    } else if rider.lthr > 0.0 {
        rider.lthr
    } else {
        0.0
    };
    if base <= 0.0 {
        return out;
    }
    for v in fit.heart.iter().copied().filter(|v| v.is_finite()) {
        let mut z = 0;
        while z < HEART_BOUNDS.len() && v >= (base * HEART_BOUNDS[z] / 100.0).round() {
            z += 1;
        }
        out[z.min(5)] += 1.0;
    }
    out
}

/// Best average over each span, in seconds.
pub fn curve(watts: &[f32], spans: &[u32]) -> Vec<(u32, f64)> {
    if watts.is_empty() {
        return Vec::new();
    }
    let mut sums = Vec::with_capacity(watts.len() + 1);
    sums.push(0.0f64);
    for w in watts {
        let next = sums.last().copied().unwrap_or(0.0) + *w as f64;
        sums.push(next);
    }
    let mut out = Vec::new();
    for &span in spans {
        let span = span as usize;
        if span > watts.len() {
            break;
        }
        if span == 1 {
            let best = watts.iter().copied().map(f64::from).fold(0.0, f64::max);
            out.push((span as u32, best));
            continue;
        }
        let mut best = 0.0f64;
        for i in span..=watts.len() {
            let avg = (sums[i] - sums[i - span]) / span as f64;
            if avg > best {
                best = avg;
            }
        }
        out.push((span as u32, best));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(number: u8, len: u8, base: u8) -> [u8; 3] {
        [number, len, base]
    }

    fn fit_file(records: &[RecordValues], session: &[(u8, f64)]) -> Vec<u8> {
        let mut body = Vec::new();
        // Record definition, global 20, little endian, 10 fields matching the firmware's layout.
        let has_balance = records.iter().any(|r| r.balance.is_finite());
        let mut fields = vec![
            field(253, 4, 0x86),
            field(0, 4, 0x85),
            field(1, 4, 0x85),
            field(5, 4, 0x86),
            field(6, 2, 0x84),
            field(3, 1, 0x02),
            field(4, 1, 0x02),
            field(7, 2, 0x84),
            field(9, 2, 0x83),
            field(2, 2, 0x84),
        ];
        if has_balance {
            fields.push(field(30, 1, 0x02));
        }
        body.push(0x40);
        body.push(0);
        body.push(0);
        body.extend_from_slice(&20u16.to_le_bytes());
        body.push(fields.len() as u8);
        for f in fields {
            body.extend_from_slice(&f);
        }
        for r in records {
            body.push(0);
            body.extend_from_slice(&(r.stamp as u32).to_le_bytes());
            body.extend_from_slice(&(r.lat as i32).to_le_bytes());
            body.extend_from_slice(&(r.lon as i32).to_le_bytes());
            body.extend_from_slice(&(r.dist as u32).to_le_bytes());
            body.extend_from_slice(&(r.speed as u16).to_le_bytes());
            body.push(r.heart as u8);
            body.push(r.cadence as u8);
            body.extend_from_slice(&(r.power as u16).to_le_bytes());
            body.extend_from_slice(&(r.grade as i16).to_le_bytes());
            body.extend_from_slice(&(r.altitude_low as u16).to_le_bytes());
            if has_balance {
                body.push(if r.balance.is_finite() { r.balance.round() as u8 } else { 0xff });
            }
        }
        // Session definition and one record.
        body.push(0x41);
        body.push(0);
        body.push(0);
        body.extend_from_slice(&18u16.to_le_bytes());
        body.push(session.len() as u8);
        for (number, _) in session {
            body.extend_from_slice(&field(*number, 4, 0x86));
        }
        body.push(1);
        for (_, value) in session {
            body.extend_from_slice(&(*value as u32).to_le_bytes());
        }
        let mut out = vec![14, 0x10, 0, 0];
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(b".FIT");
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn reads_records_and_computes_power_metrics() {
        let mut records = Vec::new();
        for i in 0..120 {
            records.push(RecordValues {
                stamp: 1_000_000_000.0 + i as f64,
                lat: 0.0,
                lon: 0.0,
                dist: (i as f64 * 100_000.0),
                speed: 2778.0,
                heart: 150.0,
                cadence: 90.0,
                power: 200.0,
                grade: 0.0,
                balance: 48.0,
                altitude_low: 500.0,
                altitude_high: f64::NAN,
                ..RecordValues::default()
            });
        }
        let bytes = fit_file(
            &records,
            &[(8, 120_000.0), (9, 12_000_000.0), (11, 80.0), (22, 30.0)],
        );
        let fit = Fit::parse(&bytes).unwrap();
        assert_eq!(fit.t.len(), 120);
        assert_eq!(fit.power[0], 200.0);
        assert_eq!(fit.balance[0], 48.0);
        assert!((fit.speed[0] - 10.0).abs() < 0.01);
        assert_eq!(fit.dist[0], 0.0);
        assert_eq!(fit.dist[119], 119.0);
        assert_eq!(fit.start, Some(1_000_000_000 + FIT_EPOCH_UNIX_S));
        let m = metrics(
            &fit,
            Rider {
                ftp: 250.0,
                lthr: 160.0,
                max_hr: 190.0,
                weight: 70.0,
            },
        );
        assert_eq!(m.duration_s, 120.0);
        assert_eq!(m.distance_km, 120.0);
        assert_eq!(m.ascent_m, 30.0);
        assert_eq!(m.calories, Some(80.0));
        assert!((m.np - 200.0).abs() < 0.01);
        assert!((m.ifactor - 0.8).abs() < 0.01);
        assert!((m.tss - 120.0 * 200.0 * 0.8 / (250.0 * 36.0)).abs() < 0.01);
        assert!((m.vi - 1.0).abs() < 0.01);
        assert!((m.wkg - 200.0 / 70.0).abs() < 0.01);
        assert_eq!(m.power_zones[2], 120.0);
        assert_eq!(m.heart_zones[2], 120.0);
        assert!(!m.power_curve.is_empty());
    }

    #[test]
    fn reads_session_and_big_endian_when_needed() {
        let bytes = fit_file(&[], &[(8, 60_000.0)]);
        let fit = Fit::parse(&bytes).unwrap();
        assert_eq!(fit.session_timer_s, Some(60.0));
    }

    #[test]
    fn developer_fields_are_read_by_the_name_the_file_gives_them() {
        let mut body = vec![0x40, 0, 0, 206, 0, 4];
        for f in [field(0, 1, 2), field(1, 1, 2), field(2, 1, 2), field(3, 12, 7)] {
            body.extend_from_slice(&f);
        }
        for (number, base, name) in [(4u8, 0x84u8, "light"), (0, 0x83, "temperature"), (1, 2, "someone's")] {
            body.extend_from_slice(&[0, 0, number, base]);
            let mut text = name.as_bytes().to_vec();
            text.resize(12, 0);
            body.extend_from_slice(&text);
        }
        body.extend_from_slice(&[0x61, 0, 0, 20, 0, 1]);
        body.extend_from_slice(&field(13, 1, 1));
        body.extend_from_slice(&[4, 4, 2, 0, 0, 2, 0, 1, 1, 0, 9, 1, 0]);
        // Read; then only FIT's own temperature; the last field has no description.
        body.extend_from_slice(&[1, 21, 0x15, 0x06, 213, 0, 9, 9]);
        body.extend_from_slice(&[1, 0xfe, 0xff, 0xff, 0xff, 0x7f, 9, 9]);
        let mut file = vec![14, 0x20, 0, 0];
        file.extend_from_slice(&(body.len() as u32).to_le_bytes());
        file.extend_from_slice(b".FIT\0\0");
        file.extend_from_slice(&body);
        let fit = Fit::parse(&file).unwrap();
        assert_eq!(fit.light[0], 1557.0);
        assert_eq!(fit.temperature, [21.3, -2.0]);
        assert!(fit.light[1].is_nan());
        assert!(fit.vehicles.iter().all(|v| v.is_nan()));
    }

    #[test]
    fn empty_and_short_files_are_refused() {
        assert!(Fit::parse(&[]).is_err());
        assert!(Fit::parse(b"not a fit file").is_err());
    }
}
