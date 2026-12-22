use super::{Bits, Encoder, Ends};
use crate::AudioError;

/// RIFF sizes are 32-bit, and count the 36 header bytes after the first size field and a pad byte.
const MAX_DATA: u64 = u32::MAX as u64 - 37;

struct Wav {
    sample_rate: u32,
    channels: u16,
    bits: Bits,
    data_len: u64,
}

pub fn wav(sample_rate: u32, channels: u16, bits: Bits) -> Result<Box<dyn Encoder>, AudioError> {
    if sample_rate == 0 || sample_rate > 768_000 || !(1..=2).contains(&channels) {
        return Err(AudioError::BadOptions);
    }
    Ok(Box::new(Wav {
        sample_rate,
        channels,
        bits,
        data_len: 0,
    }))
}

fn bytes_per_sample(bits: Bits) -> u16 {
    match bits {
        Bits::I16 => 2,
        Bits::I24 => 3,
        Bits::F32 => 4,
    }
}

impl Encoder for Wav {
    fn push(&mut self, pcm: &[f32]) -> Result<Vec<u8>, AudioError> {
        let len = pcm.len() as u64 * u64::from(bytes_per_sample(self.bits));
        self.data_len += len;
        if self.data_len > MAX_DATA {
            return Err(AudioError::EncodeFailed);
        }
        let mut out = Vec::with_capacity(len as usize);
        for &s in pcm {
            let s = if s.is_nan() { 0.0 } else { s };
            // `as` saturates, so full scale and beyond stop at the last value
            match self.bits {
                Bits::I16 => out.extend(((s * 32_768.0).round() as i16).to_le_bytes()),
                Bits::I24 => {
                    let v = (s * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32;
                    let [a, b, c, _] = v.to_le_bytes();
                    out.extend([a, b, c]);
                }
                Bits::F32 => out.extend(s.clamp(-1.0, 1.0).to_le_bytes()),
            }
        }
        Ok(out)
    }

    fn finish(self: Box<Self>) -> Result<Ends, AudioError> {
        let data = u32::try_from(self.data_len).map_err(|_| AudioError::EncodeFailed)?;
        let pad = data % 2;
        let bytes = bytes_per_sample(self.bits);
        let block = self.channels * bytes;
        let format: u16 = if self.bits == Bits::F32 { 3 } else { 1 };
        let mut header = Vec::with_capacity(44);
        header.extend(b"RIFF");
        header.extend((36 + data + pad).to_le_bytes());
        header.extend(b"WAVEfmt ");
        header.extend(16u32.to_le_bytes());
        header.extend(format.to_le_bytes());
        header.extend(self.channels.to_le_bytes());
        header.extend(self.sample_rate.to_le_bytes());
        header.extend((self.sample_rate * u32::from(block)).to_le_bytes());
        header.extend(block.to_le_bytes());
        header.extend((bytes * 8).to_le_bytes());
        header.extend(b"data");
        header.extend(data.to_le_bytes());
        Ok(Ends {
            header,
            tail: vec![0; pad as usize],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_over_4gib_is_encode_failed() {
        let mut w = Wav {
            sample_rate: 48_000,
            channels: 1,
            bits: Bits::I16,
            data_len: MAX_DATA - 2,
        };
        assert!(w.push(&[0.0]).is_ok());
        assert_eq!(w.push(&[0.0]).err(), Some(AudioError::EncodeFailed));
    }
}
