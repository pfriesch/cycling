//! The bells the phone can ring.
use super::{Request, Runtime, query_value};
use crate::app::Bell;

impl Runtime {
    /// `POST /api/bell?say=thanks` rings that bell; without `say`, the plain
    /// one.
    pub(super) fn ring_from_phone(&mut self, request: &Request, now: u64) {
        let bell = match query_value(&request.query, "say") {
            Some(word) => Bell::named(word),
            None => Some(Bell::Ring),
        };
        let Some(bell) = bell else {
            return self.reply(request.id, 400, Some(r#"{"error":"say"}"#));
        };
        self.ring_bell(bell, now);
        self.reply(request.id, 204, None);
    }
}
