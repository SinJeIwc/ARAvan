#![no_main]

use aravan_protocol::{DeviceLink, JoinReply, JoinRequest};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = JoinRequest::decode(data);
    let _ = JoinReply::decode(data);
    if let Ok(link) = std::str::from_utf8(data) {
        let _ = DeviceLink::from_link(link);
    }
});
