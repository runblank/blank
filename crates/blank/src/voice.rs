//! Everything between the bar, the microphone and the speech engine.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

use blank_mic::{Event as MicEvent, Mic, Problem};
use blank_speech::{Event as SpeechEvent, Listener};
use gpui::{Context, Entity, EventEmitter, Task, Window};

use crate::bar::Bar;

/// How long one listening may go on before it ends by itself.
const LISTENING_LIMIT: Duration = Duration::from_secs(10 * 60);
/// The small file in the voice folder that remembers the language last used.
const LANGUAGE_FILE: &str = "last-language";
/// The most hints the speech engine is given.
const MAX_HINTS: usize = 64;
/// The most characters one hint may have.
const MAX_HINT_CHARS: usize = 40;

/// What the voice tells the window.
#[derive(Clone, PartialEq, Eq)]
pub enum VoiceEvent {
    /// The words in the bar are ready to send.
    Send(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Listening,
    Stopping,
    AwaitingSend,
}

/// One window's microphone and speech listening.
pub struct Voice {
    bar: Entity<Bar>,
    generation: u64,
    phase: Phase,
    mic: Option<Mic>,
    mic_rx: Option<Receiver<(u64, MicEvent)>>,
    listener: Option<Arc<Listener>>,
    folder: Option<PathBuf>,
    started_at: Option<Instant>,
    /// Whether the pill is showing the message that a language did not download.
    download_failed: bool,
    tasks: Vec<Task<()>>,
}

impl Voice {
    pub fn new(bar: Entity<Bar>, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            bar,
            generation: 0,
            phase: Phase::Idle,
            mic: None,
            mic_rx: None,
            listener: None,
            folder: None,
            started_at: None,
            download_failed: false,
            tasks: Vec::new(),
        }
    }

    /// Whether a listening is under way or its last words are still arriving.
    pub fn is_busy(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// Whether the words in the bar are waiting to be sent after the last words arrive.
    pub fn is_awaiting_send(&self) -> bool {
        self.phase == Phase::AwaitingSend
    }

    /// Starts the microphone and the speech engine together, with the hints to listen for.
    pub fn start(&mut self, window: &mut Window, hints: Vec<String>, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.tasks.clear();
        self.download_failed = false;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let folder = crate::store::voice_folder();
        let last_language = folder
            .as_ref()
            .and_then(|folder| read_last_language(folder));
        let folder = folder.unwrap_or_else(|| std::env::temp_dir().join("blank-voice"));
        let hints = clean_hints(hints);
        self.folder = Some(folder.clone());

        self.bar.update(cx, |bar, cx| {
            bar.start_spoken(cx);
            bar.set_listening(true, cx);
        });

        let (tx, rx) = mpsc::channel();
        let mic = Mic::start(move |event| {
            let _ = tx.send((generation, event));
        });
        self.mic = Some(mic);
        self.mic_rx = Some(rx);

        let listener = Arc::new(Listener::start(folder, hints, last_language));
        self.listener = Some(listener.clone());
        self.started_at = Some(Instant::now());
        self.phase = Phase::Listening;
        self.bar.update(cx, |bar, _| bar.set_voice_busy(true));

        let speech = cx.spawn_in(window, async move |this, cx| {
            loop {
                let Some(event) = listener.recv().await else {
                    let _ = this.update(cx, |voice, cx| voice.speech_gone(generation, cx));
                    break;
                };
                let keep = this
                    .update(cx, |voice, cx| {
                        voice.speech(generation, event, cx);
                        voice.generation == generation
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        });
        let poll = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let keep = this
                    .update(cx, |voice, cx| voice.poll_mic(generation, cx))
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        });
        self.tasks.push(speech);
        self.tasks.push(poll);
        cx.notify();
    }

    /// Closes the microphone now and lets the last words arrive into the bar.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.phase != Phase::Listening {
            return;
        }
        let keep_message = self.download_failed;
        self.phase = Phase::Stopping;
        self.mic.take();
        self.hand_waiting_sound();
        if let Some(listener) = &self.listener {
            listener.finish();
        }
        self.bar.update(cx, |bar, cx| {
            if keep_message {
                bar.stop_with_message(cx);
            } else {
                bar.set_stopping(cx);
            }
        });
        cx.notify();
    }

    /// Closes the microphone, throws the listening away and takes the spoken words out.
    pub fn discard(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        self.phase = Phase::Idle;
        self.download_failed = false;
        self.mic.take();
        if let Some(listener) = self.listener.take() {
            listener.throw_away();
        }
        self.mic_rx.take();
        self.started_at = None;
        self.tasks.clear();
        self.bar.update(cx, |bar, cx| {
            bar.take_spoken(cx);
            bar.set_listening(false, cx);
            bar.set_voice_busy(false);
        });
        cx.notify();
    }

