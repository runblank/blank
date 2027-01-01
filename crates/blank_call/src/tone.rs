//! The tones of a call that rings, made here note by note.

use std::f32::consts::TAU;

use crate::{Block, RATE, speaker::Speaker};

/// One tone: how many waves a second it has, and when it begins, in seconds.
struct Note {
    waves: f32,
    at: f32,
}

/// Somebody calls: three rising notes, and the same once more.
const CALLED: [Note; 6] = [
    Note {
        waves: 659.3,
        at: 0.0,
    },
    Note {
        waves: 830.6,
        at: 0.16,
    },
    Note {
        waves: 987.8,
        at: 0.32,
    },
    Note {
        waves: 659.3,
        at: 0.9,
    },
    Note {
        waves: 830.6,
        at: 1.06,
    },
    Note {
        waves: 987.8,
        at: 1.22,
    },
];

/// How long it takes until the notes begin again.
const CALLED_EVERY: f32 = 3.0;

/// It rings at somebody else: one even tone of a second, then four seconds of silence.
const CALLING: f32 = 425.0;
const CALLING_FOR: f32 = 1.0;
const CALLING_EVERY: f32 = 5.0;

/// How loud the tones are, from 0 to 1.
const LOUD: f32 = 0.22;
const SOFT: f32 = 0.08;

/// How long a tone takes to begin and to end, so that it doesn't click.
const EDGE: f32 = 0.01;

/// The sound of a call that waits to be taken.
pub struct Ringing {
    _speaker: Speaker,
}

impl Ringing {
    /// Rings until it is dropped.
    pub fn start() -> Self {
        let mut playing = Playing::new(Tone::Called);
        let fill = move |block: &mut Block| playing.fill(block);
        Self {
            _speaker: Speaker::start(fill, |_| {}),
        }
    }
}

/// Which tone it is.
#[derive(Clone, Copy)]
pub enum Tone {
    /// Somebody calls this person.
    Called,
    /// This person calls somebody, and it rings there.
    Calling,
}

/// A tone as it goes on.
pub struct Playing {
    tone: Tone,
    /// How many samples were played.
    at: u64,
}

impl Playing {
    pub fn new(tone: Tone) -> Self {
        Self { tone, at: 0 }
    }

    /// Gives the next piece of the tone.
    pub fn fill(&mut self, block: &mut Block) {
        for place in block {
            let seconds = self.at as f64 / f64::from(RATE);
            *place = match self.tone {
                Tone::Called => called((seconds % f64::from(CALLED_EVERY)) as f32),
                Tone::Calling => calling((seconds % f64::from(CALLING_EVERY)) as f32),
            };
            self.at += 1;
        }
    }
}

/// The notes sound like struck wood: they fade, and the higher part of each fades sooner.
fn called(at: f32) -> f32 {
    let begun = CALLED.iter().filter(|note| note.at <= at);
    let sounds = begun.map(|note| {
        let at = at - note.at;
        let wave = |times: f32| (TAU * note.waves * times * at).sin();
        let body = wave(1.0) * (-at * 7.0).exp();
        let strike = wave(3.9) * (-at * 28.0).exp() * 0.25;
        (body + strike) * (at / EDGE).min(1.0)
    });
    sounds.sum::<f32>() * LOUD
}

fn calling(at: f32) -> f32 {
    let edge = (at / EDGE).min((CALLING_FOR - at) / EDGE).clamp(0.0, 1.0);
    (TAU * CALLING * at).sin() * edge * SOFT
}
