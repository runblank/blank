//! Opens the computer's microphone and gives its sound in mono chunks, at 16 kHz for speech or
//! at another rate that is asked for.

pub mod resample;

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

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

/// How long to wait for sound before looking whether the microphone was closed.
const SOUND_WAIT: Duration = Duration::from_millis(50);

/// How long without any sound means that a microphone or a loudspeaker has stalled: longer than
/// a wireless headset takes to change to talking.
pub const STALLED: Duration = Duration::from_secs(3);

/// The same after an error that leaves open whether the sound goes on.
pub const STALLED_IN_DOUBT: Duration = Duration::from_millis(300);

/// How long to wait before a lost microphone is opened again.
const REOPEN_WAIT: Duration = Duration::from_millis(200);

/// How many times in a row a lost microphone is opened again without hearing anything.
const REOPEN_LIMIT: u32 = 5;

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
    /// Mono samples.
    pub samples: Vec<f32>,
    /// How loud the sound is, from 0 for quiet to 1 for the loudest.
    pub level: f32,
}

/// What the microphone tells while it is on.
pub enum Event {
    /// One chunk of sound.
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
    gate: Arc<Gate>,
}

impl Mic {
    /// Opens the computer's default microphone and hands each chunk of sound, or a
    /// problem, to `on_event`. It returns at once; the microphone is opened on a thread
    /// of its own.
    pub fn start(on_event: impl FnMut(Event) + Send + 'static) -> Mic {
        Self::start_at(RATE, CHUNK, on_event)
    }

    /// The same with `rate` samples a second and `chunk` of them at a time.
    pub fn start_at(rate: u32, chunk: usize, on_event: impl FnMut(Event) + Send + 'static) -> Mic {
        let gate = Gate::new();
        let worker_gate = gate.clone();
        let chunks = Chunks::new(rate, chunk);
        thread::spawn(move || open(chunks, Box::new(on_event), worker_gate));
        Mic { gate }
    }

    /// Tells the microphone to close and returns at once. No more events reach the
    /// callback after this.
    pub fn stop(self) {}
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.gate.close();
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

/// What the audio callbacks send to the microphone's thread.
enum Raw {
    /// Mono is mixed later; this holds the device's own channels.
    Sound(Vec<f32>),
    /// Something went wrong, and the sound may go on or not.
    InDoubt,
    /// The stream stopped working.
    Lost(Problem),
}

/// An open stream, and the form its sound arrives in.
struct Opened {
    _stream: Stream,
    channels: usize,
    rate: u32,
    raw: Receiver<Raw>,
}

/// Turns the device's sound into chunks, and remembers whether any arrived.
struct Chunks {
    /// How many samples a second are given out.
    rate: u32,
    /// How many samples one chunk holds.
    size: usize,
    pending: Vec<f32>,
    /// Whether the stream that is open now has given sound.
    heard: bool,
    /// Whether any stream has given sound.
    ever_heard: bool,
}

impl Chunks {
    fn new(rate: u32, size: usize) -> Self {
        // An empty chunk would be given out without end.
        let size = size.max(1);
        Self {
            rate,
            size,
            pending: Vec::with_capacity(size * 2),
            heard: false,
            ever_heard: false,
        }
    }
}

/// Opens the microphone on this thread and gives its sound out until it is closed.
///
/// A stream ends when a headset is put on or taken off, or changes its rate as it starts to
/// be talked into. The computer's microphone at that moment is then opened afresh.
fn open(mut chunks: Chunks, mut on_event: Box<dyn FnMut(Event) + Send>, gate: Arc<Gate>) {
    #[cfg(target_os = "macos")]
    match permission::ask(|| gate.is_closed()) {
        Some(true) => {}
        Some(false) => {
            gate.deliver(&mut *on_event, Event::Problem(Problem::Refused));
            return;
        }
        None => return,
    }
    let mut silent_tries = 0;
    while !gate.is_closed() {
        chunks.heard = false;
        let lost = match listen() {
            Ok(opened) => give_out(opened, &mut chunks, &mut *on_event, &gate),
            Err(problem) => Some(problem),
        };
        let Some(problem) = lost else {
            return;
        };
        silent_tries = if chunks.heard { 1 } else { silent_tries + 1 };
        let hopeless = match problem {
            Problem::Refused => true,
            Problem::NoMicrophone => !chunks.ever_heard,
            Problem::Other => false,
        };
        if hopeless || silent_tries > REOPEN_LIMIT {
            gate.deliver(&mut *on_event, Event::Problem(problem));
            return;
        }
        thread::sleep(REOPEN_WAIT);
    }
}

/// Opens the default microphone and starts taking its sound.
fn listen() -> Result<Opened, Problem> {
    let (tx, raw) = mpsc::channel();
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
    Ok(Opened {
        _stream: stream,
        channels,
        rate,
        raw,
    })
}

/// Builds an input stream in the device's own sample format. The callback only copies the
/// samples out, so it stays short; turning them into mono happens on a worker.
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
        quickly(config),
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let samples = data.iter().map(|&s| f32::from_sample(s)).collect();
            let _ = data_tx.send(Raw::Sound(samples));
        },
        move |error| {
            let _ = match after(&error) {
                After::GoesOn => return,
                After::InDoubt => tx.send(Raw::InDoubt),
                After::IsOver => tx.send(Raw::Lost(problem(&error))),
            };
        },
        None,
    )
}

