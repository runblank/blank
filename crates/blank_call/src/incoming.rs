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

#[cfg(test)]
mod tests {
    use std::{ops::Range, time::Duration};

    use opus_pure::{Application, OpusEncoder};

    use super::*;

    const HERTZ: f32 = 440.0;

    /// How strongly `sound` holds the tone, from 0 to 1.
    fn tone(sound: &[f32]) -> f32 {
        let (mut across, mut along) = (0.0, 0.0);
        for (at, sample) in sound.iter().enumerate() {
            let angle = at as f32 * HERTZ * std::f32::consts::TAU / RATE as f32;
            across += sample * angle.cos();
            along += sample * angle.sin();
        }
        2.0 * (across * across + along * along).sqrt() / sound.len() as f32
    }

    /// Sends `seconds` of a tone through a network where each piece is `late` milliseconds late
    /// or lost, to a loudspeaker that plays `quick` times as fast as the sender speaks. Gives
    /// what it played.
    fn played(seconds: u64, quick: f64, late: impl Fn(u64) -> Option<u64>) -> Vec<f32> {
        played_but(0..0, seconds, quick, late)
    }

    /// The same with a loudspeaker that stands still meanwhile, in hundredths of a second.
    fn played_but(
        still: Range<u64>,
        seconds: u64,
        quick: f64,
        late: impl Fn(u64) -> Option<u64>,
    ) -> Vec<f32> {
        let start = Instant::now();
        let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Voip).unwrap();
        encoder.use_inband_fec = true;
        encoder.packet_loss_perc = 10;
        let mut arrive = BTreeMap::new();
        for number in 0..seconds * 50 {
            let from = number * USUAL as u64;
            let wave = |at| (at as f32 * HERTZ * std::f32::consts::TAU / RATE as f32).sin() * 0.3;
            let voice: Vec<f32> = (from..from + USUAL as u64).map(wave).collect();
            let mut bytes = vec![0; 1275];
            let size = encoder.encode(&voice, USUAL, &mut bytes).unwrap();
            let packet = || Packet {
                time: 90_000 + from,
                bytes: bytes[..size].into(),
            };
            let Some(late) = late(number) else {
                continue;
            };
            arrive.insert((number * 20 + late, number, 0), packet());
            if number % 9 == 0 {
                arrive.insert((number * 20 + late + 30, number, 1), packet());
            }
        }
        let mut incoming = Incoming::new(start).unwrap();
        let mut sound = Vec::new();
        for at in 0..(seconds as f64 * 100.0 * quick) as u64 {
            let now = start + Duration::from_secs_f64(at as f64 / 100.0 / quick);
            while let Some(first) = arrive.first_entry() {
                let came = start + Duration::from_millis(first.key().0);
                if came > now {
                    break;
                }
                incoming.take(first.remove(), came);
            }
            if still.contains(&at) {
                continue;
            }
            let mut block = [0.0; BLOCK];
            incoming.fill(&mut block, now);
            sound.extend(block);
        }
        sound
    }

    /// How many of the 100 ms parts of a sound don't hold the tone as they should.
    fn rough(sound: &[f32]) -> usize {
        let (parts, _) = sound.as_chunks::<{ RATE as usize / 10 }>();
        parts.iter().filter(|part| tone(*part) < 0.2).count()
    }

    #[test]
    fn a_voice_stays_smooth_when_pieces_are_late_lost_or_doubled() {
        let steady = played(8, 1.0, |_| Some(50));
        assert!(rough(&steady[RATE as usize / 2..]) == 0);

        // Up to 90 ms late, so that they also overtake each other, and every 20th is lost.
        let shaky = |number| (number % 20 != 7).then_some(number * 7919 % 90);
        let sound = played(12, 1.0, shaky);
        let parts = rough(&sound[RATE as usize..]);
        assert!(parts <= 4, "{parts} of 110 parts are rough");
    }

    #[test]
    fn a_loudspeaker_with_another_clock_neither_runs_dry_nor_falls_behind() {
        for quick in [0.99, 1.01] {
            let sound = played(30, quick, |number| Some(number * 7919 % 30));
            let parts = rough(&sound[RATE as usize..]);
            assert!(parts <= 3, "{parts} of 290 parts are rough at {quick}");
        }
    }

    #[test]
    fn a_voice_goes_on_after_the_loudspeaker_stood_still() {
        let sound = played_but(300..407, 8, 1.01, |number| Some(number * 7919 % 30));
        assert!(rough(&sound[RATE as usize * 4..]) == 0);
    }

    #[test]
    fn a_voice_comes_back_after_its_way_became_longer() {
        let sound = played(8, 1.0, |number| Some(if number < 200 { 20 } else { 700 }));
        assert!(rough(&sound[RATE as usize * 6..]) == 0);
    }
}
