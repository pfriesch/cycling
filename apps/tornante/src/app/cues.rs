//! Tornante's sound palette: a few short cues built from three notes, so each
//! event sounds like the others in its family and unlike the rest.
//!
//! The buzzer plays fixed patterns. Tornante takes the short ones as a ladder of
//! low, middle and high notes by pitch, and the longest one that fits the
//! alert budget as the alarm. Rising runs mean go (start, resume, saved),
//! falling ones mean stop (pause), one note marks a lap and two low notes
//! ask for the charger. A turn steps the way it goes, as on a piano: down
//! for left, up for right, there and back for a U-turn. It sounds once at
//! the turn, and twice with a rest between while the turn is still ahead.
//! A vehicle closing from behind sounds the alarm, then a low, middle or
//! high note by how near it is. The rider can mute cues with `OPTION
//! SOUNDS`; the radar cues are safety cues and always sound. The rider's
//! bell (`super::bell`) and FIND are asked for, so they do too.
use super::bell::Bell;
use device_api::sound::{Pattern, Sound};
use firmware_services::sound::{Beat, SEQUENCE_CAPACITY, Sequence};
use firmware_services::why;
use tornante_domain::ride::course::nav::{Navigation, Way};

/// The longest pattern used as the alarm.
const ALARM_MAX_MS: u16 = 300;
/// A note longer than this is too long for a cue.
const NOTE_MAX_MS: u16 = 150;
/// A cue not started this long after its event is dropped.
const STALE_MS: u64 = 1_000;
/// A bell still waiting behind a radar cue this long after its press is
/// dropped: whom it was for has gone by.
const BELL_STALE_MS: u64 = 2_000;
/// The silence that parts a cue's groups of notes, after the guard.
const REST_MS: u16 = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Start,
    Pause,
    Resume,
    Lap,
    Saved,
    /// Riding on while the ride is still paused.
    StillPaused,
    LowBattery,
    /// One of a workout step's last seconds.
    Countdown,
    /// A workout step began, the workout ended or a test measured FTP.
    Step,
    /// A vehicle appeared behind.
    RadarApproach,
    /// The nearest vehicle is near.
    RadarNear,
    /// The nearest vehicle is close.
    RadarClose,
    /// The nearest vehicle is passing.
    RadarPassing,
    /// The vehicles behind have passed.
    RadarClear,
    /// A ride alert: heart rate, power or cadence left the rider's band.
    BandAlert,
    /// Time to eat and drink.
    Fuel,
    /// News about the weather, the light or the pacer.
    Notice,
    OffCourse,
    /// Back on it, or following it began.
    OnCourse,
    TurnSoon(Way),
    TurnNow(Way),
    /// The end of a followed course.
    Arrived,
    Mark,
    /// The rider rang the bell.
    Bell(Bell),
    /// The phone looks for the device.
    Find,
}

#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) enum Note {
    Low,
    Middle,
    High,
    Alarm,
    /// No note: a silence of `REST_MS`.
    Rest,
}

