//! Wraps the browser's Opus packets in an Ogg stream (RFC 7845).

use crate::AudioError;
use ogg::writing::{PacketWriteEndInfo, PacketWriter};

/// Any value will do: the file holds a single logical stream.
const SERIAL: u32 = 0x6166_6f72;
const VENDOR: &[u8] = b"audio-forge";
/// Audio on one page: about a second, so seeking and early playback work.
const PAGE_SAMPLES: u64 = 48_000;

pub struct OggOpus {
    writer: PacketWriter<'static, Vec<u8>>,
    channels: u16,
    pre_skip: u16,
    input_rate: u32,
    started: bool,
    /// Samples decodable from the packets so far, pre-skip included.
    decoded: u64,
    /// `decoded` at the last page boundary.
    page_start: u64,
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
            decoded: 0,
            page_start: 0,
            held: None,
        }
    }

    /// `frames_48k` is what the packet decodes to.
    pub fn push(&mut self, packet: &[u8], frames_48k: u32) -> Result<Vec<u8>, AudioError> {
        self.start()?;
        self.decoded += u64::from(frames_48k);
        if let Some((previous, granule)) = self.held.replace((packet.to_vec(), self.decoded)) {
            let end = if granule - self.page_start >= PAGE_SAMPLES {
                self.page_start = granule;
                PacketWriteEndInfo::EndPage
            } else {
                PacketWriteEndInfo::NormalPacket
            };
            self.write(previous, end, granule)?;
        }
        Ok(std::mem::take(self.writer.inner_mut()))
    }

    /// `input_frames_48k` is the length of the audio that was encoded. The last page says so, and
    /// a decoder drops whatever the packets hold beyond it.
    pub fn finish(mut self, input_frames_48k: u64) -> Result<Vec<u8>, AudioError> {
        let (last, decoded) = self.held.take().ok_or(AudioError::EncodeFailed)?;
        let granule = decoded.min(input_frames_48k.saturating_add(u64::from(self.pre_skip)));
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
