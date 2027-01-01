//! This person's voice on its way from the microphone to Meta.

use std::time::Instant;

use opus_pure::{Application, Bandwidth, MAX_PACKET_BYTES, OpusEncoder, Signal};

use crate::{BLOCK, Block, RATE};

/// How much of the voice goes into one piece: 20 ms.
const PIECE: usize = BLOCK * 2;

/// How many bits a second of it takes. WhatsApp asks for no more, and for nothing above the
/// 8,000 waves a second that the widest voice of a phone has.
const BITS: i32 = 20_000;
const WIDEST: Bandwidth = Bandwidth::Wideband;

/// How many pieces in a hundred may get lost. Each piece then holds the one before it once more,
/// in a few bytes.
const LOSS: i32 = 10;

/// How far the voice may fall behind the clock before its time is put right, in samples.
const GAP: u64 = RATE as u64 / 10;

/// Packs the voice into pieces.
pub struct Outgoing {
    encoder: OpusEncoder,
    waiting: Vec<f32>,
    /// When the first piece was, and how many samples the next one comes after it.
    start: Option<Instant>,
    time: u64,
    room: [u8; MAX_PACKET_BYTES],
}

impl Outgoing {
    pub fn new() -> Option<Self> {
        let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Voip).ok()?;
        encoder.bitrate_bps = BITS;
        encoder.max_bandwidth = WIDEST;
        encoder.signal_type = Some(Signal::Voice);
        encoder.use_inband_fec = true;
        encoder.packet_loss_perc = LOSS;
        Some(Self {
            encoder,
            waiting: Vec::with_capacity(PIECE),
            start: None,
            time: 0,
            room: [0; MAX_PACKET_BYTES],
        })
    }

    /// Takes the next piece of the voice. Every second time it gives a packed piece, and when
    /// that is heard.
    pub fn pack(&mut self, block: &Block, now: Instant) -> Option<(Vec<u8>, u32)> {
        self.waiting.extend_from_slice(block);
        if self.waiting.len() < PIECE {
            return None;
        }
        let start = *self.start.get_or_insert(now);
        let passed = now.saturating_duration_since(start).as_secs_f64() * f64::from(RATE);
        // After a time without a microphone the voice goes on where the clock is.
        if passed as u64 > self.time + GAP {
            self.time = passed as u64;
        }
        let packed = self.encoder.encode(&self.waiting, PIECE, &mut self.room);
        self.waiting.clear();
        let time = self.time as u32;
        self.time += PIECE as u64;
        let bytes = self.room.get(..packed.ok()?)?;
        Some((bytes.to_vec(), time))
    }
}