impl Cue {
    const fn notes(self) -> &'static [Note] {
        use Note::*;
        match self {
            Self::Start => &[Middle, High],
            Self::Resume => &[High],
            Self::Pause => &[High, Middle],
            Self::Lap => &[Middle],
            Self::Saved => &[Low, Middle, High],
            Self::StillPaused => &[Middle, Middle, High],
            // The saved run, topped with a held high note.
            Self::LowBattery => &[Low, Low],
            Self::Countdown => &[Low],
            Self::Step => &[High, High],
            Self::RadarApproach => &[Alarm],
            // The note climbs as the vehicle closes in.
            Self::RadarNear => &[Low],
            Self::RadarClose => &[Middle],
            Self::RadarPassing => &[High],
            // Low to high: the road behind is clear again.
            Self::RadarClear => &[Low, High],
            // Two high notes ask for attention without sounding like an alarm.
            Self::BandAlert => &[High, High],
            // A gentle middle pair, unlike the single lap note.
            Self::Fuel => &[Middle, Middle],
            Self::Notice => &[Middle, Low],
            Self::OffCourse => &[High, Low],
            Self::OnCourse => &[Low, High],
            Self::TurnNow(Way::Left) => &[Middle, Low],
            Self::TurnNow(Way::Right) => &[Low, Middle],
            Self::TurnNow(Way::UTurn) => &[Low, Middle, Low],
            Self::TurnSoon(Way::Left) => &[Middle, Low, Rest, Middle, Low],
            Self::TurnSoon(Way::Right) => &[Low, Middle, Rest, Low, Middle],
            Self::TurnSoon(Way::UTurn) => &[Low, Middle, Low, Rest, Low, Middle, Low],
            // One, then two: long short short, as no other cue is.
            Self::Arrived => &[High, Rest, High, High],
            Self::Mark => &[Middle, Middle, Middle],
            Self::Bell(bell) => bell.notes(),
            Self::Find => &[Alarm, High, Alarm, High],
        }
    }

    /// The cue's name in a trace: `start`, `radar_clear`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Lap => "lap",
            Self::Saved => "saved",
            Self::StillPaused => "still_paused",
            Self::LowBattery => "low_battery",
            Self::Countdown => "countdown",
            Self::Step => "step",
            Self::RadarApproach => "radar_approach",
            Self::RadarNear => "radar_near",
            Self::RadarClose => "radar_close",
            Self::RadarPassing => "radar_passing",
            Self::RadarClear => "radar_clear",
            Self::BandAlert => "band_alert",
            Self::Fuel => "fuel",
            Self::Notice => "notice",
            Self::OffCourse => "off_course",
            Self::OnCourse => "on_course",
            Self::TurnSoon(Way::Left) => "turn_soon_left",
            Self::TurnSoon(Way::Right) => "turn_soon_right",
            Self::TurnSoon(Way::UTurn) => "turn_soon_u_turn",
            Self::TurnNow(Way::Left) => "turn_now_left",
            Self::TurnNow(Way::Right) => "turn_now_right",
            Self::TurnNow(Way::UTurn) => "turn_now_u_turn",
            Self::Arrived => "arrived",
            Self::Mark => "mark",
            Self::Bell(bell) => bell.cue_name(),
            Self::Find => "find",
        }
    }

    /// Sounds even when the rider muted cues, and is never replaced by one.
    pub const fn safety(self) -> bool {
        matches!(
            self,
            Self::RadarApproach | Self::RadarNear | Self::RadarClose | Self::RadarPassing
        )
    }

    /// How near the vehicle a radar cue warns of is; 0 for any other cue.
    const fn nearness(self) -> u8 {
        match self {
            Self::RadarApproach => 1,
            Self::RadarNear => 2,
            Self::RadarClose => 3,
            Self::RadarPassing => 4,
            _ => 0,
        }
    }

    pub(super) const fn navigation(self) -> Option<Navigation> {
        match self {
            Self::OffCourse => Some(Navigation::OffCourse),
            Self::OnCourse => Some(Navigation::OnCourse),
            Self::TurnNow(_) => Some(Navigation::TurnNow),
            Self::TurnSoon(_) => Some(Navigation::TurnSoon),
            Self::Arrived => Some(Navigation::Arrived),
            _ => None,
        }
    }
}

