#![no_main]

use aravan_protocol::SignedEvent;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(event) = SignedEvent::from_bytes(data) {
        let _ = event.verify();
    }
});
