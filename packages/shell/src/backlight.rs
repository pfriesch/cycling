//! A backlight that follows the ambient light. The state is integers moved
//! in fixed ticks of elapsed time, so the device, the simulator and a replay
//! of a trace reach the same percent from the same readings.
//!
//! Each tick compares the curve's percent for the reading with the held
//! percent. A target outside the dead band starts a count in its direction,
//! and the held percent follows only once that count outlasts the hold for
//! the direction. A reading back inside the band, or on the other side, drops
//! the count, so a change shorter than its hold never moves the screen: a
//! short tunnel, a passing shadow, lamps close together. Light that stays
//! bright past one hold and dark past the other, again and again, still moves
//! it, such as lamps far apart at a slow pace.
//! The shown percent then ramps to the held one, quickly up and slowly down.
//!
//! A tunnel is its own [`Place`]: daylight that goes dark within seconds. It
//! dims soon, but only to a middling percent, because eyes coming out of the
//! sun see little on a night screen, and the way out brightens at once. Dark
//! that outlasts any tunnel is night.
use device_api::observation::Observation;
use device_api::sensors::Light;

const TICK_MS: u64 = 100;
/// A brighter target must last longer than this before the screen follows.
/// A passing light or a lamp is shorter, and a rider waits no longer than
/// this to see a lasting brightening start.
const BRIGHTEN_HOLD_TICKS: u16 = 20;
/// A darker target must last longer than this. A tunnel or a cloud is
/// shorter, and the eye adapts to a lasting dimming slowly anyway.
const DIM_HOLD_TICKS: u16 = 60;
/// The most the shown percent rises in one tick, 80% a second: a lasting
/// brightening, once started, finishes in about a second.
const RISE_PERCENT: u8 = 8;
/// The most it falls in one tick, 10% a second: 100% to 10% takes 9 s.
const FALL_PERCENT: u8 = 1;
/// The target must leave the held percent by more than this to count. Noise
/// of a few light counts moves the target by about this much at the steepest
/// part of the curve.
const BAND_PERCENT: u8 = 3;
/// Ticks worked off after a long pause between calls.
const CATCH_UP_TICKS: u64 = 50;

/// Daylight, however overcast, reads at least this; provisional until a ride
/// records some.
const BRIGHT: u16 = 300;
/// Lamps in a tunnel or a street at night read less than this.
const DARK: u16 = 150;
/// Dark this soon after daylight is a tunnel, not dusk.
const SUDDEN_TICKS: u16 = 30;
/// The dark must outlast a bridge or a tree's shadow to be a tunnel.
const TUNNEL_HOLD_TICKS: u16 = 12;
/// Daylight this long ends a tunnel: more than one lamp's flash.
const EXIT_HOLD_TICKS: u16 = 3;
/// A tunnel longer than this, three minutes, is treated as night.
const TUNNEL_TICKS: u16 = 1_800;
/// Dusk and dawn: the light must stay on its new side this long.
const DARK_HOLD_TICKS: u16 = 100;
const DAWN_HOLD_TICKS: u16 = 50;
/// What a tunnel dims to at most.
const TUNNEL_PERCENT: u8 = 40;
/// Into a tunnel the percent falls in under two seconds, and out of one it
/// is back within half a second.
const TUNNEL_FALL_PERCENT: u8 = 4;
const TUNNEL_RISE_PERCENT: u8 = 20;

/// The curve the screen follows: about 40 is a dark room, 500 to 1,500 a
/// torch held to the sensor.
pub const CURVE: Curve = Curve([(40, 10), (70, 25), (300, 55), (1_500, 85), (4_000, 100)]);

/// What the light says about where the rider is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// No reading yet, or no sensor.
    #[default]
    Unknown,
    Daylight,
    /// Dark right after daylight.
    Tunnel,
    /// Lasting dark.
    Night,
}

/// The place, and how long the light has argued against it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Where {
    place: Place,
    /// Ticks in a row on the other side.
    against: u16,
    /// Ticks since daylight was last read.
    since_bright: u16,
    /// Ticks spent in the tunnel.
    inside: u16,
}

