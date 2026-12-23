//! What the road is like, from how much the bike shakes: its surface, and
//! the potholes it crosses, each kept with where it was.
//!
//! Once a second the up-and-down shaking since the last second is judged:
//!
//! - **Roughness** is its root mean square, scaled to 20 km/h: a bike shakes
//!   about in proportion to its speed.
//! - **Surface.** Little shaking is a smooth road, more a rough one. Past
//!   that the spectrum decides: setts lie at a regular pitch, so their
//!   shaking gathers at `speed / pitch`, while gravel spreads over every
//!   frequency. Where the sensor reports too slowly to hold that frequency
//!   the two cannot be told apart and the road stays Rough.
//! - **Potholes.** One jolt far above the shaking around it. A jolt is left
//!   out of the roughness, so a hole does not make a rough road.
//!
//! The limits below are first estimates, not measurements: no C606 ride with
//! this sensor has been compared with a known road. `RIDE ROAD` shows the
//! readings behind each verdict so that a ride can settle them.
use crate::sensors::motion::Felt;
use firmware_services::why;
use libm::{cosf, sqrtf};

/// Slower than this the shaking says little about the road: 7.2 km/h.
const FROM_MM_S: u32 = 2_000;
/// Roughness is scaled to this speed: 20 km/h.
const AT_MM_S: f32 = 5_556.0;
/// Fewer reports in a second than this give no verdict.
const MIN_REPORTS: usize = 8;
/// Reports kept for one second's spectrum.
const REPORTS: usize = 128;
/// Rough from here, in g.
const ROUGH_G: f32 = 0.20;
/// Cobbles or gravel from here.
const COARSE_G: f32 = 0.45;
/// The pitch of setts along the road, and a common one.
const PITCH_MM: [f32; 2] = [100.0, 250.0];
const SETT_MM: f32 = 150.0;
/// The share of the shaking near one frequency that makes it a pitch.
const PITCHED: f32 = 0.35;
/// A surface has to last this many seconds to be the road's.
const HOLDS: u8 = 3;
/// A pothole's jolt, and how far it stands above the shaking around it.
const JOLT_G: f32 = 1.2;
const JOLT_ABOVE: f32 = 4.0;
/// The rear wheel follows the front one into the same hole.
const SAME_HOLE_MS: u64 = 1_500;
/// A jolt and what the bike does right after it.
const JOLT_MS: u64 = 150;
/// Hazards kept in memory; the ride's file holds them all.
pub const HAZARDS: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Surface {
    #[default]
    Smooth = 0,
    Rough = 1,
    Cobbles = 2,
    Gravel = 3,
}

impl Surface {
    pub const ALL: [Self; 4] = [Self::Smooth, Self::Rough, Self::Cobbles, Self::Gravel];

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Smooth),
            1 => Some(Self::Rough),
            2 => Some(Self::Cobbles),
            3 => Some(Self::Gravel),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Smooth => "smooth",
            Self::Rough => "rough",
            Self::Cobbles => "cobbles",
            Self::Gravel => "gravel",
        }
    }
}

/// One second of road.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Reading {
    /// The surface held, not one second's guess.
    pub surface: Option<Surface>,
    /// Hundredths of a g, scaled to 20 km/h.
    pub roughness_cg: Option<u16>,
    /// A pothole crossed in this second: its jolt in hundredths of a g.
    pub pothole_cg: Option<u16>,
}

impl Reading {
    pub const NONE: Self = Self {
        surface: None,
        roughness_cg: None,
        pothole_cg: None,
    };
}

/// A second of road as the journal keeps it, one byte: the surface in bits
/// 0 to 2 (7 for none), whether a pothole was crossed in bit 3 and, in bits
/// 4 to 7, the pothole's jolt in steps of 0.25 g or else the roughness in
/// steps of 0.05 g.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stored(u8);

const NO_SURFACE: u8 = 7;
const HOLE: u8 = 1 << 3;
const JOLT_STEP_CG: u16 = 25;
const ROUGH_STEP_CG: u16 = 5;

impl Stored {
    /// None when the second measured nothing.
    pub fn of(reading: Reading) -> Option<Self> {
        let surface = reading.surface.map_or(NO_SURFACE, |surface| surface as u8);
        let level = |cg: u16, step: u16| (((cg + step / 2) / step).min(15) as u8) << 4;
        let byte = match (reading.pothole_cg, reading.roughness_cg) {
            (Some(jolt), _) => surface | HOLE | level(jolt.min(1_000), JOLT_STEP_CG),
            (None, Some(roughness)) => surface | level(roughness.min(1_000), ROUGH_STEP_CG),
            (None, None) => {
                reading.surface?;
                surface
            }
        };
        // A hole with no surface at the hardest jolt would read as erased.
        Some(Self(if byte == 0xff { 0xef } else { byte }))
    }

    pub(crate) const fn byte(self) -> u8 {
        self.0
    }

