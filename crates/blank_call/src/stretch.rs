//! Makes a voice a little longer or shorter without changing how high it sounds: one wave of it
//! is left out or played twice, where the sound before and after is alike.

use std::collections::VecDeque;

use crate::RATE;

/// The shortest and the longest wave of a voice, in samples: 400 and 80 waves a second.
const SHORTEST: usize = RATE as usize / 400;
const LONGEST: usize = RATE as usize / 80;

/// How long the two places are compared, and how long one fades into the other.
const FADE: usize = RATE as usize / 125;

/// How much sound has to be there for it.
pub const NEEDS: usize = LONGEST + FADE;

/// How alike the two places have to be, from 0 to 1.
const ALIKE: f32 = 0.6;

/// A sound so quiet that nobody hears a part of it missing.
const QUIET: f32 = 0.002;

/// Every how many samples are compared. A voice has little above 6,000 waves a second.
const STEP: usize = 4;

/// Leaves one wave out at the start of `sound`. Gives whether it did.
pub fn shorter(sound: &mut VecDeque<f32>) -> bool {
    let sound_now = sound.make_contiguous();
    let Some(wave) = wave(sound_now) else {
        return false;
    };
    for at in 0..FADE {
        sound_now[wave + at] = fade(sound_now[at], sound_now[wave + at], at);
    }
    sound.drain(..wave);
    true
}

/// Plays one wave at the start of `sound` twice. Gives whether it did.
pub fn longer(sound: &mut VecDeque<f32>) -> bool {
    let sound_now = sound.make_contiguous();
    let Some(wave) = wave(sound_now) else {
        return false;
    };
    let mut twice = sound_now[..wave + FADE].to_vec();
    for at in 0..FADE {
        twice[wave + at] = fade(sound_now[wave + at], sound_now[at], at);
    }
    sound.drain(..FADE);
    for sample in twice.into_iter().rev() {
        sound.push_front(sample);
    }
    true
}

/// A sample on the way from one sound to another.
fn fade(from: f32, to: f32, at: usize) -> f32 {
    let part = (at as f32 + 0.5) / FADE as f32;
    from * (1.0 - part) + to * part
}

/// How long one wave at the start of `sound` is, when the sound after it goes on alike.
fn wave(sound: &[f32]) -> Option<usize> {
    if sound.len() < NEEDS {
        return None;
    }
    let first = &sound[..FADE];
    if loudness(&sound[..NEEDS]) < QUIET {
        return Some(LONGEST);
    }
    let compared = (SHORTEST..=LONGEST).map(|wave| (alike(first, &sound[wave..]), wave));
    let (how, wave) = compared.max_by(|(one, _), (other, _)| one.total_cmp(other))?;
    (how > ALIKE).then_some(wave)
}

fn loudness(sound: &[f32]) -> f32 {
    (sound.iter().map(|sample| sample * sample).sum::<f32>() / sound.len() as f32).sqrt()
}

/// How alike two sounds are, from -1 to 1, however loud each of them is.
fn alike(one: &[f32], other: &[f32]) -> f32 {
    let pairs = one.iter().zip(other).step_by(STEP);
    let (mut both, mut first, mut second) = (0.0, 0.0, 0.0);
    for (one, other) in pairs {
        both += one * other;
        first += one * one;
        second += other * other;
    }
    both / (first * second).sqrt().max(1e-9)
}