impl Where {
    fn step(self, reading: Option<u16>) -> Self {
        let Some(reading) = reading else {
            return Self::default();
        };
        let (bright, dark) = (reading >= BRIGHT, reading < DARK);
        let against = match self.place {
            Place::Unknown => false,
            Place::Daylight => dark,
            Place::Tunnel | Place::Night => bright,
        };
        let mut next = Self {
            against: if against {
                self.against.saturating_add(1)
            } else {
                0
            },
            since_bright: if bright {
                0
            } else {
                self.since_bright.saturating_add(1)
            },
            inside: self.inside.saturating_add(1),
            ..self
        };
        let sudden = next.since_bright <= next.against.saturating_add(SUDDEN_TICKS);
        next.place = match self.place {
            Place::Unknown if bright => Place::Daylight,
            Place::Unknown => Place::Night,
            Place::Daylight if sudden && next.against > TUNNEL_HOLD_TICKS => Place::Tunnel,
            Place::Daylight if next.against > DARK_HOLD_TICKS => Place::Night,
            Place::Tunnel if next.against > EXIT_HOLD_TICKS => Place::Daylight,
            Place::Tunnel if next.inside > TUNNEL_TICKS => Place::Night,
            Place::Night if next.against > DAWN_HOLD_TICKS => Place::Daylight,
            place => place,
        };
        if next.place != self.place {
            (next.against, next.inside) = (0, 0);
        }
        next
    }
}

/// Light to duty percent, as knots with rising light. The duty is linear in
/// power, so the knots carry the perceptual shape. Light below the first knot
/// shows its percent and light above the last shows the last.
#[derive(Debug)]
pub struct Curve(pub [(u16, u8); 5]);

impl Curve {
    pub fn percent(&self, light: u16) -> u8 {
        let knots = &self.0;
        match knots.iter().position(|&(knot, _)| light < knot) {
            None => knots[knots.len() - 1].1,
            Some(0) => knots[0].1,
            Some(above) => {
                let (from, low) = knots[above - 1];
                let (to, high) = knots[above];
                let (low, high) = (i32::from(low), i32::from(high));
                let span = i32::from(to - from);
                let along = i32::from(light - from);
                (low + (high - low) * along / span) as u8
            }
        }
    }

    /// Whether the knots rise in light and never fall in percent, which
    /// `percent` needs to stay in range.
    pub fn rises(&self) -> bool {
        self.0
            .windows(2)
            .all(|pair| pair[0].0 < pair[1].0 && pair[0].1 <= pair[1].1)
    }

    fn is_end(&self, percent: u8) -> bool {
        percent == self.0[0].1 || percent == self.0[self.0.len() - 1].1
    }
}

/// Whether the target has been somewhere other than the held percent, and
/// for how many ticks in a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pull {
    #[default]
    Settled,
    Brighter(u16),
    Darker(u16),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Backlight {
    at: Option<u64>,
    held: Option<u8>,
    pull: Pull,
    shown: Option<u8>,
    at_place: Where,
    /// A tunnel's edge is being crossed: ramp at its pace.
    crossing: bool,
}

impl Backlight {
    pub const fn new() -> Self {
        Self {
            at: None,
            held: None,
            pull: Pull::Settled,
            shown: None,
            at_place: Where {
                place: Place::Unknown,
                against: 0,
                since_bright: 0,
                inside: 0,
            },
            crossing: false,
        }
    }

    /// Where the light says the rider is.
    pub fn place(&self) -> Place {
        self.at_place.place
    }

    /// The percent `step` last gave.
    pub fn percent(&self) -> Option<u8> {
        self.shown
    }

