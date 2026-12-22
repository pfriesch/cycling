//! The rider's bell.
use super::Runtime;
use super::cues::Cue;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bell {
    Ring,
}

impl Runtime {
    /// Ring now, whatever `OPTION SOUNDS` says: the rider asked for it.
    pub fn ring_bell(&mut self, bell: Bell, now: u64) {
        self.cue(Cue::Bell(bell), now);
    }
}
