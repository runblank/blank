//! The other person's voice, made smooth again. Its pieces come late, twice, in the wrong order
//! or not at all, and the loudspeaker wants sound all the time.
//!
//! The voice is held back a little, about as long as most pieces are late. That changes with the
//! network, so the voice is now and then made a little longer or shorter by one wave of it,
//! which nobody hears. A missing piece is filled in from the sound around it.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::Instant,
};

use opus_pure::{MAX_PACKET_SAMPLES, OpusDecoder};

use crate::{BLOCK, Block, RATE, stretch};

/// How long the voice is held back at least and at most, in samples.
const LEAST: i64 = ms(40);
const MOST: i64 = ms(400);

/// How far off that may be before the voice is made longer or shorter.
const SLACK: i64 = ms(15);

/// How far off it has to be to jump, because stretching would take too long.
const FAR_OFF: i64 = ms(600);

/// How long the voice stays as it is after it was made longer or shorter.
const REST: i64 = ms(100);

/// How many of the last pieces say how late pieces are: about ten seconds of them.
const REMEMBERED: usize = 500;

/// How many of a hundred pieces should come in time.
const IN_TIME: usize = 97;

/// How many pieces in a row come after their place was played until the voice begins anew. Their
/// clock has stood still, or the way here has become longer.
const TOO_LATE: u32 = 10;

/// How long a piece is as long as none has told.
const USUAL: usize = ms(20) as usize;

/// The most pieces that wait. There are only more when nothing is played.
const MOST_WAITING: usize = 200;

const fn ms(ms: i64) -> i64 {
    ms * RATE as i64 / 1000
}

/// A piece of a voice, packed with Opus.
pub struct Packet {
    /// When it is heard, in samples of 48,000 a second.
    pub time: u64,
    pub bytes: Arc<[u8]>,
}

/// The voice of the other person on its way to the loudspeaker.
pub struct Incoming {
    decoder: OpusDecoder,
    /// The pieces that wait, by when they are heard.
    waiting: BTreeMap<i64, Packet>,
    /// When the next piece is heard. Nothing before the first one came.
    next: Option<i64>,
    /// It is played, and no longer held back for the first time.
    plays: bool,
    /// Unpacked sound that is played next.
    ready: VecDeque<f32>,
    /// How long the last piece was.
    length: usize,
    /// How much later than it is heard each of the last pieces came, by this computer's clock.
    late: VecDeque<i64>,
    /// How many of the last pieces came too late.
    too_late: u32,
    /// How long until the voice may be made longer or shorter again.
    rest: i64,
    start: Instant,
    room: Vec<f32>,
}

impl Incoming {
    pub fn new(start: Instant) -> Option<Self> {
        Some(Self {
            decoder: OpusDecoder::new(RATE as i32, 1).ok()?,
            waiting: BTreeMap::new(),
            next: None,
            plays: false,
            ready: VecDeque::new(),
            length: USUAL,
            late: VecDeque::new(),
            too_late: 0,
            rest: 0,
            start,
            room: vec![0.0; MAX_PACKET_SAMPLES],
        })
    }

    /// Whether any of their voice came yet.
    pub fn began(&self) -> bool {
        self.next.is_some()
    }

    fn clock(&self, now: Instant) -> i64 {
        let passed = now.saturating_duration_since(self.start);
        (passed.as_secs_f64() * f64::from(RATE)) as i64
    }

    /// Takes a piece of the voice that came in `now`.
    pub fn take(&mut self, packet: Packet, now: Instant) {
        let Ok(time) = i64::try_from(packet.time) else {
            return;
        };
        if self.next.is_some_and(|next| time < next) {
            self.too_late += 1;
            if self.too_late < TOO_LATE {
                return;
            }
            self.late.clear();
            self.waiting.clear();
            self.ready.clear();
            self.next = None;
            self.plays = false;
        }
        self.too_late = 0;
        self.next.get_or_insert(time);
        self.late.push_back(self.clock(now) - time);
        if self.late.len() > REMEMBERED {
            self.late.pop_front();
        }
        self.waiting.insert(time, packet);
        if self.waiting.len() > MOST_WAITING {
            self.waiting.pop_first();
        }
    }