    /// The percent to show at `now`. Without a fresh reading it ramps to
    /// `fallback`, the rider's stored brightness. Calling again at the same
    /// `now` changes nothing.
    pub fn step(&mut self, light: Observation<Light>, curve: &Curve, fallback: u8, now: u64) -> u8 {
        let ticks = match self.at {
            None => {
                self.at = Some(now);
                1
            }
            Some(at) => {
                let ticks = now.saturating_sub(at) / TICK_MS;
                self.at = Some(at + ticks * TICK_MS);
                ticks
            }
        };
        let reading = match light {
            Observation::Fresh { value, .. } => Some(value.0),
            Observation::Stale { .. } | Observation::Unavailable => None,
        };
        for _ in 0..ticks.min(CATCH_UP_TICKS) {
            self.tick(reading, curve, fallback);
        }
        self.shown.unwrap_or(fallback)
    }

    fn tick(&mut self, reading: Option<u16>, curve: &Curve, fallback: u8) {
        let was = self.at_place.place;
        self.at_place = self.at_place.step(reading);
        let place = self.at_place.place;
        let held = match (reading, self.held) {
            (Some(reading), Some(held)) if place != was && was != Place::Unknown => {
                match (was, place) {
                    (_, Place::Tunnel) => {
                        (self.pull, self.crossing) = (Pull::Settled, true);
                        held.min(curve.percent(reading).max(TUNNEL_PERCENT))
                    }
                    (Place::Tunnel, Place::Daylight) => {
                        (self.pull, self.crossing) = (Pull::Settled, true);
                        curve.percent(reading)
                    }
                    _ => self.follow(curve.percent(reading), held, curve),
                }
            }
            (Some(_), Some(held)) if place == Place::Tunnel => held,
            (None, _) => {
                self.pull = Pull::Settled;
                fallback
            }
            (Some(reading), None) => curve.percent(reading),
            (Some(reading), Some(held)) => self.follow(curve.percent(reading), held, curve),
        };
        self.held = reading.map(|_| held);
        let shown = self.shown.unwrap_or(fallback);
        let (rise, fall) = if self.crossing {
            (TUNNEL_RISE_PERCENT, TUNNEL_FALL_PERCENT)
        } else {
            (RISE_PERCENT, FALL_PERCENT)
        };
        let shown = if shown < held {
            shown.saturating_add(rise).min(held)
        } else {
            shown.saturating_sub(fall).max(held)
        };
        self.crossing &= shown != held;
        self.shown = Some(shown);
    }

