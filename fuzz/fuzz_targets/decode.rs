//! Any bytes must be refused or decoded, never crash: `cargo +nightly fuzz run decode`.
#![no_main]

use audio_forge_core::Source;
use libfuzzer_sys::fuzz_target;
use std::io::Cursor;

fuzz_target!(|data: &[u8]| {
    let Ok(mut source) = Source::open(Box::new(Cursor::new(data.to_vec()))) else {
        return;
    };
    // a bound, for inputs that decode to far more than they hold
    let external = source.info().external;
    for _ in 0..10_000 {
        let more = if external {
            matches!(source.next_packet(), Ok(Some(_)))
        } else {
            matches!(source.next_pcm(), Ok(Some(_)))
        };
        if !more {
            break;
        }
    }
});
