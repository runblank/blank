//! Opens the computer's loudspeaker and plays the sound that it is given.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use blank_mic::{After, STALLED, STALLED_IN_DOUBT, resample::Resampler};
use cpal::{
    FromSample, SampleFormat, SizedSample, Stream, SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

use crate::{BLOCK, Block, RATE, lock};

/// How long to wait for the loudspeaker to play before looking whether it was closed.
const WAIT: Duration = Duration::from_millis(50);

/// How long to wait before a lost loudspeaker is opened again.
const REOPEN_WAIT: Duration = Duration::from_millis(200);

/// How many times in a row it doesn't open before that is told.
const TRIES: u32 = 5;

/// The most blocks that lie ready in case the computer is busy.
const MOST_SPARE: usize = 5;

/// A loudspeaker that plays. Dropping it closes the loudspeaker.
pub struct Speaker {
    over: Arc<AtomicBool>,
}

impl Speaker {
    /// Plays what `fill` puts into each block, on the loudspeaker the computer uses at that
    /// moment. `works` hears when none can be opened, and when one plays again.
    pub fn start(
        fill: impl FnMut(&mut Block) + Send + 'static,
        works: impl FnMut(bool) + Send + 'static,
    ) -> Self {
        let over = Arc::new(AtomicBool::new(false));
        let closed = over.clone();
        let thread = thread::Builder::new().name("loudspeaker".into());
        if let Err(error) = thread.spawn(move || keep_open(fill, works, &closed)) {
            tracing::warn!(%error, "the loudspeaker could not be started");
        }
        Self { over }
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
    }
}

/// Plays until it is over. When a headset is put on or taken off, the loudspeaker is opened
/// afresh.
fn keep_open(
    mut fill: impl FnMut(&mut Block),
    mut works: impl FnMut(bool),
    over: &Arc<AtomicBool>,
) {
    let mut tries = 0;
    while !over.load(Ordering::Relaxed) {
        let played = open().is_ok_and(|opened| {
            let told = tries > TRIES;
            opened.play(&mut fill, over, &mut || {
                if told {
                    works(true);
                }
            })
        });
        tries = if played { 0 } else { tries + 1 };
        if tries == TRIES {
            works(false);
            tries += 1;
        }
        thread::sleep(REOPEN_WAIT);
    }
}

/// Sound on its way to the loudspeaker, one channel at the loudspeaker's own rate.
#[derive(Default)]
struct Queue {
    sound: Mutex<VecDeque<f32>>,
    played: Condvar,
    /// The most samples that were asked for at once.
    asked: AtomicUsize,
    /// How often there was not enough.
    dry: AtomicUsize,
}

/// An open loudspeaker.
struct Opened {
    _stream: Stream,
    rate: u32,
    queue: Arc<Queue>,
    errors: Receiver<After>,
}

/// Opens the loudspeaker that the computer uses now.
fn open() -> Result<Opened, cpal::Error> {
    let none = || cpal::Error::with_message(cpal::ErrorKind::DeviceNotAvailable, "none");
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or_else(none)?;
    let config = device.default_output_config()?;
    let queue = Arc::new(Queue::default());
    let (tell, errors) = mpsc::channel();
    let build = match config.sample_format() {
        SampleFormat::I8 => build::<i8>,
        SampleFormat::I16 => build::<i16>,
        SampleFormat::I24 => build::<cpal::I24>,
        SampleFormat::I32 => build::<i32>,
        SampleFormat::I64 => build::<i64>,
        SampleFormat::U8 => build::<u8>,
        SampleFormat::U16 => build::<u16>,
        SampleFormat::U24 => build::<cpal::U24>,
        SampleFormat::U32 => build::<u32>,
        SampleFormat::U64 => build::<u64>,
        SampleFormat::F64 => build::<f64>,
        _ => build::<f32>,
    };
    let stream = build(&device, &config, queue.clone(), tell)?;
    stream.play()?;
    Ok(Opened {
        _stream: stream,
        rate: config.sample_rate(),
        queue,
        errors,
    })
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &SupportedStreamConfig,
    queue: Arc<Queue>,
    tell: Sender<After>,
) -> Result<Stream, cpal::Error> {
    let channels = usize::from(config.channels()).max(1);
    device.build_output_stream(
        blank_mic::quickly(config),
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| queue.give(data, channels),
        move |error| {
            tell.send(blank_mic::after(&error)).ok();
        },
        None,
    )
}

impl Queue {
    /// Gives the loudspeaker what it asks for, and silence when there is not enough.
    fn give<T: SizedSample + FromSample<f32>>(&self, data: &mut [T], channels: usize) {
        let moments = data.len() / channels;
        self.asked.fetch_max(moments, Ordering::Relaxed);
        let mut sound = lock(&self.sound);
        if sound.len() < moments {
            self.dry.fetch_add(1, Ordering::Relaxed);
        }
        for moment in data.chunks_mut(channels) {
            let sample = sound.pop_front().unwrap_or_default().clamp(-1.0, 1.0);
            for (channel, place) in moment.iter_mut().enumerate() {
                // The channels behind the first two are in the back of the room, or deep.
                let sample = if channel < 2 { sample } else { 0.0 };
                *place = T::from_sample(sample);
            }
        }
        drop(sound);
        self.played.notify_one();
    }
}

impl Opened {
    /// Plays what `fill` gives until it is over or the loudspeaker is gone. Gives whether
    /// anything was played, and calls `plays` once it is.
    fn play(
        self,
        fill: &mut impl FnMut(&mut Block),
        over: &AtomicBool,
        plays: &mut dyn FnMut(),
    ) -> bool {
        let mut resampler = (self.rate != RATE).then(|| Resampler::new(RATE, self.rate));
        let one = BLOCK * self.rate as usize / RATE as usize;
        let mut block = [0.0; BLOCK];
        let mut played = false;
        let (mut last, mut patience) = (Instant::now(), STALLED);
        while !over.load(Ordering::Relaxed) && last.elapsed() < patience {
            match self.errors.try_recv() {
                Ok(After::IsOver) => break,
                Ok(After::InDoubt) => patience = STALLED_IN_DOUBT,
                Ok(After::GoesOn) | Err(_) => {}
            }
            // The first times it asks there can't be enough yet.
            let dry = self.queue.dry.load(Ordering::Relaxed).saturating_sub(2);
            let enough = self.queue.asked.load(Ordering::Relaxed) + one * (1 + dry.min(MOST_SPARE));
            let sound = lock(&self.queue.sound);
            if sound.len() >= enough {
                let waited = self.queue.played.wait_timeout(sound, WAIT);
                if waited.is_ok_and(|(_, waited)| waited.timed_out()) {
                    continue;
                }
                (last, patience) = (Instant::now(), STALLED);
                if !played {
                    played = true;
                    plays();
                }
                continue;
            }
            drop(sound);
            fill(&mut block);
            let ready = match &mut resampler {
                Some(resampler) => resampler.push(&block),
                None => block.to_vec(),
            };
            lock(&self.queue.sound).extend(ready);
        }
        played
    }
}
