#![no_main]

use aravan_protocol::SyncMsg;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = SyncMsg::decode(data);
});
