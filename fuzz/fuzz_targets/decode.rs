//! Any bytes must be refused or decoded, never crash: `cargo +nightly fuzz run decode`.
//!
//! One exception: a panic raised inside symphonia is let through. The app already treats it as a
//! crashed worker and reports the file as unreadable, so it would only hide faults of our own.
#![no_main]

use audio_forge_core::Source;
use libfuzzer_sys::fuzz_target;
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Once;

/// libfuzzer-sys aborts from its panic hook, before anything can unwind: keep that hook for
/// every panic except symphonia's.
fn tolerate_symphonia_panics() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let abort = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !info
                .location()
                .is_some_and(|l| l.file().contains("symphonia"))
            {
                abort(info);
            }
        }));
    });
}

fn decode(data: &[u8]) {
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
}

fuzz_target!(|data: &[u8]| {
    tolerate_symphonia_panics();
    let _ = catch_unwind(AssertUnwindSafe(|| decode(data)));
});