/// Asks for the device's sound in pieces of 20 ms on Linux, where a sound server otherwise
/// gathers up to a second of it. Elsewhere the computer's own pieces are short.
pub fn quickly(config: &cpal::SupportedStreamConfig) -> cpal::StreamConfig {
    let mut asked = config.config();
    if cfg!(target_os = "linux")
        && let cpal::SupportedBufferSize::Range { min, max } = *config.buffer_size()
    {
        let piece = config.sample_rate() / 50;
        asked.buffer_size = cpal::BufferSize::Fixed(piece.clamp(min, max.max(min)));
    }
    asked
}

/// What becomes of a stream after an error.
pub enum After {
    GoesOn,
    InDoubt,
    IsOver,
}

/// What becomes of a stream after `error`. A short gap in the sound, or a stream that moved to
/// another device by itself, goes on. On a busy computer a sound server can answer such a gap
/// with an error of its own, and mostly goes on too.
pub fn after(error: &cpal::Error) -> After {
    use cpal::ErrorKind;
    match error.kind() {
        ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied => After::GoesOn,
        ErrorKind::BackendError => After::InDoubt,
        _ => After::IsOver,
    }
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

/// Mixes the stream's sound, changes its rate and gives it out in chunks. Gives why the
/// stream ended, or nothing when the microphone was closed.
fn give_out(
    opened: Opened,
    chunks: &mut Chunks,
    on_event: &mut dyn FnMut(Event),
    gate: &Gate,
) -> Option<Problem> {
    let channels = opened.channels.max(1);
    let other_rate = opened.rate != chunks.rate;
    let mut resampler = other_rate.then(|| Resampler::new(opened.rate, chunks.rate));
    let (mut heard, mut patience) = (Instant::now(), STALLED);
    while heard.elapsed() < patience {
        let message = opened.raw.recv_timeout(SOUND_WAIT);
        if gate.is_closed() {
            return None;
        }
        let samples = match message {
            Ok(Raw::Sound(samples)) => samples,
            Ok(Raw::InDoubt) => {
                patience = STALLED_IN_DOUBT;
                continue;
            }
            Ok(Raw::Lost(problem)) => return Some(problem),
            Err(RecvTimeoutError::Disconnected) => return Some(Problem::Other),
            Err(RecvTimeoutError::Timeout) => continue,
        };
        (heard, patience) = (Instant::now(), STALLED);
        chunks.heard = true;
        chunks.ever_heard = true;
        let mono: Vec<f32> = samples
            .chunks_exact(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32)
            .collect();
        chunks.pending.extend(match &mut resampler {
            Some(resampler) => resampler.push(&mono),
            None => mono,
        });
        while chunks.pending.len() >= chunks.size {
            let samples: Vec<f32> = chunks.pending.drain(..chunks.size).collect();
            let level = level(&samples);
            gate.deliver(on_event, Event::Sound(Sound { samples, level }));
        }
    }
    Some(Problem::Other)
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
