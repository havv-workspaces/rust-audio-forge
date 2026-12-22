//! Wraps the browser's Opus packets in an Ogg stream (RFC 7845).

use crate::AudioError;
use ogg::writing::{PacketWriteEndInfo, PacketWriter};

/// Any value will do: the file holds a single logical stream.
const SERIAL: u32 = 0x6166_6f72;
const VENDOR: &[u8] = b"audio-forge";

pub struct OggOpus {
    writer: PacketWriter<'static, Vec<u8>>,
    channels: u16,
    pre_skip: u16,
    input_rate: u32,
    started: bool,
    granule: u64,
    /// The newest packet, held back until it is known whether it is the last one.
    held: Option<(Vec<u8>, u64)>,
}

impl OggOpus {
    pub fn new(channels: u16, pre_skip: u16, input_rate: u32) -> Self {
        Self {
            writer: PacketWriter::new(Vec::new()),
            channels,
            pre_skip,
            input_rate,
            started: false,
            granule: u64::from(pre_skip),
            held: None,
        }
    }

    /// `frames_48k` is how much of the audio this packet carries. The last page's position is
    /// `pre_skip` plus their sum, so a decoder drops whatever the packets hold beyond that.
    pub fn push(&mut self, packet: &[u8], frames_48k: u32) -> Result<Vec<u8>, AudioError> {
        self.start()?;
        self.granule += u64::from(frames_48k);
        if let Some((previous, granule)) = self.held.replace((packet.to_vec(), self.granule)) {
            self.write(previous, PacketWriteEndInfo::NormalPacket, granule)?;
        }
        Ok(std::mem::take(self.writer.inner_mut()))
    }

    pub fn finish(mut self) -> Result<Vec<u8>, AudioError> {
        let (last, granule) = self.held.take().ok_or(AudioError::EncodeFailed)?;
        self.write(last, PacketWriteEndInfo::EndStream, granule)?;
        Ok(self.writer.into_inner())
    }

    /// The identification and comment headers, each on a page of its own.
    fn start(&mut self) -> Result<(), AudioError> {
        if self.started {
            return Ok(());
        }
        if !(1..=2).contains(&self.channels) {
            return Err(AudioError::BadOptions);
        }
        self.started = true;
        let mut head = b"OpusHead\x01".to_vec();
        head.push(self.channels as u8);
        head.extend(self.pre_skip.to_le_bytes());
        head.extend(self.input_rate.to_le_bytes());
        // no output gain, channel mapping family 0
        head.extend([0, 0, 0]);
        self.write(head, PacketWriteEndInfo::EndPage, 0)?;
        let mut tags = b"OpusTags".to_vec();
        tags.extend((VENDOR.len() as u32).to_le_bytes());
        tags.extend(VENDOR);
        tags.extend(0u32.to_le_bytes());
        self.write(tags, PacketWriteEndInfo::EndPage, 0)
    }

    fn write(
        &mut self,
        packet: Vec<u8>,
        end: PacketWriteEndInfo,
        granule: u64,
    ) -> Result<(), AudioError> {
        self.writer
            .write_packet(packet, SERIAL, end, granule)
            .map_err(|_| AudioError::EncodeFailed)
    }
}
