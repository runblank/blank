//! Opens the computer's microphone and gives its sound in 16 kHz mono chunks for speech.

pub mod resample;

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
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

/// How long to wait for the person's answer before looking whether they gave up.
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

/// Whether the microphone was told to stop, and handing events to its callback.
struct Gate {
    closed: Mutex<bool>,
}

impl Gate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            closed: Mutex::new(false),
        })
    }

    fn close(&self) {
        *lock(&self.closed) = true;
    }

    fn is_closed(&self) -> bool {
        *lock(&self.closed)
    }

    fn deliver(&self, on_event: &mut dyn FnMut(Event), event: Event) {
        let closed = lock(&self.closed);
        if *closed {
            return;
        }
        on_event(event);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A microphone that is open. Dropping it closes the microphone.
pub struct Mic {
    stop: Option<Sender<()>>,
    gate: Arc<Gate>,
}

impl Mic {
    /// Opens the computer's default microphone and hands each chunk of sound, or a
    /// problem, to `on_event`. It returns at once; the microphone is opened on a thread
    /// of its own.
    pub fn start(on_event: impl FnMut(Event) + Send + 'static) -> Mic {
        let (stop_tx, stop_rx) = mpsc::channel();
        let gate = Gate::new();
        let worker_gate = gate.clone();
        thread::spawn(move || open(stop_rx, Box::new(on_event), worker_gate));
        Mic {
            stop: Some(stop_tx),
            gate,
        }
    }

    /// Tells the microphone to close and returns at once. No more events reach the
    /// callback after this.
    pub fn stop(mut self) {
        self.close();
    }

    fn close(&mut self) {
        self.gate.close();
        self.stop.take();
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
fn open(stop: Receiver<()>, mut on_event: Box<dyn FnMut(Event) + Send>, gate: Arc<Gate>) {
    if gate.is_closed() {
        return;
    }
    #[cfg(target_os = "macos")]
    match permission::ask(|| gate.is_closed()) {
        Some(true) => {}
        Some(false) => {
            gate.deliver(&mut *on_event, Event::Problem(Problem::Refused));
            return;
        }
        None => return,
    }
    let Some(opened) = open_stream(&gate, &mut on_event) else {
        return;
    };
    let (stream, channels, rate, raw_rx) = opened;
    if gate.is_closed() {
        drop(stream);
        return;
    }
    let worker_gate = gate.clone();
    let worker = thread::spawn(move || process(raw_rx, channels, rate, on_event, worker_gate));
    let _ = stop.recv();
    drop(stream);
    let _ = worker.join();
}

/// Opens a fresh input stream and the channel its sound arrives on.
fn open_stream(
    gate: &Gate,
    on_event: &mut Box<dyn FnMut(Event) + Send>,
) -> Option<(Stream, usize, u32, Receiver<Raw>)> {
    let (raw_tx, raw_rx) = mpsc::channel();
    match listen(raw_tx.clone()) {
        Ok((stream, channels, rate)) => {
            drop(raw_tx);
            Some((stream, channels, rate, raw_rx))
        }
        Err(problem) => {
            gate.deliver(&mut **on_event, Event::Problem(problem));
            None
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
    gate: Arc<Gate>,
) {
    let channels = channels.max(1);
    let mut resampler = Resampler::new(rate, RATE);
    let mut pending = Vec::with_capacity(CHUNK * 2);
    for message in raw {
        if gate.is_closed() {
            break;
        }
        match message {
            Raw::Sound(samples) => {
                let mono: Vec<f32> = samples
                    .chunks_exact(channels)
                    .map(|frame| frame.iter().sum::<f32>() / channels as f32)
                    .collect();
                pending.extend(resampler.push(&mono));
                while pending.len() >= CHUNK {
                    if gate.is_closed() {
                        return;
                    }
                    let samples: Vec<f32> = pending.drain(..CHUNK).collect();
                    let level = level(&samples);
                    gate.deliver(&mut *on_event, Event::Sound(Sound { samples, level }));
                }
            }
            Raw::Problem(problem) => {
                gate.deliver(&mut *on_event, Event::Problem(problem));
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
        reason = "AVFoundation is asked about the microphone through system calls"
    )]

    use std::sync::mpsc::{self, RecvTimeoutError};

    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, Bool};

    use super::ASK_WAIT;

    /// The microphone cannot be used.
    const RESTRICTED: isize = 1;
    /// The person said no.
    const DENIED: isize = 2;
    /// The microphone may be used.
    const ALLOWED: isize = 3;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        /// The system's own name for sound among the kinds of media.
        static AVMediaTypeAudio: *const AnyObject;
    }

    /// Whether Blank may use the microphone. The Mac asks the person when it has not yet,
    /// and this waits for their answer. Gives nothing when `given_up` says so first.
    ///
    /// The answer comes from the question itself: after a person allows the microphone, the
    /// Mac keeps telling a program that is already running that it was not asked yet.
    pub fn ask(given_up: impl Fn() -> bool) -> Option<bool> {
        match status() {
            ALLOWED => return Some(true),
            RESTRICTED | DENIED => return Some(false),
            _ => {}
        }
        let answer = request();
        loop {
            match answer.recv_timeout(ASK_WAIT) {
                Ok(allowed) => return Some(allowed),
                Err(RecvTimeoutError::Timeout) if given_up() => return None,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Some(false),
            }
        }
    }

    /// What the Mac holds about Blank and the microphone, without asking anyone.
    fn status() -> isize {
        unsafe {
            msg_send![
                objc2::class!(AVCaptureDevice),
                authorizationStatusForMediaType: AVMediaTypeAudio
            ]
        }
    }

    /// Has the Mac ask the person, or answer at once when they were asked before.
    fn request() -> mpsc::Receiver<bool> {
        let (tx, rx) = mpsc::channel();
        let answered = RcBlock::new(move |allowed: Bool| {
            let _ = tx.send(allowed.as_bool());
        });
        unsafe {
            let _: () = msg_send![
                objc2::class!(AVCaptureDevice),
                requestAccessForMediaType: AVMediaTypeAudio,
                completionHandler: &*answered
            ];
        }
        rx
    }
}
