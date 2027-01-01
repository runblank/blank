//! The sound of a call that rings, made here note by note.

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

/// How loud the notes are, from 0 to 1.
const LOUD: f32 = 0.22;

/// How long a tone takes to begin and to end, so that it doesn't click.
const EDGE: f32 = 0.01;

/// The sound of a call that waits to be taken.
pub struct Ringing {
    _speaker: Speaker,
}

impl Ringing {
    /// Rings until it is dropped.
    pub fn start() -> Self {
        let mut playing = Playing::default();
        let fill = move |block: &mut Block| playing.fill(block);
        Self {
            _speaker: Speaker::start(fill, |_| {}),
        }
    }
}

/// The sound as it goes on.
#[derive(Default)]
pub struct Playing {
    /// How many samples were played.
    at: u64,
}

impl Playing {
    /// Gives the next piece of the tone.
    pub fn fill(&mut self, block: &mut Block) {
        for place in block {
            let seconds = self.at as f64 / f64::from(RATE);
            *place = called((seconds % f64::from(CALLED_EVERY)) as f32);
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
