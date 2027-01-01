//! Plays a recorded voice: a voice message, a voicemail or the recording of a call. WhatsApp
//! keeps them all as OGG with Opus.

use std::{
    collections::VecDeque,
    io::Cursor,
    sync::{Arc, Mutex},
    time::Duration,
};

use opus_pure::{MAX_PACKET_SAMPLES, OggOpusReader, OggPacket, OpusDecoder, Trim};

use crate::{Block, RATE, lock, speaker::Speaker};

/// How many silent blocks follow the sound before it is over, so that its end is still heard.
const AFTER: u32 = 30;

/// A recorded voice that can be played. Dropping it stops it.
pub struct Player {
    track: Arc<Mutex<Track>>,
    length: Duration,
    speaker: Option<Speaker>,
}

impl Player {
    /// Opens a recorded voice, without playing it yet. Nothing when it is another kind of sound.
    pub fn of(bytes: Vec<u8>) -> Option<Self> {
        let mut track = Track::of(bytes)?;
        let length = time(track.length()?);
        Some(Self {
            track: Arc::new(Mutex::new(track)),
            length,
            speaker: None,
        })
    }

    /// Plays from where it is.
    pub fn play(&mut self) {
        let track = self.track.clone();
        let fill = move |block: &mut Block| lock(&track).fill(block);
        self.speaker
            .get_or_insert_with(|| Speaker::start(fill, |_| {}));
    }

    /// Stops playing and stays where it is.
    pub fn pause(&mut self) {
        self.speaker = None;
    }

    /// Whether it plays now.
    pub fn plays(&self) -> bool {
        self.speaker.is_some() && !self.is_over()
    }

    /// Whether it was played to its end.
    pub fn is_over(&self) -> bool {
        lock(&self.track).silent > AFTER
    }

    /// How much of it was played.
    pub fn at(&self) -> Duration {
        time(lock(&self.track).played).min(self.length)
    }

    /// How long it is.
    pub fn length(&self) -> Duration {
        self.length
    }
}

fn time(samples: u64) -> Duration {
    Duration::from_secs_f64(samples as f64 / f64::from(RATE))
}

/// A recorded voice as it is unpacked, a little at a time.
struct Track {
    reader: OggOpusReader<Cursor<Vec<u8>>>,
    decoder: OpusDecoder,
    trim: Trim,
    channels: usize,
    packet: OggPacket,
    room: Vec<f32>,
    ready: VecDeque<f32>,
    played: u64,
    /// How many silent blocks were played behind its end.
    silent: u32,
}

impl Track {
    fn of(bytes: Vec<u8>) -> Option<Self> {
        let reader = OggOpusReader::new(Cursor::new(bytes)).ok()?;
        let head = reader.head();
        let channels = usize::from(head.channel_count);
        let decoder = head.decoder(RATE as i32).ok()?;
        let trim = Trim::new(head, RATE as i32, channels).ok()?;
        Some(Self {
            decoder,
            trim,
            channels,
            reader,
            packet: OggPacket::default(),
            room: vec![0.0; MAX_PACKET_SAMPLES * channels],
            ready: VecDeque::new(),
            played: 0,
            silent: 0,
        })
    }

    /// How many samples it has. The pages say it, so nothing is unpacked for it.
    fn length(&mut self) -> Option<u64> {
        let mut last = 0;
        while self.reader.read_packet_into(&mut self.packet).ok()? {
            last = last.max(self.packet.page_granule);
        }
        self.reader.rewind().ok()?;
        let before = u64::from(self.reader.head().pre_skip);
        Some(u64::try_from(last).ok()?.saturating_sub(before))
    }

    fn fill(&mut self, block: &mut Block) {
        while self.ready.len() < block.len() && self.unpack() {}
        if self.ready.is_empty() {
            self.silent = self.silent.saturating_add(1);
        }
        for place in block {
            *place = match self.ready.pop_front() {
                Some(sample) => {
                    self.played += 1;
                    sample
                }
                None => 0.0,
            };
        }
    }

    /// Unpacks the next piece. Gives whether there was one.
    fn unpack(&mut self) -> bool {
        if !matches!(self.reader.read_packet_into(&mut self.packet), Ok(true)) {
            return false;
        }
        let unpacked = self
            .decoder
            .decode(&self.packet.data, MAX_PACKET_SAMPLES, &mut self.room);
        // A piece that can't be read is left out.
        let heard = self.room.get(..unpacked.unwrap_or(0) * self.channels);
        let kept = self.trim.keep(&self.packet, heard.unwrap_or_default());
        let moments = kept.chunks_exact(self.channels);
        let mixed = moments.map(|moment| moment.iter().sum::<f32>() / self.channels as f32);
        self.ready.extend(mixed);
        true
    }
}
