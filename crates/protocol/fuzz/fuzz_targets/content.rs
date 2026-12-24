//! What is behind a valid signature. The fuzzer cannot sign, so the target
//! `signed_event` never gets this far.
#![no_main]

use aravan_protocol::{Body, EVENT_SCHEMA_V, EventContent, KINDS, Ticket};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = postcard::from_bytes::<EventContent>(data);
    if let Some((kind, body)) = data.split_first() {
        let kind = KINDS[usize::from(*kind) % KINDS.len()];
        if let Ok(body) = Body::decode(kind, EVENT_SCHEMA_V, body) {
            body.encode().expect("a decoded body encodes");
        }
    }
    if let Ok(link) = std::str::from_utf8(data) {
        let _ = Ticket::from_link(link);
    }
});
