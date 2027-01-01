//! Takes out of what the microphone hears everything but the person: the loudspeaker beside it,
//! the noise of the room, and the difference between a loud and a quiet voice.

use std::{collections::VecDeque, sync::Mutex};

use sonora::{
    AudioProcessing, Config, StreamConfig,
    config::{
        EchoCanceller, GainController2, HighPassFilter, MaxProcessingRate, NoiseSuppression,
        NoiseSuppressionLevel, Pipeline,
    },
};

use crate::{BLOCK, Block, RATE, lock};

/// How many pieces of what the loudspeaker plays may wait for the microphone at the quietest
/// moment, and how many at all.
const SPARE: usize = 2;
const MOST: usize = 50;

/// After how many pieces it is looked at whether too many wait: two seconds.
const LOOK: u32 = 200;

/// Knows what the loudspeaker plays, and takes it out of what the microphone hears.
pub struct Cleaner {
    processing: Mutex<AudioProcessing>,
    played: Mutex<Played>,
}

/// What the loudspeaker plays, on its way to the piece of the microphone that it belongs to.
///
/// The loudspeaker and the microphone run on threads of their own, now one ahead and now the
/// other. Taking echo out needs the two in step, or it has to find it anew each time.
#[derive(Default)]
struct Played {
    waiting: VecDeque<Block>,
    /// How many pieces were taken since the last look, and the fewest that waited then.
    taken: u32,
    fewest: usize,
}

impl Default for Cleaner {
    fn default() -> Self {
        let config = Config {
            pipeline: Pipeline {
                maximum_internal_processing_rate: MaxProcessingRate::Rate48kHz,
                ..Pipeline::default()
            },
            high_pass_filter: Some(HighPassFilter::default()),
            echo_canceller: Some(EchoCanceller::default()),
            noise_suppression: Some(NoiseSuppression {
                level: NoiseSuppressionLevel::High,
                ..NoiseSuppression::default()
            }),
            gain_controller2: Some(GainController2 {
                adaptive_digital: Some(Default::default()),
                ..GainController2::default()
            }),
            ..Config::default()
        };
        let one = StreamConfig::new(RATE, 1);
        let processing = AudioProcessing::builder()
            .config(config)
            .capture_config(one)
            .render_config(one);
        Self {
            processing: Mutex::new(processing.build()),
            played: Mutex::default(),
        }
    }
}

impl Cleaner {
    /// Takes note of what the loudspeaker plays next.
    pub fn plays(&self, block: &Block) {
        let mut played = lock(&self.played);
        played.waiting.push_back(*block);
        if played.waiting.len() > MOST {
            played.waiting.pop_front();
        }
    }

    /// Leaves only the person in what the microphone heard.
    pub fn clean(&self, block: &mut Block) {
        let played = lock(&self.played).take();
        let (mut same, heard) = (played, *block);
        let mut processing = lock(&self.processing);
        // Both only say no to a piece of another length.
        processing
            .process_render_f32(&[&played], &mut [&mut same])
            .ok();
        processing.process_capture_f32(&[&heard], &mut [block]).ok();
    }
}

impl Played {
    /// Gives the next piece, and silence when the loudspeaker had none.
    fn take(&mut self) -> Block {
        self.fewest = match self.taken {
            0 => self.waiting.len(),
            _ => self.fewest.min(self.waiting.len()),
        };
        self.taken += 1;
        if self.taken == LOOK {
            self.taken = 0;
            // One of the two clocks is a little faster.
            if self.fewest > SPARE {
                self.waiting.pop_front();
            }
        }
        self.waiting.pop_front().unwrap_or([0.0; BLOCK])
    }
}
