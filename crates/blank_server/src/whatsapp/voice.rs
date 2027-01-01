//! Voice messages. WhatsApp plays a sound as one when it is OGG with Opus and has one channel,
//! and shows the play mark when it isn't too large.

use std::io::Cursor;

use opus_pure::{Application, MAX_PACKET_SAMPLES, OggOpusReader, OpusEncoder, Trim};

/// The most bytes with which the play mark is shown.
const MOST_BYTES: usize = 512 * 1024;

/// How many bits one second of a voice gets, and how few it can do with when it is long.
const BITS: usize = 24_000;
const FEWEST_BITS: usize = 8_000;

/// The samples a second of Opus itself, and the others that it takes as they are.
const RATE: u32 = 48_000;
const OTHER_RATES: [u32; 4] = [8_000, 12_000, 16_000, 24_000];

/// The most samples one sound may have: three hours.
const MOST_SAMPLES: usize = 3 * 60 * 60 * RATE as usize;

/// A sound that arrives as a voice message.
pub(super) struct Voice {
    pub(super) bytes: Vec<u8>,
    pub(super) seconds: u32,
}

/// Sound with one channel.
struct Sound {
    samples: Vec<f32>,
    rate: u32,
}

/// Makes a voice message of a WAV or OGG file. Nothing when it is another kind of sound. It
/// takes a while, so it doesn't belong on a thread that others wait for.
pub(super) fn of(bytes: Vec<u8>) -> Option<Voice> {
    if bytes.starts_with(b"OggS") {
        let (sound, channels) = read_ogg(&bytes)?;
        if channels == 1 && bytes.len() <= MOST_BYTES {
            let seconds = seconds(&sound);
            return Some(Voice { bytes, seconds });
        }
        return write(&sound);
    }
    write(&read_wav(&bytes)?)
}

fn seconds(sound: &Sound) -> u32 {
    let rate = sound.rate as usize;
    u32::try_from(sound.samples.len().div_ceil(rate)).unwrap_or(u32::MAX)
}

fn write(sound: &Sound) -> Option<Voice> {
    let (seconds, rate) = (seconds(sound), sound.rate);
    if seconds == 0 {
        return None;
    }
    let fits = OTHER_RATES.contains(&rate) || rate == RATE;
    let other = (!fits).then(|| at_rate(sound, RATE));
    let sound = other.as_ref().unwrap_or(sound);
    let mut encoder = OpusEncoder::new(sound.rate as i32, 1, Application::Voip).ok()?;
    // A little is left over for the container.
    let room = MOST_BYTES * 8 / 100 * 94 / seconds as usize;
    encoder.bitrate_bps = BITS.min(room).max(FEWEST_BITS) as i32;
    let bytes = encoder.encode_ogg(&sound.samples, Vec::new()).ok()?;
    Some(Voice { bytes, seconds })
}

/// The same sound with more samples a second, each between its two neighbours.
fn at_rate(sound: &Sound, rate: u32) -> Sound {
    let step = f64::from(sound.rate) / f64::from(rate);
    let count = (sound.samples.len() as f64 / step) as usize;
    let at = |place: usize| sound.samples.get(place).copied().unwrap_or_default();
    let samples = (0..count).map(|place| {
        let place = place as f64 * step;
        let (before, part) = (place as usize, place.fract() as f32);
        at(before) * (1.0 - part) + at(before + 1) * part
    });
    Sound {
        samples: samples.collect(),
        rate,
    }
}

/// Reads OGG with Opus, and says how many channels it had.
fn read_ogg(bytes: &[u8]) -> Option<(Sound, usize)> {
    let mut reader = OggOpusReader::new(Cursor::new(bytes)).ok()?;
    let channels = usize::from(reader.head().channel_count);
    let mut decoder = reader.head().decoder(RATE as i32).ok()?;
    let mut trim = Trim::new(reader.head(), RATE as i32, channels).ok()?;
    let mut block = vec![0.0; MAX_PACKET_SAMPLES * channels];
    let mut samples = Vec::new();
    while let Some(packet) = reader.read_packet().ok()? {
        let count = decoder
            .decode(&packet.data, MAX_PACKET_SAMPLES, &mut block)
            .ok()?;
        let kept = trim.keep(&packet, block.get(..count * channels)?);
        samples.extend(one_channel(kept, channels));
        if samples.len() > MOST_SAMPLES {
            return None;
        }
    }
    let rate = RATE;
    (!samples.is_empty()).then_some((Sound { samples, rate }, channels))
}

/// Samples of several channels, mixed into one.
fn one_channel(samples: &[f32], channels: usize) -> impl Iterator<Item = f32> + '_ {
    let moments = samples.chunks_exact(channels);
    moments.map(move |moment| moment.iter().sum::<f32>() / channels as f32)
}