    /// Erased, and codes this version does not know, read as none.
    pub(crate) const fn from_byte(byte: u8) -> Option<Self> {
        let surface = byte & 7;
        if byte == 0xff || (surface != NO_SURFACE && Surface::from_code(surface).is_none()) {
            return None;
        }
        Some(Self(byte))
    }

    pub const fn surface(self) -> Option<Surface> {
        Surface::from_code(self.0 & 7)
    }

    /// The jolt in steps of 0.25 g, when a pothole was crossed.
    pub fn pothole(self) -> Option<u8> {
        (self.0 & HOLE != 0).then_some(self.0 >> 4)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pothole {
        jolt_cg: u16,
    },
    /// The road turned into this surface here.
    Surface(Surface),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hazard {
    pub kind: Kind,
    /// Where, or none without a fix.
    pub location_e7: Option<(i32, i32)>,
    /// Into the ride.
    pub active_ms: u64,
}

/// A ride's road.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tally {
    pub potholes: u16,
    /// Seconds on each surface, by its code.
    pub seconds: [u32; 4],
    log: [Option<Hazard>; HAZARDS],
    logged: u32,
}

impl Default for Tally {
    fn default() -> Self {
        Self::new()
    }
}

impl Tally {
    pub const fn new() -> Self {
        Self {
            potholes: 0,
            seconds: [0; 4],
            log: [None; HAZARDS],
            logged: 0,
        }
    }

    fn note(&mut self, hazard: Hazard) {
        self.log[self.logged as usize % HAZARDS] = Some(hazard);
        self.logged = self.logged.saturating_add(1);
    }

    /// Hazards logged this ride, the ones no longer kept included.
    pub fn logged(&self) -> u32 {
        self.logged
    }

    /// The hazards still kept, newest first.
    pub fn hazards(&self) -> impl Iterator<Item = &Hazard> {
        let next = self.logged as usize;
        (1..=HAZARDS.min(next)).filter_map(move |back| self.log[(next - back) % HAZARDS].as_ref())
    }
}

/// What a second's shaking measured, for the terminal.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measured {
    pub reports_hz: u16,
    pub rms_g: f32,
    pub peak_g: f32,
    /// The strongest frequency and its share, judged only on a coarse road.
    pub pitch: Option<(f32, f32)>,
}

pub struct Road {
    shakes: [f32; REPORTS],
    count: usize,
    first_ms: u64,
    last_ms: u64,
    peak: (f32, u64),
    /// The second before, which a jolt is compared with too.
    before_g: Option<f32>,
    hole_ms: Option<u64>,
    held: Option<Surface>,
    candidate: Option<(Surface, u8)>,
    pub measured: Measured,
    pub now: Reading,
    pub tally: Tally,
}

state!(Road {
    held,
    candidate,
    before_g,
    hole_ms,
    measured,
    now,
    tally
});

impl Default for Road {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Second {
    pub now: u64,
    pub speed_mm_s: Option<u32>,
    pub location_e7: Option<(i32, i32)>,
    pub active_ms: u64,
    /// The ride records, so this second counts.
    pub counts: bool,
}

impl Road {
    pub const fn new() -> Self {
        Self {
            shakes: [0.0; REPORTS],
            count: 0,
            first_ms: 0,
            last_ms: 0,
            peak: (0.0, 0),
            before_g: None,
            hole_ms: None,
            held: None,
            candidate: None,
            measured: Measured {
                reports_hz: 0,
                rms_g: 0.0,
                peak_g: 0.0,
                pitch: None,
            },
            now: Reading::NONE,
            tally: Tally::new(),
        }
    }

    pub fn felt(&mut self, felt: &Felt) {
        if self.count == REPORTS {
            return;
        }
        if self.count == 0 {
            self.first_ms = felt.at_ms;
            self.peak = (0.0, felt.at_ms);
        }
        self.shakes[self.count] = felt.vertical_g;
        self.count += 1;
        self.last_ms = felt.at_ms;
        if felt.vertical_g.abs() > self.peak.0 {
            self.peak = (felt.vertical_g.abs(), felt.at_ms);
        }
    }

    pub fn second(&mut self, second: Second) -> Reading {
        let judged = second
            .speed_mm_s
            .filter(|speed| *speed >= FROM_MM_S && self.count >= MIN_REPORTS)
            .map(|speed| self.judge(speed));
        self.count = 0;
        self.now = match judged {
            Some((surface, roughness_g, jolt_g)) => {
                self.settle(surface, &second);
                Reading {
                    surface: self.held,
                    roughness_cg: Some(hundredths(roughness_g)),
                    pothole_cg: jolt_g.and_then(|jolt| self.hole(jolt, &second)),
                }
            }
            None => {
                self.candidate = None;
                self.before_g = None;
                Reading::NONE
            }
        };
        if second.counts
            && let Some(surface) = self.now.surface
        {
            self.tally.seconds[surface as usize] += 1;
        }
        self.now
    }