    /// How much longer than it should be the voice is held back now. Less than nothing when it
    /// isn't held back long enough.
    fn too_long(&self, next: i64, now: Instant) -> i64 {
        let mut late: Vec<i64> = self.late.iter().copied().collect();
        late.sort_unstable();
        let (Some(first), Some(most)) = (
            late.first(),
            late.get(late.len().saturating_sub(1) * IN_TIME / 100),
        ) else {
            return 0;
        };
        let should = (most - first + self.length as i64).clamp(LEAST, MOST);
        // What a piece that came the quickest way now would hold.
        let newest = self.clock(now) - first;
        newest - (next - self.ready.len() as i64) - should
    }

    /// Gives the next sound to play. It is silent until the first piece was held back long
    /// enough.
    pub fn fill(&mut self, block: &mut Block, now: Instant) {
        block.fill(0.0);
        let Some(next) = self.next else {
            return;
        };
        let off = self.too_long(next, now);
        self.plays |= off >= 0;
        if !self.plays {
            return;
        }
        if off > FAR_OFF {
            // As after the computer slept: what is long over is left out, in whole pieces.
            let piece = self.length as i64;
            self.next = Some(next + off / piece * piece);
            self.ready.clear();
        }
        self.rest -= BLOCK as i64;
        if self.rest <= 0 && off.abs() > SLACK {
            self.stretch(off);
        }
        while self.ready.len() < BLOCK {
            self.unpack(off);
        }
        for (place, sample) in block.iter_mut().zip(self.ready.drain(..BLOCK)) {
            *place = sample;
        }
    }

    /// Makes the voice a little shorter when it is held back too long, and else longer.
    fn stretch(&mut self, off: i64) {
        while self.ready.len() < stretch::NEEDS {
            // Only with sound that is here. To fill one in for it would do harm.
            let here = self
                .next
                .is_some_and(|next| self.waiting.contains_key(&next));
            if !here {
                return;
            }
            self.unpack(off);
        }
        let changed = match off > 0 {
            true => stretch::shorter(&mut self.ready),
            false => stretch::longer(&mut self.ready),
        };
        if changed {
            self.rest = REST;
        }
    }

    /// Puts the next sound behind what is ready. `off` says whether the voice is held back too
    /// long, or not long enough.
    fn unpack(&mut self, off: i64) {
        let Some(next) = self.next else {
            return;
        };
        self.waiting = self.waiting.split_off(&next);
        if let Some(packet) = self.waiting.remove(&next) {
            let bytes = &packet.bytes;
            let found = self
                .decoder
                .decode(bytes, MAX_PACKET_SAMPLES, &mut self.room);
            if let Ok(length @ 1..) = found {
                self.length = length;
                self.ready.extend(&self.room[..length]);
                self.next = Some(next + length as i64);
                return;
            }
        }
        let after = self.waiting.first_key_value();
        let gap = after.map(|(time, _)| time - next);
        let whole = self.length;
        let length = match gap {
            Some(gap) if gap > 0 => whole.min(gap as usize),
            _ => whole,
        };
        // Opus fills in whole pieces only, so a shorter gap takes the start of one.
        let found = match after {
            // The piece after a lost one often holds it once more, in a few bytes.
            Some((_, after)) if gap == Some(whole as i64) => {
                self.decoder.decode_fec(&after.bytes, whole, &mut self.room)
            }
            _ => self.decoder.decode(&[], whole, &mut self.room),
        };
        if found.is_err() {
            self.room[..length].fill(0.0);
        }
        self.ready.extend(&self.room[..length]);
        // While the voice isn't held back long enough, the missing piece may still come.
        if gap.is_some() || off >= 0 {
            self.next = Some(next + length as i64);
        }
    }
}
