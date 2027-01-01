//! One call on this computer, from opening the microphone to hanging up.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use blank_mic::Mic;

use crate::{
    BLOCK, Block, RATE,
    clean::Cleaner,
    connection::{Connection, Told},
    incoming::Incoming,
    lock,
    outgoing::Outgoing,
    speaker::Speaker,
    tone::{Playing, Tone},
};

/// How long to wait for the microphone before silence is sent in its place. Without anything
/// for 30 seconds WhatsApp hangs up.
const QUIET: Duration = Duration::from_millis(100);

/// How long to wait before a microphone that went away is looked for again.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// How many times the loudness of a voice is counted for the screen.
const LOUDNESS: f32 = 3.0;

/// What a call tells. It comes from other threads, so hand it over and return.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The microphone is open. Now the call can be taken with [`Call::take`] or made with
    /// [`Call::make`].
    Ready,
    /// What this computer says of its sound, for Meta: its answer to the offer of a call that
    /// was taken, or its own offer for one that is made.
    Ours(String),
    /// This computer and Meta are connected. Nobody hears this person before [`Call::speak`].
    Connected,
    /// What is wrong now, or nothing any more.
    Problem(Option<Problem>),
}

/// What can go wrong with the sound of a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The person or the computer doesn't let Blank use the microphone.
    Refused,
    /// There is no microphone. In a call the others are still heard, and a microphone that is
    /// plugged in is used.
    NoMicrophone,
    /// There is no loudspeaker. One that is plugged in is used.
    NoLoudspeaker,
    /// There is no connection with Meta, or not any more. The call is over.
    Lost,
}

/// The sound of one call. Dropping it hangs up.
pub struct Call {
    shared: Arc<Shared>,
    _speaker: Speaker,
}

struct Shared {
    tell: Box<dyn Fn(Event) + Send + Sync>,
    cleaner: Cleaner,
    incoming: Mutex<Option<Incoming>>,
    connection: Mutex<Option<Connection>>,
    over: AtomicBool,
    muted: AtomicBool,
    speaks: AtomicBool,
    /// It rings at the other person, and this one hears it.
    rings: AtomicBool,
    level: AtomicU32,
    /// The microphone or the loudspeaker went away.
    no_microphone: AtomicBool,
    no_loudspeaker: AtomicBool,
}

impl Call {
    /// Opens the microphone and the loudspeaker, and asks the person for the microphone when
    /// the computer wants that. Returns at once; [`Event::Ready`] says when a call can begin,
    /// and a [`Problem`] before it that none can.
    pub fn open(tell: impl Fn(Event) + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared {
            tell: Box::new(tell),
            cleaner: Cleaner::default(),
            incoming: Mutex::new(Incoming::new(Instant::now())),
            connection: Mutex::new(None),
            over: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            speaks: AtomicBool::new(false),
            rings: AtomicBool::new(false),
            level: AtomicU32::new(0),
            no_microphone: AtomicBool::new(false),
            no_loudspeaker: AtomicBool::new(false),
        });
        let heard = shared.clone();
        let thread = thread::Builder::new().name("call microphone".into());
        if let Err(error) = thread.spawn(move || heard.keep_listening()) {
            tracing::warn!(%error, "the microphone could not be started");
        }
        let (plays, told) = (shared.clone(), shared.clone());
        let mut ringing = Playing::new(Tone::Calling);
        let fill = move |block: &mut Block| plays.play(block, &mut ringing);
        let speaker = Speaker::start(fill, move |works| {
            told.no_loudspeaker.store(!works, Ordering::Relaxed);
            told.tell_what_is_missing();
        });
        Self {
            shared,
            _speaker: speaker,
        }
    }

    /// Takes a call with Meta's offer. Its answer comes as [`Event::Ours`].
    pub fn take(&self, offer: String) {
        self.connect(Some(offer));
    }

    /// Makes a call. Its offer comes as [`Event::Ours`]; give Meta's answer to
    /// [`Call::answered`].
    pub fn make(&self) {
        self.connect(None);
    }

    fn connect(&self, offer: Option<String>) {
        let shared = self.shared.clone();
        let told = move |told| shared.told(told);
        *lock(&self.shared.connection) = Some(Connection::open(offer, told));
    }

    /// Connects with Meta after its answer to a call that was made. From now on this person
    /// hears it ring, until the other one speaks or [`Call::speak`].
    pub fn answered(&self, answer: String) {
        self.shared.rings.store(true, Ordering::Relaxed);
        if let Some(connection) = &*lock(&self.shared.connection) {
            connection.answered(answer);
        }
    }

    /// Lets the other person hear this one. Not before the call is taken on both sides, because
    /// WhatsApp counts a call as taken with the first sound.
    pub fn speak(&self) {
        self.shared.rings.store(false, Ordering::Relaxed);
        self.shared.speaks.store(true, Ordering::Relaxed);
    }

    /// Keeps this person from being heard, or lets them be heard again.
    pub fn mute(&self, muted: bool) {
        self.shared.muted.store(muted, Ordering::Relaxed);
    }

    /// Whether this person is muted.
    pub fn is_muted(&self) -> bool {
        self.shared.muted.load(Ordering::Relaxed)
    }

    /// How loud this person is now, from 0 to 1. Nothing while they are muted.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.shared.level.load(Ordering::Relaxed))
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        self.shared.over.store(true, Ordering::Relaxed);
        lock(&self.shared.connection).take();
    }
}