    /// This second's surface, its roughness and any jolt, in g.
    fn judge(&mut self, speed_mm_s: u32) -> (Surface, f32, Option<f32>) {
        let shakes = &self.shakes[..self.count];
        let span_ms = self.last_ms.saturating_sub(self.first_ms).max(1);
        let rate_hz = (self.count - 1) as f32 * 1000.0 / span_ms as f32;
        let (peak_g, peak_ms) = self.peak;
        // The shaking with and without what surrounds the strongest jolt.
        let (mut all, mut around, mut beside) = (0.0, 0.0, 0usize);
        for (index, shake) in shakes.iter().enumerate() {
            let at_ms = self.first_ms + (index as f32 * 1000.0 / rate_hz) as u64;
            all += shake * shake;
            if at_ms.abs_diff(peak_ms) > JOLT_MS {
                around += shake * shake;
                beside += 1;
            }
        }
        let rms_all = sqrtf(all / shakes.len() as f32);
        let rms_around = if beside >= MIN_REPORTS / 2 {
            sqrtf(around / beside as f32)
        } else {
            rms_all
        };
        let background = rms_around.max(self.before_g.unwrap_or(0.0));
        let jolted = peak_g >= JOLT_G && peak_g >= JOLT_ABOVE * background;
        let rms_g = if jolted { rms_around } else { rms_all };
        self.before_g = Some(rms_g);
        let roughness_g = rms_g * AT_MM_S / speed_mm_s as f32;
        let mut pitch = None;
        let surface = if roughness_g < ROUGH_G {
            Surface::Smooth
        } else if roughness_g < COARSE_G {
            Surface::Rough
        } else {
            let speed = speed_mm_s as f32;
            let band_hz = [speed / PITCH_MM[1], speed / PITCH_MM[0]];
            // A frequency past half the report rate folds back onto a lower
            // one, so nothing in the spectrum could be believed.
            if 1.1 * speed / SETT_MM > rate_hz / 2.0 {
                Surface::Rough
            } else {
                let (at_hz, share) = strongest(shakes, rate_hz);
                pitch = Some((at_hz, share));
                if share >= PITCHED && (band_hz[0]..=band_hz[1]).contains(&at_hz) {
                    Surface::Cobbles
                } else {
                    Surface::Gravel
                }
            }
        };
        self.measured = Measured {
            reports_hz: rate_hz as u16,
            rms_g,
            peak_g,
            pitch,
        };
        (surface, roughness_g, jolted.then_some(peak_g))
    }

    fn settle(&mut self, surface: Surface, second: &Second) {
        if self.held == Some(surface) {
            self.candidate = None;
            return;
        }
        let seen = match self.candidate {
            Some((candidate, seen)) if candidate == surface => seen + 1,
            _ => 1,
        };
        if seen < HOLDS {
            self.candidate = Some((surface, seen));
            return;
        }
        self.candidate = None;
        let before = self.held.replace(surface);
        why!("road.surface", before, surface, measured = self.measured);
        // The ride's first smooth road is no news.
        if second.counts && (before.is_some() || surface != Surface::Smooth) {
            self.tally.note(Hazard {
                kind: Kind::Surface(surface),
                location_e7: second.location_e7,
                active_ms: second.active_ms,
            });
        }
    }

    fn hole(&mut self, jolt_g: f32, second: &Second) -> Option<u16> {
        let at_ms = self.peak.1;
        let same = self
            .hole_ms
            .is_some_and(|last| at_ms.saturating_sub(last) < SAME_HOLE_MS);
        self.hole_ms = Some(at_ms);
        if same {
            return None;
        }
        let jolt_cg = hundredths(jolt_g);
        why!("road.pothole", jolt_cg, measured = self.measured);
        if second.counts {
            self.tally.potholes = self.tally.potholes.saturating_add(1);
            self.tally.note(Hazard {
                kind: Kind::Pothole { jolt_cg },
                location_e7: second.location_e7,
                active_ms: second.active_ms,
            });
        }
        Some(jolt_cg)
    }
}

fn hundredths(g: f32) -> u16 {
    libm::roundf(g * 100.0) as u16
}

/// The strongest frequency in `shakes`, and the share of all the shaking
/// within one step of it. Goertzel's filter, one frequency at a time.
fn strongest(shakes: &[f32], rate_hz: f32) -> (f32, f32) {
    let n = shakes.len();
    let mean = shakes.iter().sum::<f32>() / n as f32;
    let power = |bin: usize| {
        let twice = 2.0 * cosf(core::f32::consts::TAU * bin as f32 / n as f32);
        let (mut last, mut before) = (0.0, 0.0);
        for shake in shakes {
            let next = shake - mean + twice * last - before;
            before = last;
            last = next;
        }
        last * last + before * before - twice * last * before
    };
    let (mut total, mut best) = (0.0, (0, 0.0));
    let mut near = [0.0f32; 3];
    for bin in 1..=n / 2 {
        near = [near[1], near[2], power(bin)];
        total += near[2];
        let sum = near[0] + near[1] + near[2];
        if sum > best.1 {
            best = (bin.saturating_sub(1).max(1), sum);
        }
    }
    let share = if total > 0.0 { best.1 / total } else { 0.0 };
    (best.0 as f32 * rate_hz / n as f32, share)
}

#[cfg(test)]
mod tests;
