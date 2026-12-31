//! Turns sound from the microphone's rate into 16 kHz, keeping its pitch and loudness.
//!
//! A windowed sinc filter does the change and the low-pass that stops higher sounds from
//! folding back down. The window is measured in periods of its cutoff so it is wide enough
//! to do its job at any rate.

/// The half width of the filter's window, in cutoff periods.
const WIDTH: f64 = 16.0;

/// Converts a stream of sound at one rate into a stream at another.
pub struct Resampler {
    /// How many input samples one output sample steps through.
    step: f64,
    /// Twice the cutoff frequency, in cycles per input sample: 1 or less.
    cutoff: f64,
    /// Half the window's width, in input samples.
    half: f64,
    /// Where the next output sample falls, in input samples from the start.
    next: f64,
    /// The input index that `buf[0]` is.
    offset: i64,
    /// Input samples still needed, with silence before the start.
    buf: Vec<f32>,
}

impl Resampler {
    /// A resampler that turns `input_rate` into `output_rate`.
    pub fn new(input_rate: u32, output_rate: u32) -> Resampler {
        let step = input_rate as f64 / output_rate as f64;
        let cutoff = (output_rate as f64 / input_rate as f64).min(1.0);
        let half = WIDTH / cutoff;
        let before = half.ceil() as usize + 1;
        Resampler {
            step,
            cutoff,
            half,
            next: 0.0,
            offset: -(before as i64),
            buf: vec![0.0; before],
        }
    }

    /// Gives the sound for these next input samples.
    pub fn push(&mut self, input: &[f32]) -> Vec<f32> {
        self.buf.extend_from_slice(input);
        let end = self.offset + self.buf.len() as i64;
        let mut out = Vec::new();
        while self.next + self.half < end as f64 {
            out.push(self.sample(self.next));
            self.next += self.step;
        }
        let keep_from = (self.next - self.half).floor() as i64 - 1;
        if keep_from > self.offset {
            let drop = ((keep_from - self.offset) as usize).min(self.buf.len());
            self.buf.drain(..drop);
            self.offset += drop as i64;
        }
        out
    }

    /// One output sample, at `at` input samples from the start.
    fn sample(&self, at: f64) -> f32 {
        let first = (at - self.half).ceil() as i64;
        let last = (at + self.half).floor() as i64;
        let mut sum = 0.0f64;
        let mut weight = 0.0f64;
        for index in first..=last {
            let Some(&value) = self.buf.get((index - self.offset) as usize) else {
                continue;
            };
            let h = self.filter(index as f64 - at);
            sum += value as f64 * h;
            weight += h;
        }
        if weight.abs() < 1e-12 {
            0.0
        } else {
            (sum / weight) as f32
        }
    }

    /// The filter's weight for an input sample `d` samples from the output's centre.
    fn filter(&self, d: f64) -> f64 {
        if d.abs() >= self.half {
            return 0.0;
        }
        let x = self.cutoff * d;
        let sinc = if x.abs() < 1e-12 {
            1.0
        } else {
            (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
        };
        let window = 0.5 * (1.0 + (std::f64::consts::PI * d / self.half).cos());
        self.cutoff * sinc * window
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 440 Hz tone at half the loudest level.
    fn tone(rate: u32, seconds: f64) -> Vec<f32> {
        let count = (rate as f64 * seconds) as usize;
        (0..count)
            .map(|i| {
                let angle = 2.0 * std::f64::consts::PI * 440.0 * i as f64 / rate as f64;
                (angle.sin() * 0.5) as f32
            })
            .collect()
    }

    /// How strongly `samples` at 16 kHz hold a sound at `hz`.
    fn strength(samples: &[f32], hz: f64) -> f64 {
        let mut re = 0.0;
        let mut im = 0.0;
        for (i, &s) in samples.iter().enumerate() {
            let angle = 2.0 * std::f64::consts::PI * hz * i as f64 / 16_000.0;
            re += s as f64 * angle.cos();
            im -= s as f64 * angle.sin();
        }
        (re * re + im * im).sqrt() / samples.len() as f64
    }

    #[test]
    fn a_tone_keeps_its_pitch_and_loudness() {
        for rate in [44_100u32, 48_000] {
            for chunk in [113usize, 1009] {
                let input = tone(rate, 0.5);
                let mut resampler = Resampler::new(rate, 16_000);
                let mut out = Vec::new();
                for piece in input.chunks(chunk) {
                    out.extend(resampler.push(piece));
                }
                let rms = (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt();
                assert!(
                    (rms - 0.5 / 2f32.sqrt()).abs() < 0.02,
                    "loudness {rms} from {rate} Hz in chunks of {chunk}"
                );
                let near = strength(&out, 440.0);
                let far = strength(&out, 600.0);
                assert!(
                    near > far * 20.0,
                    "pitch from {rate} Hz in chunks of {chunk}: {near} at 440, {far} at 600"
                );
            }
        }
    }
}
