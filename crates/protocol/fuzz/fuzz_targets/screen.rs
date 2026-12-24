#![no_main]

use aravan_protocol::{Shot, Viewing};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Some(shot) = Shot::decode(data) {
        assert!(!shot.video.is_empty());
    }
    let _ = Viewing::decode(data);
});
