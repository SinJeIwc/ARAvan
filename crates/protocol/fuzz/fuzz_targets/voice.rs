#![no_main]

use aravan_protocol::Voice;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Some(voice) = Voice::decode(data) {
        assert!(!voice.frames.is_empty());
    }
});
