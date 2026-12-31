//! Opens the computer's microphone and gives its sound in 16 kHz mono chunks for speech.

pub mod resample;

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
#[cfg(target_os = "macos")]
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream};

use resample::Resampler;

/// The rate of the sound given out: 16 kHz.
pub const RATE: u32 = 16_000;

/// How many samples one chunk holds: 512, about 32 ms.
pub const CHUNK: usize = 512;

/// How many times the sound's root-mean-square is counted as its loudness on the wave.
const LOUDNESS: f32 = 3.0;

/// How long to wait between looks at the computer's answer after it was asked.
#[cfg(target_os = "macos")]
const ASK_WAIT: Duration = Duration::from_millis(100);

/// Why the microphone did not work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The person or the computer would not let Blank use the microphone.
    Refused,
    /// There is no microphone to use.
    NoMicrophone,
    /// Something else went wrong.
    Other,
}

/// One stretch of sound from the microphone.
pub struct Sound {
    /// 16 kHz mono samples.
    pub samples: Vec<f32>,
    /// How loud the sound is, from 0 for quiet to 1 for the loudest.
    pub level: f32,
}

/// What the microphone tells while it is on.
pub enum Event {
    /// A chunk of sound about 32 ms long.
    Sound(Sound),
    /// The microphone stopped working, and why.
    Problem(Problem),
}

/// A microphone that is open. Dropping it closes the microphone.
pub struct Mic {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Mic {
    /// Opens the computer's default microphone and hands each chunk of sound, or a
    /// problem, to `on_event`. It returns at once; the microphone is opened on a thread
    /// of its own.
    pub fn start(on_event: impl FnMut(Event) + Send + 'static) -> Mic {
        let (stop_tx, stop_rx) = mpsc::channel();
        let thread = thread::spawn(move || open(stop_rx, Box::new(on_event)));
        Mic {
            stop: Some(stop_tx),
            thread: Some(thread),
        }
    }

    /// Closes the microphone now.
    pub fn stop(mut self) {
        self.close();
    }

    fn close(&mut self) {
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.close();
    }
}

/// Opens the computer's settings page where the microphone may be allowed or refused.
pub fn open_privacy_page() {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
        .spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", "ms-settings:privacy-microphone"])
        .spawn();
}

/// What the audio callback sends to its worker thread.
enum Raw {
    /// Mono is mixed later; this holds the device's own channels.
    Sound(Vec<f32>),
    /// The stream stopped working.
    Problem(Problem),
}

/// Sets the microphone up on this thread and keeps it open until asked to stop.
fn open(stop: Receiver<()>, mut on_event: Box<dyn FnMut(Event) + Send>) {
    #[cfg(target_os = "macos")]
    let asked = {
        let status = permission::status();
        if status == permission::RESTRICTED || status == permission::DENIED {
            on_event(Event::Problem(Problem::Refused));
            return;
        }
        status != permission::ALLOWED
    };
    let (raw_tx, raw_rx) = mpsc::channel();
    let (stream, channels, rate) = match listen(raw_tx.clone()) {
        Ok(opened) => opened,
        Err(problem) => {
            on_event(Event::Problem(problem));
            return;
        }
    };
    drop(raw_tx);
    #[cfg(target_os = "macos")]
    if asked && !wait_for_answer(&stop, &mut on_event) {
        drop(stream);
        return;
    }
    let worker = thread::spawn(move || process(raw_rx, channels, rate, on_event));
    let _ = stop.recv();
    drop(stream);
    let _ = worker.join();
}

/// Waits for the computer to answer the microphone's question, once the stream is open.
/// Gives false when the person stopped or the computer refused, telling about a refusal.
#[cfg(target_os = "macos")]
fn wait_for_answer(stop: &Receiver<()>, on_event: &mut Box<dyn FnMut(Event) + Send>) -> bool {
    loop {
        match stop.recv_timeout(ASK_WAIT) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => return false,
            Err(RecvTimeoutError::Timeout) => {}
        }
        match permission::status() {
            permission::ALLOWED => return true,
            permission::RESTRICTED | permission::DENIED => {
                on_event(Event::Problem(Problem::Refused));
                return false;
            }
            _ => {}
        }
    }
}