/// Reads a WAV file with whole numbers of 16, 24 or 32 bits, or with fractions of 32 bits.
fn read_wav(bytes: &[u8]) -> Option<Sound> {
    let mut rest = bytes
        .strip_prefix(b"RIFF")?
        .get(4..)?
        .strip_prefix(b"WAVE")?;
    let mut format = None;
    loop {
        let (name, size) = (rest.get(..4)?, number(rest.get(4..8)?));
        rest = &rest[8..];
        // A recording that was cut off says more than there is.
        let size = (size as usize).min(rest.len());
        let (part, after) = rest.split_at(size);
        match name {
            b"fmt " => {
                let channels = number(part.get(2..4)?) as usize;
                let (rate, bits) = (number(part.get(4..8)?), number(part.get(14..16)?));
                // The long form has its real kind further behind.
                let kind = match number(part.get(..2)?) {
                    0xFFFE => number(part.get(24..26)?),
                    kind => kind,
                };
                format = Some((kind, channels, rate, bits));
            }
            b"data" => {
                let (kind, channels, rate, bits) = format?;
                let fits = (1..=8).contains(&channels) && (4_000..=192_000).contains(&rate);
                if !fits {
                    return None;
                }
                let samples = wav_samples(part, kind, bits)?;
                let samples: Vec<f32> = one_channel(&samples, channels).collect();
                return (samples.len() <= MOST_SAMPLES).then_some(Sound { samples, rate });
            }
            _ => {}
        }
        // Each part begins at an even place.
        rest = after.get(size % 2..)?;
    }
}

fn wav_samples(bytes: &[u8], kind: u32, bits: u32) -> Option<Vec<f32>> {
    // The bytes of a smaller number are put at the top of a larger one.
    let whole = |sample: &[u8]| {
        let mut all = [0; 4];
        all[4 - sample.len()..].copy_from_slice(sample);
        i32::from_le_bytes(all) as f32 / 2_147_483_648.0
    };
    let fraction = |sample: &[u8; 4]| f32::from_le_bytes(*sample).clamp(-1.0, 1.0);
    match (kind, bits) {
        (1, 16 | 24 | 32) => {
            let samples = bytes.chunks_exact(bits as usize / 8);
            Some(samples.map(whole).collect())
        }
        (3, 32) => Some(bytes.as_chunks().0.iter().map(fraction).collect()),
        _ => None,
    }
}

/// A whole number of up to four bytes, the smallest first.
fn number(bytes: &[u8]) -> u32 {
    let bytes = bytes.iter().rev();
    bytes.fold(0, |all, byte| all << 8 | u32::from(*byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone as a WAV file with 16 bits.
    fn wav(seconds: f32, rate: u32, channels: u16) -> Vec<u8> {
        let count = (seconds * rate as f32) as u32;
        let size = count * u32::from(channels) * 2;
        let mut file = b"RIFF".to_vec();
        file.extend((36 + size).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16_u32.to_le_bytes());
        file.extend([1, 0]);
        file.extend(channels.to_le_bytes());
        file.extend(rate.to_le_bytes());
        file.extend((rate * u32::from(channels) * 2).to_le_bytes());
        file.extend((channels * 2).to_le_bytes());
        file.extend(16_u16.to_le_bytes());
        file.extend(b"data");
        file.extend(size.to_le_bytes());
        for at in 0..count {
            let wave = (at as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin();
            for _ in 0..channels {
                file.extend(((wave * 12_000.0) as i16).to_le_bytes());
            }
        }
        file
    }

    #[test]
    fn a_recording_becomes_a_voice_message() {
        for (rate, channels) in [(16_000, 1), (44_100, 2)] {
            let voice = of(wav(2.4, rate, channels)).unwrap();
            assert_eq!(voice.seconds, 3);
            assert!(voice.bytes.len() < 12_000);
            let (sound, channels) = read_ogg(&voice.bytes).unwrap();
            assert_eq!(channels, 1);
            let lasts = sound.samples.len() as f32 / sound.rate as f32;
            assert!((lasts - 2.4).abs() < 0.01, "{lasts}");
            let loudest = sound.samples.iter().copied().fold(0.0, f32::max);
            assert!((0.3..0.45).contains(&loudest), "{loudest}");

            // What is a voice message already goes out as it is.
            let same = of(voice.bytes.clone()).unwrap();
            assert!(same.bytes == voice.bytes && same.seconds == 3);
        }
        assert!(of(b"ID3 another kind of sound".to_vec()).is_none());
        assert!(of(b"RIFF\0\0\0\0WAVEdata\xff\xff\xff\xff".to_vec()).is_none());
    }
}
