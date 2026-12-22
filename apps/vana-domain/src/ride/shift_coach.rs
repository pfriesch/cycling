//! When to shift: a suggestion from the gears, cadence, power and grade.
//!
//! The coach watches the cadence against a band that a climb and a hard
//! effort move. A cadence that stays outside it for [`HOLD_MS`] asks for an
//! easier or a harder gear, as many sprockets away as bring the cadence back
//! into the middle of the band when the teeth are known, and one otherwise.
//! A chain that stays crossed, from the big ring to the largest sprocket or
//! from the small ring to the smallest, asks for the other ring.
//!
//! It says nothing while the rider coasts or soft-pedals, nor when there is
//! no such gear, and a shift starts it over. Pure policy: the caller feeds
//! it a `Seen` with the clock.

use super::log::Gears;

/// How long the cadence stays outside the band before the coach speaks, so
/// a corner, a gap in the traffic or a short kick says nothing.
pub const HOLD_MS: u64 = 5_000;
/// A crossed chain is common for a moment and wears only when kept.
pub const CROSSED_MS: u64 = 15_000;
/// The rider is told at most this often.
pub const REPEAT_MS: u64 = 60_000;

/// Below this the rider coasts or only turns the legs over.
const PEDALLING_TENTHS: u16 = 300;
const PEDALLING_WATTS: u16 = 50;
/// From this grade the climbing band applies.
const CLIMB_GRADE_TENTHS: i16 = 40;
const FLAT_RPM: (u16, u16) = (75, 100);
const CLIMB_RPM: (u16, u16) = (65, 95);
/// At or over FTP a slow cadence loads the knees more: the band's low end
/// rises by this.
const HARD_RPM: u16 = 5;
/// The most sprockets one suggestion names.
const MOST_STEPS: i8 = 3;

/// The teeth in gear order, zero where unset, as the shifting sensors
/// number the gears: the smallest chainring and the largest sprocket first.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Teeth<'a> {
    pub front: &'a [u8],
    pub rear: &'a [u8],
}

#[derive(Clone, Copy, Debug)]
pub struct Seen<'a> {
    pub gears: Gears,
    pub cadence_tenths: Option<u16>,
    pub power_watts: Option<u16>,
    pub grade_tenths: Option<i16>,
    pub ftp_watts: u16,
    pub teeth: Teeth<'a>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(target_os = "none"), derive(Hash))]
pub enum Advice {
    /// This many sprockets easier, from 1.
    Easier(i8),
    /// This many sprockets harder, from 1.
    Harder(i8),
    SmallRing,
    BigRing,
}

impl Advice {
    pub const fn text(self) -> &'static str {
        match self {
            Self::Easier(1) => "SHIFT EASIER",
            Self::Easier(2) => "2 GEARS EASIER",
            Self::Easier(_) => "3 GEARS EASIER",
            Self::Harder(1) => "SHIFT HARDER",
            Self::Harder(2) => "2 GEARS HARDER",
            Self::Harder(_) => "3 GEARS HARDER",
            Self::SmallRing => "USE SMALL RING",
            Self::BigRing => "USE BIG RING",
        }
    }

    const fn same_way(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Easier(_), Self::Easier(_))
                | (Self::Harder(_), Self::Harder(_))
                | (Self::SmallRing, Self::SmallRing)
                | (Self::BigRing, Self::BigRing)
        )
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Coach {
    wanted: Option<Wanted>,
    gears: (Option<u8>, Option<u8>),
    advice: Option<Advice>,
    /// The rider was told what `wanted` asks for.
    told: bool,
    told_ms: Option<u64>,
}

/// What the readings ask for, since when, and how long that must hold.
#[derive(Clone, Copy, Debug)]
struct Wanted {
    advice: Advice,
    since: u64,
    hold_ms: u64,
}

impl Coach {
    pub const fn new() -> Self {
        Self {
            wanted: None,
            gears: (None, None),
            advice: None,
            told: false,
            told_ms: None,
        }
    }

    /// The advice that holds now, for a field.
    pub const fn advice(&self) -> Option<Advice> {
        self.advice
    }

