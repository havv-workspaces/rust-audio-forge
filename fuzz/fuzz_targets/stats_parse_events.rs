//! Whatever the body, `/api/events` parsing never panics, and what it accepts is on the
//! allow-list and counted exactly: `cargo +nightly fuzz run stats_parse_events`.
#![no_main]

use audio_forge_stats::{FORMATS, MAX_EVENTS, aggregate, parse_events};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(events) = parse_events(data) else {
        return;
    };
    assert!(events.len() <= MAX_EVENTS);
    for e in &events {
        assert!(FORMATS.contains(&e.src.as_str()) && FORMATS.contains(&e.dst.as_str()));
    }
    let total: u64 = aggregate(&events)
        .iter()
        .map(|c| u64::from(c.ok) + u64::from(c.failed))
        .sum();
    assert_eq!(total, events.len() as u64);
});
