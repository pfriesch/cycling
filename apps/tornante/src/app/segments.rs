//! The segments the rider races (`ride::segment`): read from FILES after
//! boot, one a pass, and chased through a ride's fixes. The ride pages show
//! the race (`climb_page` turns to it); a rider on another page gets a toast
//! as it starts and ends.
use super::Runtime;
use super::cues::Cue;
use crate::screens::ride::{self, RidePage};
use crate::screens::workout::Page;
use core::fmt::Write;
use device_api::bulk::ReadWrite;
use firmware_services::why;
use tornante_domain::kept::{StoreError, segments};
use tornante_domain::ride::current::Outing;
use tornante_domain::ride::segment::{Chase, Event, Segments, Stage, Terrain};
use tornante_draw::chrome::Tone;
use tornante_draw::text::Text;

const READ_RETRY_MS: u64 = 5_000;

pub(super) struct Race {
    /// The segments, in the block the device attaches; without it there is
    /// no race.
    segments: Option<&'static mut Segments>,
    /// Every segment kept was read.
    read: bool,
    retry_at: u64,
    chase: Chase,
    /// The ride the chase follows.
    outing: Option<Outing>,
}

impl Race {
    pub(super) const fn new() -> Self {
        Self {
            segments: None,
            read: false,
            retry_at: 0,
            chase: Chase::new(),
            outing: None,
        }
    }

    #[cfg(not(target_os = "none"))]
    pub(super) const fn stage(&self) -> Stage {
        self.chase.stage()
    }

    /// The segment near, under way or just finished, by its place.
    pub(super) const fn index(&self) -> Option<u8> {
        match self.chase.stage() {
            Stage::Away => None,
            Stage::Near { index, .. } | Stage::On { index, .. } | Stage::Done { index, .. } => {
                Some(index)
            }
        }
    }

    /// What kind of road that segment is, which picks its page's layout.
    pub(super) fn terrain(&self) -> Option<Terrain> {
        let index = usize::from(self.index()?);
        Some(self.segments.as_deref()?.get(index)?.terrain())
    }

    pub(super) const fn shows(&self) -> bool {
        self.index().is_some()
    }

    pub(super) fn shown(&self, now: u64) -> Option<ride::Race<'_>> {
        let segments = self.segments.as_deref()?;
        let shown = self.chase.shown(segments, now)?;
        Some(ride::Race {
            segment: segments.get(usize::from(shown.index))?,
            leg: shown.leg,
        })
    }

    /// Read every segment still unread, before the phone lists or changes
    /// them. A change forgets the race: places in the list move.
    pub(super) fn ready(&mut self, media: &mut impl ReadWrite) -> Option<&mut Segments> {
        let segments = self.segments.as_deref_mut()?;
        while !self.read {
            self.read = !segments::load_next(media, segments).ok()?;
        }
        Some(segments)
    }

    pub(super) fn changed(&mut self) {
        self.chase.reset();
    }
}

impl Runtime {
    /// Give the segments their working memory; without it there are none.
    pub fn attach_segments(&mut self, segments: &'static mut Segments) {
        self.race.segments = Some(segments);
    }

    pub(super) fn service_segments(&mut self, media: &mut impl ReadWrite, now: u64) {
        if self.race.read || now < self.race.retry_at || !self.ride.bulk().status().usable() {
            return;
        }
        let Some(segments) = self.race.segments.as_deref_mut() else {
            return;
        };
        match segments::load_next(media, segments) {
            Ok(more) => self.race.read = !more,
            // Another version's stay unread: `ready` then refuses every change.
            Err(StoreError::Foreign) => self.race.retry_at = u64::MAX,
            Err(_) => self.race.retry_at = now + READ_RETRY_MS,
        }
    }

    /// Take the ride's position, and say what it means for a segment.
    pub(super) fn race_segments(&mut self, now: u64) {
        let outing = self.ride.outing();
        let race = &mut self.race;
        if outing != race.outing {
            race.outing = outing;
            race.chase.reset();
        }
        let Some(segments) = race.segments.as_deref_mut().filter(|_| outing.is_some()) else {
            return;
        };
        let fix =
            (self.readings.reported).map(|reported| (reported.location_e7, reported.taken_loop_ms));
        let Some(event) = race.chase.observe(segments, fix, now) else {
            return;
        };
        race.chase.keep_best(segments);
        let runs_on = race.chase.runs_on();
        why!("segment", event);
        let on_page = self.navigation.page() == Page::Ride
            && self.navigation.ride_page() == RidePage::Segment;
        let mut text = Text::<24>::new();
        let (cue, tone) = match event {
            Event::Near => {
                self.display.redraw();
                return;
            }
            Event::Started => {
                let _ = text.push_str("SEGMENT STARTED");
                (Some(Cue::Step), Tone::Info)
            }
            Event::Finished(result) => {
                let mut time = Text::<12>::new();
                ride::clock(&mut time, result.seconds());
                let best = result.best();
                let _ = write!(
                    text,
                    "{} {}",
                    if best { "SEGMENT PR" } else { "SEGMENT" },
                    time.as_str()
                );
                let tone = if best { Tone::Good } else { Tone::Info };
                (Some(Cue::Arrived), tone)
            }
            Event::Left => {
                let _ = text.push_str("OFF THE SEGMENT");
                (None, Tone::Warn)
            }
        };
        if let Some(cue) = cue {
            self.cue(cue, now);
        }
        // A lap that starts the next takes its result off the page.
        if !on_page || runs_on || matches!(event, Event::Left) {
            self.navigation.toast(text.as_str(), tone, now);
        }
        self.display.redraw();
    }
}