    /// Take this moment's readings. Returns advice that is due, on every call
    /// until it is [`told`](Self::told) or no longer holds.
    pub fn observe(&mut self, seen: &Seen<'_>, now: u64) -> Option<Advice> {
        let gears = (seen.gears.front, seen.gears.rear);
        if gears != self.gears {
            self.gears = gears;
            self.wanted = None;
            self.advice = None;
        }
        let Some(wanted) = wanted(seen) else {
            self.wanted = None;
            self.advice = None;
            return None;
        };
        let (advice, hold_ms) = wanted;
        let since = match self.wanted {
            Some(held) if held.advice.same_way(advice) && held.hold_ms == hold_ms => held.since,
            _ => {
                self.advice = None;
                self.told = false;
                now
            }
        };
        self.wanted = Some(Wanted {
            advice,
            since,
            hold_ms,
        });
        if now.saturating_sub(since) < hold_ms {
            return None;
        }
        self.advice = Some(advice);
        let quiet = self
            .told_ms
            .is_some_and(|at| now.saturating_sub(at) < REPEAT_MS);
        (!self.told && !quiet).then_some(advice)
    }

    /// The rider was shown the advice that is due.
    pub fn told(&mut self, now: u64) {
        self.told = true;
        self.told_ms = Some(now);
    }
}

/// What to ask for, and how long it must hold first.
fn wanted(seen: &Seen<'_>) -> Option<(Advice, u64)> {
    let rear = seen.gears.rear?;
    let cadence = seen.cadence_tenths?;
    if cadence < PEDALLING_TENTHS || seen.power_watts.is_some_and(|w| w < PEDALLING_WATTS) {
        return None;
    }
    let (low, high) = band(seen);
    if cadence < low * 10 {
        return Some((easier(seen, rear, cadence, (low + high) * 5)?, HOLD_MS));
    }
    if cadence > high * 10 {
        return Some((harder(seen, rear, cadence, (low + high) * 5)?, HOLD_MS));
    }
    Some((crossed(seen, rear)?, CROSSED_MS))
}

fn band(seen: &Seen<'_>) -> (u16, u16) {
    let climbing = seen.grade_tenths.is_some_and(|g| g >= CLIMB_GRADE_TENTHS);
    let (low, high) = if climbing { CLIMB_RPM } else { FLAT_RPM };
    let hard = seen.ftp_watts > 0 && seen.power_watts.is_some_and(|w| w >= seen.ftp_watts);
    (if hard { low + HARD_RPM } else { low }, high)
}

fn easier(seen: &Seen<'_>, rear: u8, cadence: u16, middle: u16) -> Option<Advice> {
    if rear > 1 {
        let steps = steps(seen.teeth.rear, rear, -1, cadence, middle);
        return Some(Advice::Easier(steps));
    }
    (seen.gears.front? > 1).then_some(Advice::SmallRing)
}

fn harder(seen: &Seen<'_>, rear: u8, cadence: u16, middle: u16) -> Option<Advice> {
    // Without a count the smallest sprocket is unknown, and advice to shift
    // past it would be wrong for good.
    if rear < rear_count(seen)? {
        let steps = steps(seen.teeth.rear, rear, 1, cadence, middle);
        return Some(Advice::Harder(steps));
    }
    (seen.gears.front? < front_count(seen)?).then_some(Advice::BigRing)
}

fn crossed(seen: &Seen<'_>, rear: u8) -> Option<Advice> {
    let front = seen.gears.front?;
    let (rings, sprockets) = (front_count(seen)?, rear_count(seen)?);
    if rings < 2 {
        return None;
    }
    if front == rings && rear == 1 {
        Some(Advice::SmallRing)
    } else if front == 1 && rear == sprockets {
        Some(Advice::BigRing)
    } else {
        None
    }
}

fn rear_count(seen: &Seen<'_>) -> Option<u8> {
    (seen.gears.counts.map(|counts| counts.rear)).or_else(|| known(seen.teeth.rear))
}

