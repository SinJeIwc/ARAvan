//! What is behind a valid signature. The fuzzer cannot sign, so the target
//! `signed_event` never gets this far.
#![no_main]

use aravan_protocol::{Body, EVENT_SCHEMA_V, EventContent, EventId, KINDS, SALT_BYTES, Ticket};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = postcard::from_bytes::<EventContent>(data);
    if let Some((kind, body)) = data.split_first() {
        let kind = KINDS[usize::from(*kind) % KINDS.len()];
        let target = body.first_chunk().map(|id| EventId(*id));
        for target in [None, target] {
            if let Ok(body) = Body::open(kind, EVENT_SCHEMA_V, target, Some(body)) {
                body.seal([0; SALT_BYTES]).expect("an opened body can be sealed");
            }
        }
    }
    if let Ok(link) = std::str::from_utf8(data) {
        let _ = Ticket::from_link(link);
    }
});