    /// Ends a listening without touching the words in the bar.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.is_busy() {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.phase = Phase::Idle;
        self.download_failed = false;
        self.mic.take();
        if let Some(listener) = self.listener.take() {
            listener.throw_away();
        }
        self.mic_rx.take();
        self.started_at = None;
        self.tasks.clear();
        self.bar.update(cx, |bar, cx| {
            bar.end_spoken(cx);
            bar.hide_voice(cx);
            bar.set_voice_busy(false);
        });
        cx.notify();
    }

    /// Closes the microphone and sends the words once the last words have arrived.
    pub fn send_when_done(&mut self, cx: &mut Context<Self>) {
        if self.download_failed {
            self.end_with_send(cx);
            return;
        }
        match self.phase {
            Phase::Listening => {
                self.phase = Phase::AwaitingSend;
                self.mic.take();
                self.hand_waiting_sound();
                if let Some(listener) = &self.listener {
                    listener.finish();
                }
                self.bar.update(cx, |bar, cx| bar.set_stopping(cx));
                cx.notify();
            }
            Phase::Stopping => {
                if let Some(listener) = &self.listener {
                    listener.finish();
                }
                self.phase = Phase::AwaitingSend;
                cx.notify();
            }
            _ => {}
        }
    }

    /// Ends a listening stuck on a failed download and sends what is in the bar.
    fn end_with_send(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        self.phase = Phase::Idle;
        self.download_failed = false;
        self.mic.take();
        if let Some(listener) = self.listener.take() {
            listener.throw_away();
        }
        self.mic_rx.take();
        self.started_at = None;
        self.tasks.clear();
        let mut send = None;
        self.bar.update(cx, |bar, cx| {
            bar.end_spoken(cx);
            let text = bar.text(cx);
            if !text.trim().is_empty() {
                send = Some(text);
            }
            bar.hide_voice(cx);
            bar.set_voice_busy(false);
        });
        if let Some(text) = send {
            cx.emit(VoiceEvent::Send(text));
        }
        cx.notify();
    }

    /// Tries a failed language pack download again.
    pub fn retry(&mut self, _cx: &mut Context<Self>) {
        if let Some(listener) = &self.listener {
            listener.retry();
        }
    }

    /// Opens the computer's microphone privacy settings.
    pub fn open_settings(&mut self, _cx: &mut Context<Self>) {
        blank_mic::open_privacy_page();
    }

    /// Hands sound already waiting from the microphone to the listener before the
    /// microphone is closed.
    fn hand_waiting_sound(&mut self) {
        let generation = self.generation;
        let mut chunks = Vec::new();
        if let Some(rx) = &self.mic_rx {
            while let Ok((at, event)) = rx.try_recv() {
                if at == generation
                    && let MicEvent::Sound(sound) = event
                {
                    chunks.push(sound.samples);
                }
            }
        }
        if let Some(listener) = &self.listener {
            for samples in chunks {
                listener.sound(&samples);
            }
        }
    }

    fn poll_mic(&mut self, generation: u64, cx: &mut Context<Self>) -> bool {
        if self.generation != generation {
            return false;
        }
        let mut events = Vec::new();
        let mut gone = false;
        if let Some(rx) = &self.mic_rx {
            loop {
                match rx.try_recv() {
                    Ok((at, event)) if at == generation => events.push(event),
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        gone = true;
                        break;
                    }
                }
            }
        }
        for event in events {
            match event {
                MicEvent::Sound(sound) => {
                    if self.phase == Phase::Listening {
                        if let Some(listener) = &self.listener {
                            listener.sound(&sound.samples);
                        }
                        self.bar
                            .update(cx, |bar, cx| bar.set_level(sound.level, cx));
                    }
                }
                MicEvent::Problem(problem) => self.mic_problem(problem, cx),
            }
        }
        if self.generation != generation || gone {
            return false;
        }
        if self.phase == Phase::Listening
            && self
                .started_at
                .is_some_and(|started| started.elapsed() >= LISTENING_LIMIT)
        {
            self.stop(cx);
            return false;
        }
        true
    }

    fn mic_problem(&mut self, problem: Problem, cx: &mut Context<Self>) {
        match problem {
            Problem::Refused | Problem::NoMicrophone => {
                tracing::warn!(
                    reason = match problem {
                        Problem::Refused => "refused",
                        _ => "missing",
                    },
                    "the microphone is not available"
                );
                self.generation = self.generation.wrapping_add(1);
                self.phase = Phase::Idle;
                self.mic.take();
                if let Some(listener) = self.listener.take() {
                    listener.throw_away();
                }
                self.mic_rx.take();
                self.started_at = None;
                self.bar.update(cx, |bar, cx| {
                    bar.set_listening(false, cx);
                    bar.show_microphone_off(cx);
                    bar.set_voice_busy(false);
                });
                cx.notify();
            }
            Problem::Other => {
                tracing::warn!("the microphone stopped working");
                self.stop(cx);
            }
        }
    }

    fn speech(&mut self, generation: u64, event: SpeechEvent, cx: &mut Context<Self>) {
        if generation != self.generation {
            return;
        }
        match event {
            SpeechEvent::Words { settled, unsettled } => {
                self.bar.update(cx, |bar, cx| {
                    bar.set_spoken(&settled, &unsettled, cx);
                    bar.show_wave(cx);
                });
            }
            SpeechEvent::StartOver => {
                self.bar.update(cx, |bar, cx| {
                    bar.clear_spoken(cx);
                    bar.show_wave(cx);
                });
            }
            SpeechEvent::GettingLanguage { name, done, total } => {
                self.download_failed = false;
                let progress = if total > 0 {
                    done as f32 / total as f32
                } else {
                    0.0
                };
                let finished = total > 0 && done >= total;
                self.bar.update(cx, |bar, cx| {
                    if finished {
                        bar.set_language_progress(1.0, cx);
                        bar.show_wave(cx);
                    } else {
                        bar.set_getting_language(name, cx);
                        bar.set_language_progress(progress, cx);
                    }
                });
            }
            SpeechEvent::LanguageKnown(code) => {
                self.remember_language(&code);
                self.bar.update(cx, |bar, cx| bar.show_wave(cx));
            }
            SpeechEvent::Finished => self.end_session(cx, true),
            SpeechEvent::DownloadFailed(name) => {
                self.download_failed = true;
                self.bar
                    .update(cx, |bar, cx| bar.show_download_failed(name, cx));
            }
            SpeechEvent::Failed(message) => {
                tracing::warn!(%message, "the listening failed");
                self.end_session(cx, false);
            }
        }
    }

    fn speech_gone(&mut self, generation: u64, cx: &mut Context<Self>) {
        if generation != self.generation {
            return;
        }
        tracing::warn!("the speech listener ended without finishing");
        self.end_session(cx, false);
    }

    fn end_session(&mut self, cx: &mut Context<Self>, may_send: bool) {
        let phase = std::mem::replace(&mut self.phase, Phase::Idle);
        self.download_failed = false;
        self.generation = self.generation.wrapping_add(1);
        self.mic.take();
        self.listener.take();
        self.mic_rx.take();
        self.started_at = None;
        let mut send = None;
        self.bar.update(cx, |bar, cx| {
            bar.end_spoken(cx);
            if may_send && phase == Phase::AwaitingSend {
                let text = bar.text(cx);
                if !text.trim().is_empty() {
                    send = Some(text);
                }
            }
            bar.hide_voice(cx);
            bar.set_voice_busy(false);
        });
        if let Some(text) = send {
            cx.emit(VoiceEvent::Send(text));
        }
        cx.notify();
    }

    fn remember_language(&self, code: &str) {
        let Some(folder) = &self.folder else {
            return;
        };
        if let Err(error) = write_last_language(folder, code) {
            tracing::warn!(%error, "the speech language could not be remembered");
        }
    }
}

impl EventEmitter<VoiceEvent> for Voice {}

/// Tidies the hints: no blanks, no doubles, none over 40 characters, at most 64.
pub fn clean_hints(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut hints: Vec<String> = Vec::new();
    for name in names {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let hint: String = name.chars().take(MAX_HINT_CHARS).collect();
        if !hints.contains(&hint) {
            hints.push(hint);
            if hints.len() == MAX_HINTS {
                break;
            }
        }
    }
    hints
}

fn read_last_language(folder: &Path) -> Option<String> {
    let code = fs::read_to_string(folder.join(LANGUAGE_FILE)).ok()?;
    let code = code.trim();
    (!code.is_empty()).then(|| code.to_string())
}

fn write_last_language(folder: &Path, code: &str) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    fs::write(folder.join(LANGUAGE_FILE), format!("{code}\n"))
}

/// Reads the language last used in the voice packs folder, for pictures and checks.
pub fn last_language(folder: &Path) -> Option<String> {
    read_last_language(folder)
}

/// The folder speech packs and the remembered language live in.
pub fn voice_folder() -> Option<PathBuf> {
    crate::store::voice_folder()
}
