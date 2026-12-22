//! Fixtures built in code, so the repo carries no binary files.
#![allow(dead_code)]

/// A RIFF/WAVE header for 16-bit PCM that declares `data_len` bytes of samples.
pub fn wav_header(rate: u32, channels: u16, data_len: u32) -> Vec<u8> {
    let block = channels * 2;
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&data_len.saturating_add(36).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&channels.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
    v.extend_from_slice(&block.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    v
}

/// A 440 Hz sine at half scale, 16-bit.
pub fn wav(rate: u32, channels: u16, secs: f64) -> Vec<u8> {
    let frames = (f64::from(rate) * secs) as u32;
    let mut v = wav_header(rate, channels, frames * u32::from(channels) * 2);
    for i in 0..frames {
        let t = f64::from(i) / f64::from(rate);
        let s = ((t * 440.0 * std::f64::consts::TAU).sin() * 16000.0) as i16;
        for _ in 0..channels {
            v.extend_from_slice(&s.to_le_bytes());
        }
    }
    v
}

fn bx(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    v.extend_from_slice(name);
    v.extend_from_slice(body);
    v
}

fn full(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = vec![0; 4];
    v.extend_from_slice(body);
    bx(name, &v)
}

/// The smallest mp4 with one video track and no audio track.
pub fn video_only_mp4() -> Vec<u8> {
    let be = |n: u32| n.to_be_bytes();
    let mvhd = full(
        b"mvhd",
        &[&be(0)[..], &be(0), &be(1000), &be(1000), &[0; 80]].concat(),
    );
    let tkhd = full(
        b"tkhd",
        &[&be(0)[..], &be(0), &be(1), &be(0), &be(1000), &[0; 60]].concat(),
    );
    let mdhd = full(
        b"mdhd",
        &[
            &be(0)[..],
            &be(0),
            &be(1000),
            &be(1000),
            &[0x55, 0xc4, 0, 0],
        ]
        .concat(),
    );
    let hdlr = full(b"hdlr", &[&be(0)[..], b"vide", &[0; 12], b"v\0"].concat());
    let empty = |n: &[u8; 4]| full(n, &be(0));
    let stsz = full(b"stsz", &[&be(0)[..], &be(0)].concat());
    let stsd = full(b"stsd", &[&be(1)[..], &bx(b"avc1", &[0; 78])].concat());
    let stbl = bx(
        b"stbl",
        &[stsd, empty(b"stts"), empty(b"stsc"), stsz, empty(b"stco")].concat(),
    );
    let vmhd = full(b"vmhd", &[0; 8]);
    let minf = bx(b"minf", &[vmhd, stbl].concat());
    let mdia = bx(b"mdia", &[mdhd, hdlr, minf].concat());
    let trak = bx(b"trak", &[tkhd, mdia].concat());
    let moov = bx(b"moov", &[mvhd, trak].concat());
    [
        bx(b"ftyp", b"isom\0\0\x02\0isommp41"),
        moov,
        bx(b"mdat", &[0; 8]),
    ]
    .concat()
}

/// An mp4 with one AAC track and no sample data. `asc` is the AudioSpecificConfig; the sample
/// entry's own channel count is ignored by symphonia.
pub fn aac_mp4(asc: [u8; 2], mdhd_duration: u32) -> Vec<u8> {
    aac_mp4_with(asc, mdhd_duration, &[])
}

/// The same as a fragmented file (as `MediaRecorder` writes): `mvex` says the samples follow in fragments.
pub fn fragmented_aac_mp4(mdhd_duration: u32) -> Vec<u8> {
    let trex = [1u32, 1, 0, 0, 0].map(u32::to_be_bytes).concat();
    aac_mp4_with(
        [0x12, 0x10],
        mdhd_duration,
        &bx(b"mvex", &full(b"trex", &trex)),
    )
}

fn aac_mp4_with(asc: [u8; 2], mdhd_duration: u32, extra: &[u8]) -> Vec<u8> {
    let be = |n: u32| n.to_be_bytes();
    let dsi = [&[0x05, 2][..], &asc].concat();
    let dcd = [
        &[0x04, 13 + dsi.len() as u8, 0x40, 0x15][..],
        &[0; 11],
        &dsi,
    ]
    .concat();
    let es = [
        &[0x03, 3 + dcd.len() as u8 + 3, 0, 0, 0][..],
        &dcd,
        &[0x06, 1, 2],
    ]
    .concat();
    let esds = full(b"esds", &es);
    // reserved(6) data_ref(2) version/rev/vendor(8) channels(2) size(2) compid/packet(4) rate(4)
    let entry = [
        &[0, 0, 0, 0, 0, 0, 0, 1][..],
        &[0; 8],
        &[0, 2, 0, 16, 0, 0, 0, 0],
        &be(44_100 << 16),
        &esds,
    ]
    .concat();
    let stsd = full(b"stsd", &[&be(1)[..], &bx(b"mp4a", &entry)].concat());
    audio_mp4(stsd, mdhd_duration, extra)
}

/// A file of one audio track described by `stsd`, with no sample data.
fn audio_mp4(stsd: Vec<u8>, mdhd_duration: u32, extra: &[u8]) -> Vec<u8> {
    let be = |n: u32| n.to_be_bytes();
    let empty = |n: &[u8; 4]| full(n, &be(0));
    let stsz = full(b"stsz", &[&be(0)[..], &be(0)].concat());
    let stbl = bx(
        b"stbl",
        &[stsd, empty(b"stts"), empty(b"stsc"), stsz, empty(b"stco")].concat(),
    );
    let mvhd = full(
        b"mvhd",
        &[
            &be(0)[..],
            &be(0),
            &be(44_100),
            &be(mdhd_duration),
            &[0; 80],
        ]
        .concat(),
    );
    let tkhd = full(
        b"tkhd",
        &[
            &be(0)[..],
            &be(0),
            &be(1),
            &be(0),
            &be(mdhd_duration),
            &[0; 60],
        ]
        .concat(),
    );
    let mdhd = full(
        b"mdhd",
        &[
            &be(0)[..],
            &be(0),
            &be(44_100),
            &be(mdhd_duration),
            &[0x55, 0xc4, 0, 0],
        ]
        .concat(),
    );
    let hdlr = full(b"hdlr", &[&be(0)[..], b"soun", &[0; 12], b"a\0"].concat());
    let minf = bx(b"minf", &[full(b"smhd", &[0; 4]), stbl].concat());
    let mdia = bx(b"mdia", &[mdhd, hdlr, minf].concat());
    let trak = bx(b"trak", &[tkhd, mdia].concat());
    let moov = bx(b"moov", &[&mvhd[..], &trak, extra].concat());
    [
        bx(b"ftyp", b"M4A \0\0\x02\0isommp41"),
        moov,
        bx(b"mdat", &[0; 8]),
    ]
    .concat()
}

/// An ID3v2.4 tag of `len` bytes of padding.
pub fn id3(len: u8) -> Vec<u8> {
    [
        &b"ID3\x04\0\0\0\0\0"[..],
        &[len],
        &vec![0; usize::from(len)],
    ]
    .concat()
}

/// MSB-first CRC with a zero start, as FLAC uses for frame headers (8 bit) and frames (16 bit).
pub fn crc(data: &[u8], poly: u16, width: u32) -> u16 {
    let mut c: u16 = 0;
    for &b in data {
        c ^= u16::from(b) << (width - 8);
        for _ in 0..8 {
            let top = c & (1 << (width - 1)) != 0;
            c <<= 1;
            if top {
                c ^= poly;
            }
        }
    }
    if width == 8 { c & 0xff } else { c }
}

/// STREAMINFO (1 s of 44.1 kHz stereo 16-bit declared) and one silent 4096-sample frame.
pub fn flac() -> Vec<u8> {
    let mut v = b"fLaC\x80\0\0\x22\x10\0\x10\0\0\0\0\0\0\0".to_vec();
    // sample rate (20 bits), channels-1 (3), bits-1 (5), total samples (36)
    let packed: u64 = (44_100u64 << 44) | (1 << 41) | (15 << 36) | 44_100;
    v.extend_from_slice(&packed.to_be_bytes());
    v.extend_from_slice(&[0; 16]); // MD5 of the samples: not set
    let mut frame = vec![0xff, 0xf8, 0xc9, 0x18, 0x00];
    frame.push(crc(&frame, 0x07, 8) as u8);
    frame.extend_from_slice(&[0; 6]); // two constant subframes, value 0
    let sum = crc(&frame, 0x8005, 16);
    frame.extend_from_slice(&sum.to_be_bytes());
    [v, frame].concat()
}

/// One silent MPEG-1 layer III frame at 128 kbit/s (all-zero side info and main data).
pub fn mp3_frame(rate: u32, channels: u16) -> Vec<u8> {
    let index = match rate {
        44_100 => 0,
        48_000 => 1,
        _ => 2,
    };
    let mode = if channels == 1 { 0xc0 } else { 0x00 };
    let mut v = vec![0xff, 0xfb, 0x90 | (index << 2), mode];
    v.resize((144 * 128_000 / rate) as usize, 0);
    v
}

/// A 44.1 kHz stereo frame with a valid header and side info the decoder refuses.
pub fn mp3_bad() -> Vec<u8> {
    let mut v = mp3_frame(44_100, 2);
    v.iter_mut().skip(4).take(32).for_each(|b| *b = 0xff);
    v
}

/// An mp4 with one Opus track and no sample data. The `dOps` box is big-endian, unlike an OpusHead.
pub fn opus_mp4(pre_skip: u16) -> Vec<u8> {
    let be = |n: u32| n.to_be_bytes();
    let dops = [
        &[0, 2][..],
        &pre_skip.to_be_bytes(),
        &be(48_000),
        &[0, 0, 0],
    ]
    .concat();
    let entry = [
        &[0, 0, 0, 0, 0, 0, 0, 1][..],
        &[0; 8],
        &[0, 2, 0, 16, 0, 0, 0, 0],
        &be(48_000 << 16),
        &bx(b"dOps", &dops),
    ]
    .concat();
    let stsd = full(b"stsd", &[&be(1)[..], &bx(b"Opus", &entry)].concat());
    audio_mp4(stsd, 48_000, &[])
}

#[allow(clippy::indexing_slicing)]
/// Changes every Ogg page's position with `map` (pages at 0, the headers, stay) and re-signs it.
pub fn shift_ogg_granules(file: &mut [u8], map: impl Fn(u64) -> u64) {
    let mut at = 0;
    while at + 27 <= file.len() {
        let segments = usize::from(file[at + 26]);
        let body: usize = file[at + 27..at + 27 + segments]
            .iter()
            .map(|&s| usize::from(s))
            .sum();
        let page = &mut file[at..at + 27 + segments + body];
        let granule = u64::from_le_bytes(page[6..14].try_into().unwrap_or_default());
        if granule > 0 {
            page[6..14].copy_from_slice(&map(granule).to_le_bytes());
        }
        page[22..26].fill(0);
        let mut c = 0u32;
        for &b in page.iter() {
            c ^= u32::from(b) << 24;
            for _ in 0..8 {
                c = if c & 0x8000_0000 != 0 {
                    (c << 1) ^ 0x04c1_1db7
                } else {
                    c << 1
                };
            }
        }
        page[22..26].copy_from_slice(&c.to_le_bytes());
        at += 27 + segments + body;
    }
}
