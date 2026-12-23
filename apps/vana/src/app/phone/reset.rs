//! Factory reset from the companion app. It uses the device's own confirmed
//! full-scope wipe, which refuses while unsynced rides would be lost.

use super::Runtime;
use core::fmt::Write;
use device_api::server::{Method, Request};
use firmware_services::http::query_value;

impl Runtime {
    pub(super) fn route_reset(&mut self, request: &Request) {
        let id = request.id;
        if request.method != Method::Post {
            return self.reply(id, 405, None);
        }
        if query_value(&request.query, "confirm") != Some("1") {
            return self.reply(id, 400, Some(r#"{"error":"confirm"}"#));
        }
        let mut output = heapless::String::<16>::new();
        let _ = write!(&mut output, "");
        match self.format_command("CONFIRM", &mut output) {
            "ACCEPTED" => self.reply(id, 202, Some(r#"{"reset":"accepted"}"#)),
            "UNSYNCED" => self.reply(id, 409, Some(r#"{"error":"unsynced"}"#)),
            _ => self.reply(id, 409, Some(r#"{"error":"state"}"#)),
        }
    }
}
