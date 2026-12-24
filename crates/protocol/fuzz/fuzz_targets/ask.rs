#![no_main]

use aravan_protocol::{Ask, BlobHash, Pieces, Stock};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = Ask::decode(data);
    if let Some(stock) = Stock::decode(data) {
        let _ = stock.has(1);
        let _ = Pieces::check(BlobHash([0; 32]), stock.size, data);
    }
});