/// Opens the default microphone and starts giving its sound to `tx`.
fn listen(tx: Sender<Raw>) -> Result<(Stream, usize, u32), Problem> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or(Problem::NoMicrophone)?;
    let config = device
        .default_input_config()
        .map_err(|error| problem(&error))?;
    let channels = config.channels() as usize;
    let rate = config.sample_rate();
    let stream = match config.sample_format() {
        SampleFormat::I8 => build::<i8>(&device, &config, tx),
        SampleFormat::I16 => build::<i16>(&device, &config, tx),
        SampleFormat::I24 => build::<cpal::I24>(&device, &config, tx),
        SampleFormat::I32 => build::<i32>(&device, &config, tx),
        SampleFormat::I64 => build::<i64>(&device, &config, tx),
        SampleFormat::U8 => build::<u8>(&device, &config, tx),
        SampleFormat::U16 => build::<u16>(&device, &config, tx),
        SampleFormat::U24 => build::<cpal::U24>(&device, &config, tx),
        SampleFormat::U32 => build::<u32>(&device, &config, tx),
        SampleFormat::U64 => build::<u64>(&device, &config, tx),
        SampleFormat::F32 => build::<f32>(&device, &config, tx),
        SampleFormat::F64 => build::<f64>(&device, &config, tx),
        _ => return Err(Problem::Other),
    }
    .map_err(|error| problem(&error))?;
    stream.play().map_err(|error| problem(&error))?;
    Ok((stream, channels, rate))
}

/// Builds an input stream in the device's own sample format. The callback only copies the
/// samples out, so it stays short; turning them into 16 kHz mono happens on a worker.
fn build<T>(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    tx: Sender<Raw>,
) -> Result<Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let data_tx = tx.clone();
    device.build_input_stream(
        config.config(),
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let samples = data.iter().map(|&s| f32::from_sample(s)).collect();
            let _ = data_tx.send(Raw::Sound(samples));
        },
        move |_| {
            let _ = tx.send(Raw::Problem(Problem::Other));
        },
        None,
    )
}

/// Turns the microphone's problems into the three Blank shows.
fn problem(error: &cpal::Error) -> Problem {
    use cpal::ErrorKind;
    match error.kind() {
        ErrorKind::PermissionDenied => Problem::Refused,
        ErrorKind::DeviceNotAvailable
        | ErrorKind::HostUnavailable
        | ErrorKind::UnsupportedOperation => Problem::NoMicrophone,
        _ => Problem::Other,
    }
}

/// Mixes, lowers the rate and cuts the stream into chunks for `on_event`.
fn process(
    raw: Receiver<Raw>,
    channels: usize,
    rate: u32,
    mut on_event: Box<dyn FnMut(Event) + Send>,
) {
    let channels = channels.max(1);
    let mut resampler = Resampler::new(rate, RATE);
    let mut pending = Vec::with_capacity(CHUNK * 2);
    for message in raw {
        match message {
            Raw::Sound(samples) => {
                let mono: Vec<f32> = samples
                    .chunks_exact(channels)
                    .map(|frame| frame.iter().sum::<f32>() / channels as f32)
                    .collect();
                pending.extend(resampler.push(&mono));
                while pending.len() >= CHUNK {
                    let samples: Vec<f32> = pending.drain(..CHUNK).collect();
                    let level = level(&samples);
                    on_event(Event::Sound(Sound { samples, level }));
                }
            }
            Raw::Problem(problem) => {
                on_event(Event::Problem(problem));
                break;
            }
        }
    }
}

/// How loud a chunk is on the wave, from 0 to 1. Normal speech lands around 0.2 to 0.5
/// and a quiet room near 0.
fn level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let mean = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    (mean.sqrt() * LOUDNESS).clamp(0.0, 1.0)
}

/// Asks the Mac whether Blank may use the microphone.
#[cfg(target_os = "macos")]
mod permission {
    #![expect(
        unsafe_code,
        reason = "AVFoundation is asked about the microphone through a system call"
    )]

    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    /// The microphone cannot be used.
    pub const RESTRICTED: isize = 1;
    /// The person said no.
    pub const DENIED: isize = 2;
    /// The microphone may be used.
    pub const ALLOWED: isize = 3;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {}

    /// The computer's answer to whether Blank may use the microphone. A refused
    /// microphone gives silence from the stream, so this is asked instead.
    pub fn status() -> isize {
        // The media type for sound is the four-character code "soun".
        const SOUND: &[u8] = b"soun";
        const UTF8: usize = 4;
        let cls = objc2::class!(NSString);
        let alloc: *mut AnyObject = unsafe { msg_send![cls, alloc] };
        let media: *mut AnyObject = unsafe {
            msg_send![alloc, initWithBytes: SOUND.as_ptr(), length: SOUND.len(), encoding: UTF8]
        };
        let status: isize = unsafe {
            let answer =
                msg_send![objc2::class!(AVCaptureDevice), authorizationStatusForMediaType: media];
            let _: () = msg_send![media, release];
            answer
        };
        status
    }
}