impl Shared {
    fn told(&self, told: Told) {
        // Nothing is heard of a call after it was hung up.
        if self.over.load(Ordering::Relaxed) {
            return;
        }
        match told {
            Told::Ours(ours) => (self.tell)(Event::Ours(ours)),
            Told::Connected => (self.tell)(Event::Connected),
            Told::Lost => (self.tell)(Event::Problem(Some(Problem::Lost))),
            Told::Heard(packet) => {
                if let Some(incoming) = &mut *lock(&self.incoming) {
                    incoming.take(packet, Instant::now());
                }
            }
        }
    }

    /// Tells which device is missing in the call. Without a microphone nobody hears this person,
    /// so that comes first.
    fn tell_what_is_missing(&self) {
        let missing = [
            (&self.no_microphone, Problem::NoMicrophone),
            (&self.no_loudspeaker, Problem::NoLoudspeaker),
        ];
        let missing = missing
            .iter()
            .find(|(gone, _)| gone.load(Ordering::Relaxed));
        (self.tell)(Event::Problem(missing.map(|(_, problem)| *problem)));
    }

    /// What the loudspeaker plays next: the other person, or that it rings there.
    fn play(&self, block: &mut Block, ringing: &mut Playing) {
        block.fill(0.0);
        let mut incoming = lock(&self.incoming);
        match &mut *incoming {
            Some(incoming) if incoming.began() => incoming.fill(block, Instant::now()),
            _ if self.rings.load(Ordering::Relaxed) => ringing.fill(block),
            _ => {}
        }
        drop(incoming);
        self.cleaner.plays(block);
    }

    /// Listens to this person until the call is over. A microphone that goes away is looked for
    /// again.
    fn keep_listening(&self) {
        let Some(mut outgoing) = Outgoing::new() else {
            (self.tell)(Event::Problem(Some(Problem::NoMicrophone)));
            return;
        };
        let (mut ready, mut lost) = (false, false);
        while !self.over.load(Ordering::Relaxed) {
            let (tell, told) = mpsc::channel();
            let mic = Mic::start_at(RATE, BLOCK, move |event| {
                tell.send(event).ok();
            });
            let why = self.listen(&told, &mut outgoing, || {
                if !ready {
                    (self.tell)(Event::Ready);
                } else if lost {
                    self.no_microphone.store(false, Ordering::Relaxed);
                    self.tell_what_is_missing();
                }
                (ready, lost) = (true, false);
            });
            drop(mic);
            let Some(why) = why else {
                return;
            };
            if !ready {
                (self.tell)(Event::Problem(Some(why)));
                return;
            }
            if !lost {
                self.no_microphone.store(true, Ordering::Relaxed);
                self.tell_what_is_missing();
            }
            lost = true;
            self.wait(&mut outgoing);
        }
    }

    /// Hands on what one microphone hears, and calls `hears` with the first sound of it. Gives
    /// why it ended, or nothing when the call is over.
    fn listen(
        &self,
        told: &Receiver<blank_mic::Event>,
        outgoing: &mut Outgoing,
        hears: impl FnOnce(),
    ) -> Option<Problem> {
        let mut hears = Some(hears);
        while !self.over.load(Ordering::Relaxed) {
            match told.recv_timeout(QUIET) {
                Ok(blank_mic::Event::Sound(sound)) => {
                    if let Some(hears) = hears.take() {
                        hears();
                    }
                    if let Ok(mut block) = Block::try_from(sound.samples.as_slice()) {
                        self.hear(&mut block, outgoing);
                    }
                }
                Ok(blank_mic::Event::Problem(problem)) => {
                    return Some(match problem {
                        blank_mic::Problem::Refused => Problem::Refused,
                        _ => Problem::NoMicrophone,
                    });
                }
                Err(RecvTimeoutError::Timeout) => self.send_silence(outgoing),
                Err(RecvTimeoutError::Disconnected) => return Some(Problem::NoMicrophone),
            }
        }
        None
    }

    /// Takes 10 ms of what the microphone heard.
    fn hear(&self, block: &mut Block, outgoing: &mut Outgoing) {
        self.cleaner.clean(block);
        if self.muted.load(Ordering::Relaxed) {
            block.fill(0.0);
        }
        let mean = block.iter().map(|sample| sample * sample).sum::<f32>() / BLOCK as f32;
        let level = (mean.sqrt() * LOUDNESS).clamp(0.0, 1.0);
        self.level.store(level.to_bits(), Ordering::Relaxed);
        self.say(block, outgoing);
    }

    fn say(&self, block: &Block, outgoing: &mut Outgoing) {
        if !self.speaks.load(Ordering::Relaxed) {
            return;
        }
        if let Some((voice, time)) = outgoing.pack(block, Instant::now())
            && let Some(connection) = &*lock(&self.connection)
        {
            connection.say(voice, time);
        }
    }

    fn send_silence(&self, outgoing: &mut Outgoing) {
        self.level.store(0, Ordering::Relaxed);
        for _ in 0..2 {
            self.say(&[0.0; BLOCK], outgoing);
        }
    }

    /// Waits until the microphone is looked for again.
    fn wait(&self, outgoing: &mut Outgoing) {
        let until = Instant::now() + LOOK_AGAIN;
        while Instant::now() < until && !self.over.load(Ordering::Relaxed) {
            self.send_silence(outgoing);
            thread::sleep(QUIET);
        }
    }
}