/// The beats a cue plays on this sound, in order. A sound with fewer
/// notes plays what it has: one short pattern stands for every note.
fn resolve(patterns: &[Pattern], cue: Cue) -> heapless::Vec<Beat, SEQUENCE_CAPACITY> {
    let mut short: heapless::Vec<Pattern, 8> = patterns
        .iter()
        .filter(|pattern| pattern.nominal_ms <= NOTE_MAX_MS)
        .take(8)
        .copied()
        .collect();
    short.sort_unstable_by_key(|pattern| pattern.frequency_hz);
    let alarm = patterns
        .iter()
        .filter(|pattern| pattern.nominal_ms <= ALARM_MAX_MS)
        .max_by_key(|pattern| pattern.nominal_ms);
    cue.notes()
        .iter()
        .filter_map(|note| {
            let pattern = match note {
                Note::Low => short.first(),
                Note::Middle => short.get(short.len() / 2),
                Note::High => short.last(),
                Note::Alarm => alarm,
                Note::Rest => return Some(Beat::Rest(REST_MS)),
            };
            pattern.map(|pattern| Beat::Play(pattern.id))
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Played {
    pub cue: Cue,
    pub pattern: u8,
    pub note: u8,
    pub of: u8,
}

/// Navigation cues waiting for the buzzer, the newest of each kind.
#[cfg_attr(not(target_os = "none"), derive(Debug))]
struct Waiting([Option<Cue>; Navigation::BY_URGENCY.len()]);

impl Waiting {
    const fn new() -> Self {
        Self([None; Navigation::BY_URGENCY.len()])
    }

    fn add(&mut self, kind: Navigation, cue: Cue) {
        self.0[kind as usize] = Some(cue);
    }

    /// A cue cut off waits again, unless a newer of its kind already does.
    fn add_cut(&mut self, kind: Navigation, cue: Cue) {
        self.0[kind as usize].get_or_insert(cue);
    }

    fn any(&self) -> bool {
        self.0.iter().any(Option::is_some)
    }

    fn next(&mut self, still_due: impl Fn(Navigation) -> bool) -> Option<Cue> {
        Navigation::BY_URGENCY.into_iter().find_map(|kind| {
            let waited = self.0[kind as usize].take()?;
            let due = still_due(kind);
            if !due {
                why!("cue.no_longer_due", waited);
            }
            due.then_some(waited)
        })
    }
}

pub(super) struct Cues {
    pending: Option<(Cue, u64)>,
    navigation_waiting: Waiting,
    /// The bell the rider asked for, and when.
    bell: Option<(Bell, u64)>,
    /// How near the radar last warned the nearest vehicle is.
    warned: u8,
    playing: Option<Cue>,
    run: Sequence,
    note: u8,
    of: u8,
    played: Option<Played>,
}

impl Default for Cues {
    fn default() -> Self {
        Self::new()
    }
}

state!(Cues {
    pending,
    navigation_waiting,
    bell,
    warned,
    playing,
    run,
    note,
    of,
    played,
});

impl Cues {
    pub(super) const fn new() -> Self {
        Self {
            pending: None,
            navigation_waiting: Waiting::new(),
            bell: None,
            warned: 0,
            playing: None,
            run: Sequence::new(),
            note: 0,
            of: 0,
            played: None,
        }
    }

    /// Sound `cue` soon. A later cue replaces an earlier one, except that
    /// only another alarm replaces a safety alarm, and a navigation cue
    /// waits apart, beside one of each other kind, until no other cue is
    /// waiting or sounding. The rider's bell waits only for a radar cue, and
    /// rings to its end, unless a vehicle appears or comes nearer than the
    /// radar last warned: a warning only repeated gives way to it. `muted`
    /// keeps all but safety alarms quiet.
    pub(super) fn raise(&mut self, cue: Cue, muted: bool, now: u64) {
        let nearer = cue.nearness() > self.warned || cue == Cue::RadarApproach;
        if cue.safety() {
            self.warned = cue.nearness();
        }
        if muted && !cue.safety() {
            why!("cue.muted", cue);
            return;
        }
        if let Some(navigation) = cue.navigation() {
            why!("cue.waits", cue);
            self.navigation_waiting.add(navigation, cue);
            return;
        }
        if let Cue::Bell(bell) = cue {
            why!("cue.bell", bell);
            self.bell = Some((bell, now));
            return;
        }
        if self.belling() {
            if !nearer {
                why!("cue.held_by_bell", cue);
                return;
            }
            self.bell = None;
        }
        let busy = |held: Option<Cue>| held.is_some_and(Cue::safety);
        let alarm_held =
            busy(self.pending.map(|(cue, _)| cue)) || (self.run.is_playing() && busy(self.playing));
        if alarm_held && !cue.safety() {
            why!(
                "cue.held",
                cue,
                pending = self.pending,
                playing = self.playing
            );
            return;
        }
        why!("cue.raised", cue, replaced = self.pending);
        self.pending = Some((cue, now));
    }

    /// A bell waits or rings.
    fn belling(&self) -> bool {
        self.bell.is_some() || (self.run.is_playing() && matches!(self.playing, Some(Cue::Bell(_))))
    }

    /// The bell that waits, once no radar cue sounds.
    fn next_bell(&mut self, now: u64) -> Option<Cue> {
        if self.run.is_playing() && self.playing.is_some_and(Cue::safety) {
            return None;
        }
        let (bell, at) = self.bell.take()?;
        let age = now.saturating_sub(at);
        if age >= BELL_STALE_MS {
            why!("cue.stale", bell, age);
        }
        (age < BELL_STALE_MS).then_some(Cue::Bell(bell))
    }

    pub(super) fn play(
        &mut self,
        sound: &mut impl Sound,
        now: u64,
        still_due: impl Fn(Navigation) -> bool,
    ) {
        let next = match self.pending.take() {
            Some((cue, at)) => {
                let age = now.saturating_sub(at);
                if age >= STALE_MS {
                    why!("cue.stale", cue, age);
                }
                (age < STALE_MS).then_some(cue)
            }
            None => match self.next_bell(now) {
                None if !self.run.is_playing() => self.navigation_waiting.next(&still_due),
                bell => bell,
            },
        };
        if let Some(cue) = next {
            if let Some(cut) = self.playing.filter(|_| self.run.is_playing())
                && let Some(kind) = cut.navigation()
            {
                why!("cue.cut", cut, by = cue);
                self.navigation_waiting.add_cut(kind, cut);
            }
            let beats = resolve(sound.patterns(), cue);
            let notes = beats.iter().filter(|b| matches!(b, Beat::Play(_))).count();
            why!("cue.started", cue, notes);
            self.run.start(&beats, now);
            self.playing = Some(cue);
            self.note = 0;
            self.of = notes as u8;
        }
        let unheard = self.note == 0 && self.run.is_playing();
        if let Some(cue) = self.playing.and_then(Cue::navigation)
            && unheard
            && !still_due(cue)
        {
            why!("cue.no_longer_due", cue);
            self.run.clear();
            self.playing = None;
        }
        if let (Some(pattern), Some(cue)) = (self.run.pump(sound, now), self.playing) {
            self.note += 1;
            self.played = Some(Played {
                cue,
                pattern,
                note: self.note,
                of: self.of,
            });
        }
    }

    /// Stop `cue`, waiting or sounding.
    pub(super) fn quiet(&mut self, cue: Cue) {
        self.pending.take_if(|(pending, _)| *pending == cue);
        if self.playing == Some(cue) {
            self.run.clear();
        }
    }

    /// A cue waits for the buzzer or is still sounding.
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
            || self.bell.is_some()
            || self.navigation_waiting.any()
            || self.run.is_playing()
    }

    pub(super) fn take_played(&mut self) -> Option<Played> {
        self.played.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(id: u8, frequency_hz: u16, nominal_ms: u16) -> Pattern {
        Pattern {
            id,
            frequency_hz,
            nominal_ms,
            guard_ms: 500,
        }
    }

    #[test]
    fn cues_climb_the_short_patterns_by_pitch() {
        // The C606 buzzer's patterns.
        let c606 = [
            pattern(0, 3000, 75),
            pattern(10, 4000, 100),
            pattern(21, 2500, 150),
            pattern(22, 3000, 300),
        ];
        let ids = |cue| {
            let beats = resolve(&c606, cue);
            let ids = beats.iter().filter_map(|beat| match beat {
                Beat::Play(id) => Some(*id),
                Beat::Rest(_) => None,
            });
            ids.collect::<std::vec::Vec<u8>>()
        };
        assert_eq!(ids(Cue::Start), [0, 10]);
        assert_eq!(ids(Cue::Pause), [10, 0]);
        assert_eq!(ids(Cue::Resume), [10]);
        assert_eq!(ids(Cue::Lap), [0]);
        assert_eq!(ids(Cue::Saved), [21, 0, 10]);
        assert_eq!(ids(Cue::LowBattery), [21, 21]);
        assert_eq!(ids(Cue::RadarApproach), [22]);
        assert_eq!(ids(Cue::RadarNear), [21]);
        assert_eq!(ids(Cue::RadarClose), [0]);
        assert_eq!(ids(Cue::RadarPassing), [10]);
        assert_eq!(ids(Cue::RadarClear), [21, 10]);
        assert_eq!(ids(Cue::BandAlert), [10, 10]);
        assert_eq!(ids(Cue::Fuel), [0, 0]);
        assert_eq!(ids(Cue::Notice), [0, 21]);
        assert_eq!(ids(Cue::StillPaused), [0, 0, 10]);
        assert_eq!(ids(Cue::OffCourse), [10, 21]);
        assert_eq!(ids(Cue::OnCourse), [21, 10]);
        assert_eq!(ids(Cue::TurnNow(Way::Left)), [0, 21]);
        assert_eq!(ids(Cue::TurnNow(Way::Right)), [21, 0]);
        assert_eq!(ids(Cue::TurnNow(Way::UTurn)), [21, 0, 21]);
        assert_eq!(ids(Cue::TurnSoon(Way::Left)), [0, 21, 0, 21]);
        assert_eq!(ids(Cue::Arrived), [10, 10, 10]);
        assert_eq!(ids(Cue::Bell(Bell::CarBack)), [22, 22, 22]);
        assert_eq!(ids(Cue::Find), [22, 10, 22, 10]);
        assert_eq!(ids(Cue::Mark), [0, 0, 0]);
        assert_eq!(ids(Cue::Bell(Bell::Ring)), [10, 10]);
        // One pattern stands for every note; none leaves cues silent.
        let single = [pattern(4, 3000, 100)];
        assert_eq!(
            resolve(&single, Cue::Saved).to_vec(),
            [4, 4, 4].map(Beat::Play)
        );
        assert!(resolve(&[], Cue::Start).is_empty());
    }

    /// What the rider tells apart by ear: the bells and the turns, from each
    /// other and from every other cue.
    #[test]
    fn every_bell_and_turn_has_a_rhythm_of_its_own() {
        use Cue::*;
        let told = super::Bell::PHRASES
            .into_iter()
            .map(Bell)
            .chain([Way::Left, Way::Right, Way::UTurn].map(TurnNow))
            .chain([Way::Left, Way::Right, Way::UTurn].map(TurnSoon))
            .chain([Arrived, Find]);
        let others = [
            Start,
            Pause,
            Resume,
            Lap,
            Saved,
            StillPaused,
            LowBattery,
            Countdown,
            Step,
            RadarApproach,
            RadarNear,
            RadarClose,
            RadarPassing,
            RadarClear,
            BandAlert,
            Fuel,
            OffCourse,
            OnCourse,
            Mark,
        ];
        let told: std::vec::Vec<Cue> = told.collect();
        for (at, cue) in told.iter().enumerate() {
            for other in told[at + 1..].iter().chain(&others) {
                assert_ne!(cue.notes(), other.notes(), "{cue:?} sounds as {other:?}");
            }
            assert!(
                cue.notes().len() <= SEQUENCE_CAPACITY,
                "{cue:?} is cut short"
            );
        }
    }

    #[test]
    fn a_bell_rings_out_between_the_radars_beeps_and_yields_to_a_nearer_vehicle() {
        let (mut cues, mut buzzer) = (Cues::default(), GuardedBuzzer { free_at_ms: 0 });
        let mut heard = std::vec::Vec::new();
        for now in (0..6_000).step_by(50) {
            if now % 500 == 0 && now < 3_000 {
                cues.raise(Cue::RadarPassing, false, now);
            }
            if now == 100 {
                cues.raise(Cue::Bell(Bell::Thanks), false, now);
            }
            cues.play(&mut buzzer, now, |_| true);
            heard.extend(cues.take_played().map(|p| (p.cue, p.note)));
        }
        let rung = [1, 2, 3].map(|note| (Cue::Bell(Bell::Thanks), note));
        assert_eq!(heard[0], (Cue::RadarPassing, 1));
        assert_eq!(heard[1..4], rung, "whole, and next");

        let mut cut = Cues::default();
        cut.raise(Cue::Bell(Bell::CoffeeStop), false, 0);
        cut.play(&mut Open, 0, |_| true);
        cut.raise(Cue::RadarApproach, false, 100);
        cut.play(&mut Open, 500, |_| true);
        assert_eq!(cut.playing, Some(Cue::RadarApproach));
        // The same vehicle closing in cuts each bell rung meanwhile.
        for nearer in [Cue::RadarNear, Cue::RadarClose, Cue::RadarPassing] {
            cut.quiet(cut.playing.unwrap());
            cut.raise(Cue::Bell(Bell::CoffeeStop), false, 500);
            cut.play(&mut Open, 500, |_| true);
            assert_eq!(cut.playing, Some(Cue::Bell(Bell::CoffeeStop)));
            cut.raise(nearer, false, 600);
            cut.play(&mut Open, 600, |_| true);
            assert_eq!(cut.playing, Some(nearer));
        }
    }

    #[test]
    fn a_bell_cuts_a_turn_cue_which_sounds_again_after_it() {
        let mut cues = Cues::default();
        cues.raise(Cue::TurnSoon(Way::Left), false, 0);
        cues.play(&mut Open, 0, |_| true);
        cues.raise(Cue::Bell(Bell::Ring), false, 100);
        assert_eq!(
            heard(&mut cues, 8_000, |_| true),
            [Cue::Bell(Bell::Ring), Cue::TurnSoon(Way::Left)]
        );
    }

    struct Open;

    impl Sound for Open {
        fn patterns(&self) -> &'static [Pattern] {
            const C606: [Pattern; 3] = [
                Pattern {
                    id: 0,
                    frequency_hz: 3000,
                    nominal_ms: 75,
                    guard_ms: 500,
                },
                Pattern {
                    id: 10,
                    frequency_hz: 4000,
                    nominal_ms: 100,
                    guard_ms: 500,
                },
                Pattern {
                    id: 21,
                    frequency_hz: 2500,
                    nominal_ms: 150,
                    guard_ms: 500,
                },
            ];
            &C606
        }
        fn snapshot(&self) -> device_api::sound::Snapshot {
            unreachable!("cues never read the buzzer's state")
        }
        fn play(&mut self, _: u8, _: u64) -> Result<(), device_api::observation::Error> {
            Ok(())
        }
        fn stop(&mut self, _: u64) -> Result<(), device_api::observation::Error> {
            Ok(())
        }
    }

    #[test]
    fn each_note_played_names_its_cue_and_its_place_in_it() {
        let mut cues = Cues::default();
        let mut heard = std::vec::Vec::new();
        cues.raise(Cue::Start, false, 0);
        for now in [0, 500, 1000] {
            cues.play(&mut Open, now, |_| true);
            heard.extend(cues.take_played());
        }
        cues.raise(Cue::Saved, false, 1000);
        cues.play(&mut Open, 1000, |_| true);
        heard.extend(cues.take_played());
        cues.raise(Cue::Lap, false, 1500);
        cues.play(&mut Open, 1500, |_| true);
        heard.extend(cues.take_played());
        let played = |cue, pattern, note, of| Played {
            cue,
            pattern,
            note,
            of,
        };
        assert_eq!(
            heard,
            [
                played(Cue::Start, 0, 1, 2),
                played(Cue::Start, 10, 2, 2),
                played(Cue::Saved, 21, 1, 3),
                played(Cue::Lap, 0, 1, 1),
            ]
        );
        assert_eq!(Cue::RadarClear.name(), "radar_clear");
    }

    #[test]
    fn muted_cues_stay_quiet_but_alarms_sound_and_win() {
        let mut cues = Cues::default();
        cues.raise(Cue::Lap, true, 0);
        assert_eq!(cues.pending, None);
        cues.raise(Cue::RadarApproach, true, 0);
        cues.raise(Cue::Lap, false, 10);
        assert_eq!(cues.pending, Some((Cue::RadarApproach, 0)));
        let mut later = Cues::default();
        later.raise(Cue::Lap, false, 0);
        later.raise(Cue::Saved, false, 10);
        assert_eq!(later.pending, Some((Cue::Saved, 10)));
    }

    fn heard(
        cues: &mut Cues,
        until: u64,
        still_due: impl Fn(Navigation) -> bool,
    ) -> std::vec::Vec<Cue> {
        let mut heard = std::vec::Vec::new();
        for now in (0..until).step_by(50) {
            cues.play(&mut Open, now, &still_due);
            heard.extend(cues.take_played().filter(|p| p.note == 1).map(|p| p.cue));
        }
        heard
    }

    #[test]
    fn a_navigation_cue_under_a_radar_alarm_plays_once_the_alarm_ends() {
        let mut cues = Cues::default();
        cues.raise(Cue::RadarApproach, false, 0);
        cues.raise(Cue::TurnNow(Way::Left), false, 0);
        cues.raise(Cue::RadarPassing, false, 0);
        assert_eq!(
            heard(&mut cues, 5_000, |_| true),
            [Cue::RadarPassing, Cue::TurnNow(Way::Left)]
        );
        let mut later = Cues::default();
        later.raise(Cue::OffCourse, false, 0);
        later.raise(Cue::RadarClear, false, 0);
        assert_eq!(
            heard(&mut later, 5_000, |_| true),
            [Cue::RadarClear, Cue::OffCourse]
        );
    }

    #[test]
    fn a_held_back_navigation_cue_that_no_longer_holds_is_dropped() {
        let mut cues = Cues::default();
        cues.raise(Cue::RadarApproach, false, 0);
        cues.raise(Cue::TurnNow(Way::Left), false, 0);
        assert_eq!(
            heard(&mut cues, 5_000, |cue| cue != Navigation::TurnNow),
            [Cue::RadarApproach]
        );
        let mut muted = Cues::default();
        muted.raise(Cue::TurnNow(Way::Left), true, 0);
        assert!(heard(&mut muted, 1_000, |_| true).is_empty());
    }

    struct GuardedBuzzer {
        free_at_ms: u64,
    }

    impl Sound for GuardedBuzzer {
        fn patterns(&self) -> &'static [Pattern] {
            Open.patterns()
        }
        fn snapshot(&self) -> device_api::sound::Snapshot {
            unreachable!("cues never read the buzzer's state")
        }
        fn play(&mut self, id: u8, now: u64) -> Result<(), device_api::observation::Error> {
            if now < self.free_at_ms {
                return Err(device_api::observation::Error::Unavailable);
            }
            let guard = self
                .patterns()
                .iter()
                .find(|p| p.id == id)
                .map_or(0, |p| p.guard_ms);
            self.free_at_ms = now + u64::from(guard);
            Ok(())
        }
        fn stop(&mut self, _: u64) -> Result<(), device_api::observation::Error> {
            Ok(())
        }
    }

    #[test]
    fn a_navigation_cue_cut_off_by_the_next_radar_beep_plays_after_it() {
        let (mut cues, mut buzzer) = (Cues::default(), GuardedBuzzer { free_at_ms: 0 });
        let mut heard = std::vec::Vec::new();
        for now in (0..4_000).step_by(50) {
            if now % 400 == 0 && now < 1_200 {
                cues.raise(Cue::RadarPassing, false, now);
            }
            if now == 100 {
                cues.raise(Cue::OffCourse, false, now);
            }
            cues.play(&mut buzzer, now, |_| true);
            heard.extend(cues.take_played().filter(|p| p.note == 1).map(|p| p.cue));
        }
        assert_eq!(heard.last(), Some(&Cue::OffCourse), "{heard:?}");
    }

    #[test]
    fn a_turn_now_whose_turn_passes_before_the_buzzer_takes_it_never_sounds() {
        let (mut cues, mut buzzer) = (Cues::default(), GuardedBuzzer { free_at_ms: 0 });
        let mut heard = std::vec::Vec::new();
        for now in (0..2_000).step_by(50) {
            if now == 0 {
                cues.raise(Cue::RadarPassing, false, now);
            }
            if now == 50 {
                cues.raise(Cue::TurnNow(Way::Left), false, now);
            }
            cues.play(&mut buzzer, now, |_| now < 100);
            heard.extend(cues.take_played().filter(|p| p.note == 1).map(|p| p.cue));
        }
        assert_eq!(heard, [Cue::RadarPassing]);
    }

    #[test]
    fn navigation_cues_waiting_together_each_play_off_course_first() {
        let mut cues = Cues::default();
        cues.raise(Cue::RadarClear, false, 0);
        cues.raise(Cue::OnCourse, false, 0);
        cues.raise(Cue::TurnSoon(Way::Right), false, 0);
        assert_eq!(
            heard(&mut cues, 8_000, |_| true),
            [Cue::RadarClear, Cue::OnCourse, Cue::TurnSoon(Way::Right)]
        );
        let mut more = Cues::default();
        more.raise(Cue::RadarApproach, false, 0);
        for cue in [
            Cue::Arrived,
            Cue::TurnSoon(Way::Right),
            Cue::TurnNow(Way::Left),
            Cue::OnCourse,
            Cue::OffCourse,
        ] {
            more.raise(cue, false, 0);
        }
        assert_eq!(
            heard(&mut more, 10_000, |_| true),
            [
                Cue::RadarApproach,
                Cue::OffCourse,
                Cue::OnCourse,
                Cue::TurnNow(Way::Left),
                Cue::TurnSoon(Way::Right),
                Cue::Arrived
            ]
        );
    }

    #[test]
    fn the_arrival_chime_waits_for_a_lap_raised_with_it_and_for_an_alarm() {
        let mut cues = Cues::default();
        cues.raise(Cue::Arrived, false, 0);
        cues.raise(Cue::Lap, false, 0);
        assert_eq!(heard(&mut cues, 2_000, |_| true), [Cue::Lap, Cue::Arrived]);
        let mut alarmed = Cues::default();
        alarmed.raise(Cue::Arrived, false, 0);
        alarmed.raise(Cue::RadarApproach, false, 0);
        alarmed.raise(Cue::Lap, false, 0);
        assert_eq!(
            heard(&mut alarmed, 2_000, |_| true),
            [Cue::RadarApproach, Cue::Arrived]
        );
        let mut late = Cues::default();
        late.raise(Cue::RadarApproach, false, 0);
        late.raise(Cue::Arrived, false, 0);
        assert_eq!(
            heard(&mut late, 2_000, |cue| cue != Navigation::Arrived),
            [Cue::RadarApproach]
        );
    }

    struct Course {
        nav: tornante_domain::ride::course::nav::Navigator,
        cues: Cues,
        buzzer: GuardedBuzzer,
        heard: std::vec::Vec<(u64, Cue)>,
    }

    impl Course {
        fn joined(buzzer_free_at_ms: u64) -> Self {
            let mut course = Self {
                nav: Default::default(),
                cues: Cues::default(),
                buzzer: GuardedBuzzer {
                    free_at_ms: buzzer_free_at_ms,
                },
                heard: std::vec::Vec::new(),
            };
            let fix = Self::fix(0, 0.0, false);
            course
                .nav
                .step(Observed::Joined(fix), &[], |_| (0.0, 100.0));
            course
        }

        fn fix(
            now: u64,
            off_m: f32,
            paused: bool,
        ) -> tornante_domain::ride::course::nav::MatchedFix {
            tornante_domain::ride::course::nav::MatchedFix {
                taken_loop_ms: now,
                along_mm: 100_000,
                to_end_mm: 10_000_000,
                off_m,
                here: (off_m, 100.0),
                forward: true,
                speed_mm_s: Some(4_000),
                paused,
            }
        }

        fn ride(&mut self, from_ms: u64, to_ms: u64, off_m: f32, paused: bool) {
            for now in (from_ms..to_ms).step_by(50) {
                if (now - from_ms).is_multiple_of(1_000) {
                    let fix = Observed::Fix(Self::fix(now, off_m, paused));
                    let event = self.nav.step(fix, &[], |_| (0.0, 100.0));
                    if let Some(Event::OffCourse | Event::StillOff) = event {
                        self.cues.raise(Cue::OffCourse, false, now);
                    }
                }
                let nav = &self.nav;
                self.cues
                    .play(&mut self.buzzer, now, |cue| nav.still_due(cue, &[], now));
                let first = self.cues.take_played().filter(|p| p.note == 1);
                self.heard.extend(first.map(|p| (now, p.cue)));
            }
        }
    }

    use tornante_domain::ride::course::nav::{Event, Observed};

    #[test]
    fn an_off_course_waiting_for_the_buzzer_when_the_ride_pauses_never_sounds() {
        let mut course = Course::joined(6_800);
        course.ride(1_000, 6_200, 44.0, false);
        course.ride(6_200, 60_000, 44.0, true);
        assert_eq!(course.heard, []);
    }

    #[test]
    fn off_course_sounds_again_once_the_paused_ride_resumes() {
        let mut course = Course::joined(6_800);
        course.ride(1_000, 6_200, 44.0, false);
        course.ride(6_200, 10_000, 44.0, true);
        course.ride(10_000, 30_000, 44.0, false);
        assert_eq!(course.heard, [(21_000, Cue::OffCourse)], "reminded");
        course.ride(30_000, 32_000, 0.0, false);
        course.ride(32_000, 40_000, 44.0, false);
        assert_eq!(course.heard[1..], [(37_000, Cue::OffCourse)], "left again");
    }
}