    /// The held percent after one more tick toward `target`.
    fn follow(&mut self, target: u8, held: u8, curve: &Curve) -> u8 {
        // The ends are reached exactly, and left only by the band.
        let outside =
            target.abs_diff(held) > BAND_PERCENT || (target != held && curve.is_end(target));
        self.pull = match (outside, target > held, self.pull) {
            (false, _, _) => Pull::Settled,
            (true, true, Pull::Brighter(ticks)) => Pull::Brighter(ticks.saturating_add(1)),
            (true, true, _) => Pull::Brighter(1),
            (true, false, Pull::Darker(ticks)) => Pull::Darker(ticks.saturating_add(1)),
            (true, false, _) => Pull::Darker(1),
        };
        let lasted = match self.pull {
            Pull::Brighter(ticks) => ticks > BRIGHTEN_HOLD_TICKS,
            Pull::Darker(ticks) => ticks > DIM_HOLD_TICKS,
            Pull::Settled => false,
        };
        if lasted {
            self.pull = Pull::Settled;
            target
        } else {
            held
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn fresh(raw: u16) -> Observation<Light> {
        Observation::Fresh {
            value: Light(raw),
            received_ms: 0,
        }
    }

    /// Run `seconds` of ticks on `raw`, returning the percent after each.
    fn run(
        backlight: &mut Backlight,
        light: Observation<Light>,
        from_ms: u64,
        seconds: u64,
    ) -> Vec<u8> {
        (1..=seconds * 1_000 / TICK_MS)
            .map(|tick| backlight.step(light, &CURVE, 50, from_ms + tick * TICK_MS))
            .collect()
    }

    /// Settle on `schedule(0)`, then call every `pass_ms` for `seconds`,
    /// reading the light as the companion reports it, three times a second.
    /// Returns the percent after each pass, with its time.
    fn feed(schedule: impl Fn(u64) -> u16, pass_ms: u64, seconds: u64) -> Vec<(u64, u8)> {
        let mut backlight = Backlight::default();
        let settle = 30_000;
        let reading = |ms: u64| schedule(ms.saturating_sub(settle) / 333 * 333);
        run(&mut backlight, fresh(schedule(0)), 0, settle / 1_000);
        (1..=seconds * 1_000 / pass_ms)
            .map(|pass| {
                let now = settle + pass * pass_ms;
                (now, backlight.step(fresh(reading(now)), &CURVE, 50, now))
            })
            .collect()
    }

    fn swing(shown: &[(u64, u8)]) -> u8 {
        let low = shown.iter().map(|&(_, percent)| percent).min().unwrap();
        let high = shown.iter().map(|&(_, percent)| percent).max().unwrap();
        high - low
    }

    /// `dip` for the last `for_ms` of every `every_ms`, else `base`.
    fn pulses(base: u16, dip: u16, every_ms: u64, for_ms: u64) -> impl Fn(u64) -> u16 {
        move |ms| {
            if ms % every_ms >= every_ms - for_ms {
                dip
            } else {
                base
            }
        }
    }

    #[test]
    fn the_curve_is_flat_outside_its_knots_and_straight_between_them() {
        assert_eq!(CURVE.percent(0), 10);
        assert_eq!(CURVE.percent(40), 10);
        assert_eq!(CURVE.percent(55), 17);
        assert_eq!(CURVE.percent(300), 55);
        assert_eq!(CURVE.percent(4_000), 100);
        assert_eq!(CURVE.percent(u16::MAX), 100);
    }

    #[test]
    fn a_lasting_step_down_reaches_the_curve_slowly_and_monotonically() {
        let mut backlight = Backlight::default();
        let bright = run(&mut backlight, fresh(1_500), 0, 20);
        assert_eq!(bright.last(), Some(&85));
        let dim = run(&mut backlight, fresh(200), 20_000, 60);
        assert!(dim.windows(2).all(|pair| pair[1] <= pair[0]), "{dim:?}");
        assert_eq!(dim[..55], [85; 55], "no move inside the hold");
        assert_eq!(dim.last(), Some(&CURVE.percent(200)));
        assert!(dim[79] > 60, "dims slowly: {}", dim[79]);
    }

    #[test]
    fn a_tunnel_dims_part_way_and_its_end_brightens_at_once() {
        let mut backlight = Backlight::default();
        run(&mut backlight, fresh(3_000), 0, 20);
        assert_eq!(backlight.place(), Place::Daylight);
        let day = backlight.percent().unwrap();
        let inside = run(&mut backlight, fresh(45), 20_000, 60);
        assert_eq!(backlight.place(), Place::Tunnel);
        assert_eq!(inside[9], day, "a second of shadow is no tunnel");
        assert_eq!(inside[34], TUNNEL_PERCENT, "{inside:?}");
        assert_eq!(inside.last(), Some(&TUNNEL_PERCENT));
        let out = run(&mut backlight, fresh(3_000), 80_000, 2);
        assert_eq!(backlight.place(), Place::Daylight);
        assert_eq!(out[7], day, "{out:?}");
    }

    #[test]
    fn a_tunnel_s_lamps_do_not_end_it() {
        let shown = feed(pulses(45, 400, 1_000, 330), 40, 30);
        assert!(swing(&shown) <= 2, "{}", swing(&shown));
        let mut backlight = Backlight::default();
        run(&mut backlight, fresh(3_000), 0, 20);
        run(&mut backlight, fresh(45), 20_000, 2);
        for second in 0..60 {
            let at = 22_000 + second * 1_200;
            run(&mut backlight, fresh(45), at, 1);
            backlight.step(fresh(400), &CURVE, 50, at + 1_100);
            backlight.step(fresh(400), &CURVE, 50, at + 1_200);
            assert_eq!(backlight.place(), Place::Tunnel, "{second}");
        }
    }

    #[test]
    fn dark_that_outlasts_a_tunnel_is_night() {
        let mut backlight = Backlight::default();
        run(&mut backlight, fresh(1_500), 0, 20);
        run(&mut backlight, fresh(40), 20_000, 175);
        assert_eq!(backlight.place(), Place::Tunnel);
        run(&mut backlight, fresh(40), 195_000, 30);
        assert_eq!(backlight.place(), Place::Night);
        assert_eq!(backlight.percent(), Some(10));
        run(&mut backlight, fresh(1_500), 225_000, 4);
        assert_eq!(backlight.place(), Place::Night, "headlights pass");
        run(&mut backlight, fresh(1_500), 229_000, 4);
        assert_eq!(backlight.place(), Place::Daylight);
    }

    #[test]
    fn dusk_goes_to_night_without_a_tunnel() {
        let mut backlight = Backlight::default();
        run(&mut backlight, fresh(1_500), 0, 20);
        let mut at = 20_000;
        for light in (40..=600).rev().step_by(10) {
            run(&mut backlight, fresh(light), at, 5);
            at += 5_000;
            assert_ne!(backlight.place(), Place::Tunnel, "{light}");
        }
        run(&mut backlight, fresh(40), at, 10);
        assert_eq!(backlight.place(), Place::Night);
    }

    #[test]
    fn without_a_sensor_the_place_is_unknown() {
        let mut backlight = Backlight::default();
        run(&mut backlight, Observation::Unavailable, 0, 5);
        assert_eq!(backlight.place(), Place::Unknown);
    }

    #[test]
    fn a_lasting_step_up_reaches_the_curve_within_a_few_seconds() {
        let mut backlight = Backlight::default();
        run(&mut backlight, fresh(68), 0, 20);
        let up = run(&mut backlight, fresh(1_500), 20_000, 6);
        assert!(up.windows(2).all(|pair| pair[1] >= pair[0]), "{up:?}");
        assert!(up[..20].iter().all(|&percent| percent == 24), "{up:?}");
        assert_eq!(up[29], 85, "{up:?}");
    }

    #[test]
    fn a_bridge_overhead_never_moves_the_screen() {
        for (base, bridge) in [(1_500, 40), (300, 40), (4_000, 40), (1_500, 300)] {
            for pass_ms in [10, 40, 70, 100] {
                let shown = feed(pulses(base, bridge, 60_000, 900), pass_ms, 60);
                assert!(
                    swing(&shown) <= 2,
                    "{base} {bridge} {pass_ms}: {}",
                    swing(&shown)
                );
            }
        }
    }

    #[test]
    fn a_two_second_bright_spell_never_moves_the_screen() {
        for (base, glare) in [(40, 300), (70, 1_500), (300, 4_000)] {
            let shown = feed(pulses(base, glare, 60_000, 2_000), 40, 20);
            assert!(swing(&shown) <= 2, "{base} {glare}: {}", swing(&shown));
        }
    }

    #[test]
    fn street_lamps_every_four_seconds_at_night_never_move_the_screen() {
        let shown = feed(pulses(40, 300, 4_000, 1_200), 40, 120);
        assert!(swing(&shown) <= 2, "{}", swing(&shown));
    }

    #[test]
    fn shadows_every_two_seconds_in_daylight_never_move_the_screen() {
        let darker = feed(pulses(1_500, 300, 2_000, 600), 40, 120);
        assert!(swing(&darker) <= 2, "{}", swing(&darker));
        let brighter = feed(pulses(300, 1_500, 2_000, 600), 40, 120);
        assert!(swing(&brighter) <= 2, "{}", swing(&brighter));
        let lamps = feed(pulses(40, 70, 2_000, 600), 40, 120);
        assert!(swing(&lamps) <= 2, "{}", swing(&lamps));
    }

    #[test]
    fn noise_around_a_knot_never_moves_the_screen() {
        let mut state = 12_345_u32;
        let mut noise = move |center: u16| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            center - 7 + (state >> 16) as u16 % 15
        };
        for center in [40, 70, 300, 1_500] {
            let mut backlight = Backlight::default();
            run(&mut backlight, fresh(center), 0, 10);
            let shown: Vec<u8> = (1..=6_000)
                .map(|tick| {
                    backlight.step(fresh(noise(center)), &CURVE, 50, 10_000 + tick * TICK_MS)
                })
                .collect();
            let low = shown.iter().min().unwrap();
            let high = shown.iter().max().unwrap();
            assert!(high - low <= 2, "{center}: {low} to {high}");
        }
    }

    #[test]
    fn the_output_never_moves_faster_than_the_ramp() {
        let mut backlight = Backlight::default();
        let mut previous = backlight.step(fresh(68), &CURVE, 50, 0);
        for (index, raw) in [1_500, 68, 4_000, 40, 1_500].into_iter().enumerate() {
            for tick in 1..=100 {
                let now = (index as u64 * 100 + tick) * TICK_MS;
                let shown = backlight.step(fresh(raw), &CURVE, 50, now);
                assert!(
                    shown <= previous + TUNNEL_RISE_PERCENT,
                    "{previous} to {shown}"
                );
                assert!(
                    shown + TUNNEL_FALL_PERCENT >= previous,
                    "{previous} to {shown}"
                );
                previous = shown;
            }
        }
    }

    #[test]
    fn passes_of_any_length_converge_to_the_same_output() {
        let light = |ms: u64| match ms {
            0..=9_999 => 68,
            10_000..=29_999 => 1_500,
            30_000..=50_999 => 300,
            _ => 200,
        };
        let reference = feed(light, 10, 120);
        for pass_ms in [20, 30, 40, 70] {
            let other = feed(light, pass_ms, 120);
            for &(time, percent) in &other {
                if let Some(&(_, expected)) = reference.iter().find(|&&(t, _)| t == time) {
                    assert!(
                        percent.abs_diff(expected) <= RISE_PERCENT,
                        "{pass_ms} at {time}"
                    );
                }
            }
            assert_eq!(other.last().unwrap().1, reference.last().unwrap().1);
        }
    }

    #[test]
    fn calling_again_at_the_same_time_changes_nothing() {
        let mut backlight = Backlight::default();
        run(&mut backlight, fresh(68), 0, 5);
        let first = backlight.step(fresh(1_500), &CURVE, 50, 5_300);
        let state = backlight;
        for _ in 0..3 {
            assert_eq!(backlight.step(fresh(40), &CURVE, 50, 5_300), first);
            assert_eq!(backlight, state);
        }
    }

    #[test]
    fn the_ends_are_reached_exactly() {
        let mut backlight = Backlight::default();
        assert_eq!(run(&mut backlight, fresh(9_000), 0, 10).last(), Some(&100));
        assert_eq!(run(&mut backlight, fresh(0), 10_000, 200).last(), Some(&10));
    }

    #[test]
    fn without_a_fresh_reading_it_returns_to_the_stored_brightness() {
        let mut backlight = Backlight::default();
        assert_eq!(backlight.step(Observation::Unavailable, &CURVE, 50, 0), 50);
        run(&mut backlight, fresh(40), 100, 10);
        let back = run(&mut backlight, Observation::Unavailable, 10_100, 10);
        assert_eq!(back.last(), Some(&50));
        let stale = Observation::Stale {
            value: Light(40),
            received_ms: 0,
        };
        let mut backlight = Backlight::default();
        assert_eq!(run(&mut backlight, stale, 0, 5).last(), Some(&50));
    }

    #[test]
    fn a_long_pause_works_off_a_bounded_number_of_ticks() {
        let mut backlight = Backlight::default();
        backlight.step(fresh(1_500), &CURVE, 50, 0);
        assert_eq!(backlight.step(fresh(1_500), &CURVE, 50, 3_600_000), 85);
    }
}