fn front_count(seen: &Seen<'_>) -> Option<u8> {
    (seen.gears.counts.map(|counts| counts.front)).or_else(|| known(seen.teeth.front))
}

fn known(teeth: &[u8]) -> Option<u8> {
    let count = teeth.iter().take_while(|&&teeth| teeth != 0).count() as u8;
    (count > 0).then_some(count)
}

/// How many sprockets from `rear` in the direction `way` bring `cadence`
/// nearest to `middle` at the same road speed: one where the teeth are not
/// known.
fn steps(teeth: &[u8], rear: u8, way: i8, cadence: u16, middle: u16) -> i8 {
    let tooth = |gear: i16| {
        let index = usize::try_from(gear - 1).ok()?;
        teeth.get(index).copied().filter(|&teeth| teeth != 0)
    };
    let Some(now) = tooth(i16::from(rear)) else {
        return 1;
    };
    (1..=MOST_STEPS)
        .filter_map(|step| {
            let teeth = tooth(i16::from(rear) + i16::from(way * step))?;
            // Cadence follows the sprocket's teeth at a constant speed.
            let there = u32::from(cadence) * u32::from(teeth) / u32::from(now);
            Some((there.abs_diff(u32::from(middle)), step))
        })
        .min()
        .map_or(1, |(_, step)| step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::shifting::Counts;

    const CASSETTE: [u8; 13] = [34, 30, 27, 24, 21, 19, 17, 15, 14, 13, 12, 11, 0];
    const TEETH: Teeth<'static> = Teeth {
        front: &[36, 52, 0],
        rear: &CASSETTE,
    };

    fn seen(front: u8, rear: u8, rpm: u16) -> Seen<'static> {
        Seen {
            gears: Gears {
                front: Some(front),
                rear: Some(rear),
                counts: Counts::new(2, 12),
            },
            cadence_tenths: Some(rpm * 10),
            power_watts: Some(180),
            grade_tenths: Some(0),
            ftp_watts: 250,
            teeth: Teeth::default(),
        }
    }

    fn settled(seen: &Seen<'_>) -> Option<Advice> {
        let mut coach = Coach::new();
        coach.observe(seen, 0);
        coach.observe(seen, CROSSED_MS);
        coach.advice()
    }

    #[test]
    fn a_cadence_outside_the_band_asks_for_a_gear_once_it_has_held() {
        let mut coach = Coach::new();
        let slow = seen(1, 6, 60);
        assert_eq!(coach.observe(&slow, 1_000), None);
        assert_eq!(coach.observe(&slow, 1_000 + HOLD_MS - 1), None);
        assert_eq!(coach.advice(), None);
        let told = coach.observe(&slow, 1_000 + HOLD_MS);
        assert_eq!(told, Some(Advice::Easier(1)));
        assert_eq!(coach.observe(&slow, 1_500 + HOLD_MS), told, "until told");
        coach.told(1_500 + HOLD_MS);
        assert_eq!(coach.observe(&slow, 2_000 + HOLD_MS), None, "told once");
        assert_eq!(coach.advice(), Some(Advice::Easier(1)), "still holds");
        assert_eq!(settled(&seen(1, 6, 110)), Some(Advice::Harder(1)));
        assert_eq!(settled(&seen(1, 6, 88)), None);
    }

    #[test]
    fn a_shift_or_a_good_cadence_starts_over_and_the_rider_is_told_once_a_minute() {
        let mut coach = Coach::new();
        coach.observe(&seen(1, 6, 60), 0);
        assert!(coach.observe(&seen(1, 6, 60), HOLD_MS).is_some());
        coach.told(HOLD_MS);
        coach.observe(&seen(1, 5, 60), HOLD_MS + 1);
        assert_eq!(coach.advice(), None);
        assert_eq!(coach.observe(&seen(1, 5, 60), 3 * HOLD_MS), None, "quiet");
        assert_eq!(coach.advice(), Some(Advice::Easier(1)));
        let later = coach.observe(&seen(1, 5, 60), REPEAT_MS + HOLD_MS);
        assert_eq!(later, Some(Advice::Easier(1)), "still grinding");
        coach.observe(&seen(1, 5, 88), REPEAT_MS + HOLD_MS + 1);
        assert_eq!(coach.advice(), None);
    }

    #[test]
    fn a_climb_allows_a_slower_cadence_and_a_hard_effort_a_less_slow_one() {
        let climb = Seen {
            grade_tenths: Some(60),
            ..seen(1, 3, 68)
        };
        assert_eq!(settled(&climb), None);
        let hard = Seen {
            power_watts: Some(260),
            ..climb
        };
        assert_eq!(settled(&hard), Some(Advice::Easier(1)));
        let flat = seen(1, 3, 68);
        assert_eq!(settled(&flat), Some(Advice::Easier(1)));
    }

    #[test]
    fn coasting_soft_pedalling_and_missing_readings_say_nothing() {
        let slow = seen(1, 6, 60);
        for quiet in [
            seen(1, 6, 20),
            Seen {
                power_watts: Some(20),
                ..slow
            },
            Seen {
                cadence_tenths: None,
                ..slow
            },
            Seen {
                gears: Gears::NONE,
                ..slow
            },
        ] {
            assert_eq!(settled(&quiet), None, "{quiet:?}");
        }
        let no_power = Seen {
            power_watts: None,
            grade_tenths: None,
            ..slow
        };
        assert_eq!(settled(&no_power), Some(Advice::Easier(1)));
    }

    #[test]
    fn the_ends_of_the_cassette_ask_for_the_other_ring_or_nothing() {
        let last = seen(2, 1, 60);
        let mut coach = Coach::new();
        coach.observe(&last, 0);
        // Slow legs, not the crossed chain, are the reason here.
        assert_eq!(coach.observe(&last, HOLD_MS), Some(Advice::SmallRing));
        assert_eq!(settled(&seen(1, 1, 60)), None, "no easier gear");
        assert_eq!(settled(&seen(1, 12, 110)), Some(Advice::BigRing));
        assert_eq!(settled(&seen(2, 12, 110)), None, "no harder gear");
        let mut uncounted = seen(1, 12, 110);
        uncounted.gears.counts = None;
        assert_eq!(settled(&uncounted), None, "may be the last sprocket");
        uncounted.teeth = TEETH;
        assert_eq!(settled(&uncounted), Some(Advice::BigRing));
    }

    #[test]
    fn a_crossed_chain_is_named_only_when_kept_and_needs_two_rings() {
        let crossed = seen(2, 1, 88);
        let mut coach = Coach::new();
        coach.observe(&crossed, 0);
        assert_eq!(coach.observe(&crossed, CROSSED_MS - 1), None);
        assert_eq!(coach.observe(&crossed, CROSSED_MS), Some(Advice::SmallRing));
        assert_eq!(settled(&seen(1, 12, 88)), Some(Advice::BigRing));
        let mut single = seen(1, 12, 88);
        single.gears.counts = Counts::new(1, 12);
        assert_eq!(settled(&single), None);
    }

    #[test]
    fn known_teeth_say_how_many_sprockets_bring_the_cadence_back() {
        // 45 rpm on the 17: the 21 gives 55, the 24 gives 63.
        let grinding = Seen {
            teeth: TEETH,
            ..seen(2, 7, 45)
        };
        assert_eq!(settled(&grinding), Some(Advice::Easier(3)));
        // 72 rpm on the 17: the 21 gives 89, the middle of the band is 87.
        let slow = Seen {
            teeth: TEETH,
            ..seen(2, 7, 72)
        };
        assert_eq!(settled(&slow), Some(Advice::Easier(2)));
        // From the 30 only the 34 is left.
        let last = Seen {
            teeth: TEETH,
            ..seen(1, 2, 45)
        };
        assert_eq!(settled(&last), Some(Advice::Easier(1)));
        let spinning = Seen {
            teeth: TEETH,
            ..seen(2, 7, 104)
        };
        // The 15 gives 91 and the 14 gives 85, nearer to 87.
        assert_eq!(settled(&spinning), Some(Advice::Harder(2)));
    }
}
