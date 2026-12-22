//! Fixtures built in code, so the repo carries no binary files.
#![allow(dead_code)]

/// A RIFF/WAVE header for 16-bit PCM that declares `data_len` bytes of samples.
pub fn wav_header(rate: u32, channels: u16, data_len: u32) -> Vec<u8> {
    let block = channels * 2;
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len).to_le_bytes());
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
