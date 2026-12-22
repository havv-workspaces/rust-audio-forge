// helpers outside `#[test]` functions are not covered by the in-tests allowance
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use audio_forge_core::{AudioError, OggOpus, probe};
use std::io::Cursor;

struct Page {
    flags: u8,
    granule: u64,
    body: Vec<u8>,
}

fn pages(mut bytes: &[u8]) -> Vec<Page> {
    let mut out = Vec::new();
    while !bytes.is_empty() {
        assert_eq!(&bytes[..4], b"OggS");
        let segments = usize::from(bytes[26]);
        let len: usize = bytes[27..27 + segments]
            .iter()
            .map(|&s| usize::from(s))
            .sum();
        let start = 27 + segments;
        out.push(Page {
            flags: bytes[5],
            granule: u64::from_le_bytes(bytes[6..14].try_into().unwrap()),
            body: bytes[start..start + len].to_vec(),
        });
        bytes = &bytes[start + len..];
    }
    out
}

fn mux(packets: usize) -> Vec<u8> {
    let mut m = OggOpus::new(2, 312, 44_100);
    let mut out = Vec::new();
    for _ in 0..packets {
        out.extend(m.push(&[0xfc; 400], 960).unwrap());
    }
    out.extend(m.finish().unwrap());
    out
}

#[test]
fn ogg_stream_has_headers_granules_and_an_end() {
    let file = mux(400);
    let p = pages(&file);
    assert!(p[0].body.starts_with(b"OpusHead"));
    assert_eq!(p[0].flags, 0x02, "beginning of stream");
    assert_eq!(p[0].body[9], 2, "channels");
    assert_eq!(p[0].body[10..12], 312u16.to_le_bytes());
    assert_eq!(p[0].body[12..16], 44_100u32.to_le_bytes());
    assert!(p[1].body.starts_with(b"OpusTags"));
    assert_eq!((p[0].granule, p[1].granule), (0, 0));
    assert!(p.len() > 3, "audio is split over pages");
    assert_eq!(p.last().unwrap().flags & 0x04, 0x04, "end of stream");
    assert_eq!(p.last().unwrap().granule, 312 + 400 * 960);
}

#[test]
fn ogg_opus_probes_as_opus_for_the_browser() {
    let info = probe(Box::new(Cursor::new(mux(50)))).unwrap();
    assert_eq!(
        (info.container.as_str(), info.codec.as_str(), info.external),
        ("ogg", "opus", true)
    );
    assert_eq!(info.channels, 2);
}

#[test]
fn a_stream_without_packets_is_encode_failed() {
    assert_eq!(
        OggOpus::new(1, 312, 48_000).finish().err(),
        Some(AudioError::EncodeFailed)
    );
}
