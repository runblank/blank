//! Listening to the microphone: sound in, words and language events out, on a thread of its own.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use blank_editors::fetch::FetchOutcome;
use flate2::read::GzDecoder;
use tinyasr::lid;
use tinyasr::{Event as AsrEvent, Files, Models, Options, Session, Word};

use crate::events::{Event, EventSender, Events};
use crate::packs;

/// Samples per second of the sound given to a listening.
pub const SAMPLE_RATE: u32 = 16_000;

/// At most ten minutes of sound are held.
const MAX_SAMPLES: usize = 10 * 60 * SAMPLE_RATE as usize;

/// Samples pushed into the recognizer at a time (100 ms).
const CHUNK: usize = 1600;

/// The first language try, in seconds.
const LID_FIRST: f32 = 1.5;
/// The gap between language tries, in seconds.
const LID_EVERY: f32 = 1.0;
/// How long after the first language guess a best guess is taken, in seconds.
const LID_LIMIT: f32 = 10.0;
/// The probability from which a language guess is sure.
const LID_SURE: f32 = 0.8;
/// The most sound the language finder is given, in samples (30 s).
const LID_MAX_SAMPLES: usize = 30 * SAMPLE_RATE as usize;

struct InboxState {
    audio: Vec<f32>,
    finish: bool,
    throw_away: bool,
    retry: bool,
}

struct Inbox {
    state: Mutex<InboxState>,
    wake: Condvar,
    cancel: AtomicBool,
}

impl Inbox {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(InboxState {
                audio: Vec::new(),
                finish: false,
                throw_away: false,
                retry: false,
            }),
            wake: Condvar::new(),
            cancel: AtomicBool::new(false),
        })
    }

    fn throw_away(&self) -> bool {
        lock(&self.state).throw_away
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One listening to the microphone.
///
/// Sound is given from any thread; events are awaited on the window's thread.
pub struct Listener {
    inbox: Arc<Inbox>,
    events: Events,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// Starts listening in `folder` for language packs, with up to 64 context phrases
    /// and the language used last time, if any.
    pub fn start(folder: PathBuf, hints: Vec<String>, last_language: Option<String>) -> Self {
        let hints: Vec<String> = hints.into_iter().take(64).collect();
        let (sender, events) = Events::pair();
        let inbox = Inbox::new();
        let worker_inbox = inbox.clone();
        let thread = thread::Builder::new()
            .name("blank-speech".to_string())
            .spawn(move || {
                let result = run(folder, hints, last_language, &worker_inbox, &sender);
                if let Stop::Failed(message) = result {
                    sender.send(Event::Failed(message));
                }
            })
            .ok();
        Self {
            inbox,
            events,
            thread,
        }
    }

    /// Gives sound: mono samples at 16 kHz, small chunks.
    pub fn sound(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let mut state = lock(&self.inbox.state);
        let room = MAX_SAMPLES.saturating_sub(state.audio.len());
        if room > 0 {
            let count = samples.len().min(room);
            state.audio.extend_from_slice(&samples[..count]);
        }
        drop(state);
        self.inbox.wake.notify_all();
    }

    /// Ends the listening after writing out everything said.
    pub fn finish(&self) {
        lock(&self.inbox.state).finish = true;
        self.inbox.wake.notify_all();
    }

    /// Ends the listening at once, dropping held sound and any download.
    pub fn throw_away(&self) {
        self.inbox.cancel.store(true, Ordering::Relaxed);
        lock(&self.inbox.state).throw_away = true;
        self.inbox.wake.notify_all();
    }

    /// Tries a failed language pack download again; the sound is still held.
    pub fn retry(&self) {
        lock(&self.inbox.state).retry = true;
        self.inbox.wake.notify_all();
    }

    /// Waits for the next event. Gives `None` after the listening ended.
    pub fn recv(&self) -> crate::events::Recv<'_> {
        self.events.recv()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.throw_away();
        self.thread.take();
    }
}

enum Stop {
    Done,
    Cancelled,
    Failed(String),
}

struct LidTrying {
    next_at: f32,
    found_at: Option<f32>,
    best: Option<(String, f32)>,
}

enum Known {
    Sure,
    BestGuess,
    Unconfirmed,
}

struct Choice {
    code: String,
    lid: Option<LidTrying>,
    known: Known,
}

enum Chosen {
    Language(Choice),
    NoSpeech,
    Cancelled,
}

enum Live {
    Done,
    Cancelled,
    Switch(String),
}

fn worker_threads() -> usize {
    let cores = thread::available_parallelism().map_or(1, |n| n.get());
    (cores / 2).clamp(1, 4)
}

fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = GzDecoder::new(bytes);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|error| format!("could not read a speech asset: {error}"))?;
    Ok(out)
}

fn same_language(a: &str, b: &str) -> bool {
    match (packs::normalize_code(a), packs::normalize_code(b)) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => a.eq_ignore_ascii_case(b),
    }
}

fn snapshot(inbox: &Inbox, end: usize) -> Vec<f32> {
    let state = lock(&inbox.state);
    let end = end.min(state.audio.len());
    let start = end.saturating_sub(LID_MAX_SAMPLES);
    state.audio[start..end].to_vec()
}

fn choose_language(
    last: Option<String>,
    inbox: &Inbox,
    lid: &mut lid::Model,
    candidates: &[&str],
) -> Chosen {
    let mut next_at = LID_FIRST;
    let mut best: Option<(String, f32)> = None;
    let mut found_at: Option<f32> = None;
    loop {
        let (len, finish) = {
            let mut state = lock(&inbox.state);
            loop {
                if state.throw_away {
                    return Chosen::Cancelled;
                }
                let secs = state.audio.len() as f32 / SAMPLE_RATE as f32;
                if state.finish || secs >= next_at {
                    break (state.audio.len(), state.finish);
                }
                state = inbox
                    .wake
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };
        let secs = len as f32 / SAMPLE_RATE as f32;
        let audio = snapshot(inbox, len);
        let detected = lid.detect(&audio, candidates);
        if let Some((code, probability)) = &detected
            && best
                .as_ref()
                .is_none_or(|(_, best_p)| *probability > *best_p)
        {
            best = Some((code.clone(), *probability));
        }
        if let Some(last_code) = &last {
            match &detected {
                Some((code, probability)) if *probability >= LID_SURE => {
                    let code = if same_language(code, last_code) {
                        last_code.clone()
                    } else {
                        code.clone()
                    };
                    return Chosen::Language(Choice {
                        code,
                        lid: None,
                        known: Known::Sure,
                    });
                }
                _ => {
                    let trying = LidTrying {
                        next_at: secs + LID_EVERY,
                        found_at: detected.as_ref().map(|_| secs),
                        best,
                    };
                    return Chosen::Language(Choice {
                        code: last_code.clone(),
                        lid: Some(trying),
                        known: Known::Unconfirmed,
                    });
                }
            }
        }
        if let Some((code, probability)) = &detected {
            found_at.get_or_insert(secs);
            if *probability >= LID_SURE {
                return Chosen::Language(Choice {
                    code: code.clone(),
                    lid: None,
                    known: Known::Sure,
                });
            }
        }
        if finish {
            return match best {
                Some((code, _)) => Chosen::Language(Choice {
                    code,
                    lid: None,
                    known: Known::BestGuess,
                }),
                None => Chosen::NoSpeech,
            };
        }
        if found_at.is_some_and(|found| secs >= found + LID_LIMIT) {
            return match best {
                Some((code, _)) => Chosen::Language(Choice {
                    code,
                    lid: None,
                    known: Known::BestGuess,
                }),
                None => Chosen::NoSpeech,
            };
        }
        next_at = secs + LID_EVERY;
    }
}

fn obtain_pack(
    folder: &Path,
    lang: &str,
    inbox: &Inbox,
    sender: &EventSender,
) -> Result<PathBuf, Stop> {
    let Some(pack) = packs::pack_for(lang) else {
        return Err(Stop::Failed(format!("no speech pack for language {lang}")));
    };
    let path = packs::unpacked_path(folder, pack);
    if path.is_file() {
        return Ok(path);
    }
    let name = packs::language_name(lang).unwrap_or(lang).to_string();
    loop {
        if inbox.throw_away() {
            return Err(Stop::Cancelled);
        }
        sender.send(Event::GettingLanguage {
            name: name.clone(),
            done: 0,
            total: pack.size,
        });
        let mut progress = |done: u64, total: u64| {
            sender.send(Event::GettingLanguage {
                name: name.clone(),
                done,
                total,
            });
        };
        match packs::ensure_pack(folder, pack, &mut progress, &inbox.cancel) {
            Ok(path) => return Ok(path),
            Err(FetchOutcome::Cancelled) => return Err(Stop::Cancelled),
            Err(_) => {
                sender.send(Event::DownloadFailed(name.clone()));
                let mut state = lock(&inbox.state);
                loop {
                    if state.throw_away {
                        return Err(Stop::Cancelled);
                    }
                    if state.retry {
                        state.retry = false;
                        break;
                    }
                    state = inbox
                        .wake
                        .wait(state)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
            }
        }
    }
}

fn load_models(path: &Path, vad: &[u8], threads: usize) -> Result<Models, String> {
    let asr = fs::read(path).map_err(|error| format!("could not read a speech pack: {error}"))?;
    let mut models = Models::load(Files { asr: &asr, vad }).map_err(str::to_string)?;
    models.set_threads(threads);
    Ok(models)
}

fn format_words(words: &[Word], has_previous: bool) -> String {
    let mut out = String::new();
    for (index, word) in words.iter().enumerate() {
        let space = if index == 0 {
            has_previous && !word.join
        } else {
            !word.join
        };
        if space {
            out.push(' ');
        }
        out.push_str(&word.text);
    }
    out
}

/// Removes a stray apostrophe directly after the last sentence's end mark.
fn clean_end_mark(mut text: String) -> String {
    if text.ends_with('\'') {
        let before = &text[..text.len() - 1];
        if before.ends_with(['.', '?', '!']) {
            text.pop();
            return text;
        }
    }
    if text.ends_with('.') {
        let before = &text[..text.len() - 1];
        if let Some(rest) = before.strip_suffix('\'')
            && rest.ends_with(['.', '?', '!'])
        {
            return format!("{rest}.");
        }
    }
    text
}

struct WordsState {
    committed: Vec<Word>,
    partial: Vec<Word>,
    emitted: usize,
    shown_unsettled: String,
    /// Whether a stray apostrophe after a sentence mark is cleaned from the text.
    clean_end: bool,
}

impl WordsState {
    fn new(lang: &str) -> Self {
        let clean_end = matches!(
            lang.split(['-', '_']).next(),
            Some("ta" | "te" | "kn" | "ml")
        );
        Self {
            committed: Vec::new(),
            partial: Vec::new(),
            emitted: 0,
            shown_unsettled: String::new(),
            clean_end,
        }
    }

    fn apply(&mut self, events: Vec<AsrEvent>, sender: &EventSender) {
        for event in events {
            match event {
                AsrEvent::Commit(words) => self.committed.extend(words),
                AsrEvent::Partial { open, tail } => {
                    self.partial = open;
                    self.partial.extend(tail);
                }
                AsrEvent::Replace(words) => {
                    sender.send(Event::StartOver);
                    self.committed = words;
                    self.emitted = 0;
                    self.partial.clear();
                }
                AsrEvent::Eou { .. } => {}
            }
        }
        self.flush(sender);
    }

    fn flush(&mut self, sender: &EventSender) {
        let mut settled = if self.emitted < self.committed.len() {
            let text = format_words(&self.committed[self.emitted..], self.emitted > 0);
            self.emitted = self.committed.len();
            text
        } else {
            String::new()
        };
        let mut unsettled = format_words(&self.partial, !self.committed.is_empty());
        if self.clean_end {
            settled = clean_end_mark(settled);
            unsettled = clean_end_mark(unsettled);
        }
        if !settled.is_empty() || unsettled != self.shown_unsettled {
            self.shown_unsettled = unsettled.clone();
            sender.send(Event::Words { settled, unsettled });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_live(
    models: &Models,
    lang: &str,
    hints: &[String],
    inbox: &Inbox,
    sender: &EventSender,
    lid: &mut lid::Model,
    candidates: &[&str],
    mut lid_trying: Option<LidTrying>,
) -> Result<Live, String> {
    let mut session = Session::new(models, lang, Options::default())?;
    if !hints.is_empty() {
        let refs: Vec<&str> = hints.iter().map(String::as_str).collect();
        session.set_context_phrases(&refs, 0.0);
    }
    let mut words = WordsState::new(lang);
    let mut processed = 0usize;
    const NONE: [f32; CHUNK] = [0.0; CHUNK];
    let mut chunk = NONE;
    loop {
        let (target, finish) = {
            let mut state = lock(&inbox.state);
            loop {
                if state.throw_away {
                    return Ok(Live::Cancelled);
                }
                let len = state.audio.len();
                if len > processed || state.finish {
                    break (len, state.finish);
                }
                state = inbox
                    .wake
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };
        while processed < target {
            if inbox.throw_away() {
                return Ok(Live::Cancelled);
            }
            let end = (processed + CHUNK).min(target);
            let count = end - processed;
            {
                let state = lock(&inbox.state);
                chunk[..count].copy_from_slice(&state.audio[processed..end]);
            }
            processed = end;
            let events = session.push(&chunk[..count]);
            words.apply(events, sender);
            if let Some(trying) = lid_trying.as_mut() {
                let secs = processed as f32 / SAMPLE_RATE as f32;
                if secs >= trying.next_at {
                    let audio = snapshot(inbox, processed);
                    let detected = lid.detect(&audio, candidates);
                    if let Some((code, probability)) = &detected {
                        trying.found_at.get_or_insert(secs);
                        if trying
                            .best
                            .as_ref()
                            .is_none_or(|(_, best_p)| *probability > *best_p)
                        {
                            trying.best = Some((code.clone(), *probability));
                        }
                    }
                    if let Some((code, probability)) = &detected
                        && *probability >= LID_SURE
                    {
                        if same_language(code, lang) {
                            let known = packs::normalize_code(code)
                                .unwrap_or(code.as_str())
                                .to_string();
                            sender.send(Event::LanguageKnown(known));
                            lid_trying = None;
                        } else {
                            return Ok(Live::Switch(code.clone()));
                        }
                    } else if trying
                        .found_at
                        .is_some_and(|found| secs >= found + LID_LIMIT)
                    {
                        lid_trying = None;
                    } else if let Some(trying) = lid_trying.as_mut() {
                        trying.next_at = secs + LID_EVERY;
                    }
                }
            }
        }
        if finish {
            let events = session.finish();
            words.apply(events, sender);
            words.partial.clear();
            words.flush(sender);
            sender.send(Event::Finished);
            return Ok(Live::Done);
        }
    }
}

fn run(
    folder: PathBuf,
    hints: Vec<String>,
    last_language: Option<String>,
    inbox: &Inbox,
    sender: &EventSender,
) -> Stop {
    let vad = match gunzip(include_bytes!("../assets/silero_vad.onnx.gz")) {
        Ok(bytes) => bytes,
        Err(message) => return Stop::Failed(message),
    };
    let lid_bytes = match gunzip(include_bytes!("../assets/tinylid.bin.gz")) {
        Ok(bytes) => bytes,
        Err(message) => return Stop::Failed(message),
    };
    let threads = worker_threads();
    let mut lid = match lid::Model::from_bytes(&lid_bytes) {
        Ok(model) => model,
        Err(message) => return Stop::Failed(message.to_string()),
    };
    if let Err(message) = lid.set_vad(&vad) {
        return Stop::Failed(message.to_string());
    }
    lid.set_threads(threads);
    let candidates = packs::all_codes();
    let last_on_disk = last_language.and_then(|code| {
        let code = packs::normalize_code(&code)?;
        let pack = packs::pack_for(code)?;
        packs::unpacked_path(&folder, pack)
            .is_file()
            .then(|| code.to_string())
    });
    let mut preloaded = None;
    let mut preloaded_file = None;
    if let Some(code) = &last_on_disk
        && let Some(pack) = packs::pack_for(code)
    {
        let path = packs::unpacked_path(&folder, pack);
        match load_models(&path, &vad, threads) {
            Ok(models) => {
                preloaded = Some(models);
                preloaded_file = Some(pack.file.clone());
            }
            Err(message) => return Stop::Failed(message),
        }
    }
    let choice = match choose_language(last_on_disk, inbox, &mut lid, &candidates) {
        Chosen::Cancelled => return Stop::Cancelled,
        Chosen::NoSpeech => {
            sender.send(Event::Finished);
            return Stop::Done;
        }
        Chosen::Language(choice) => choice,
    };
    let Choice {
        code,
        lid: lid_trying,
        known,
    } = choice;
    if matches!(known, Known::Sure) {
        sender.send(Event::LanguageKnown(code.clone()));
    }
    let pack_file = packs::pack_for(&code).map(|pack| pack.file.clone());
    let mut models = if preloaded_file.is_some() && preloaded_file == pack_file {
        preloaded.take()
    } else {
        None
    };
    if models.is_none() {
        let path = match obtain_pack(&folder, &code, inbox, sender) {
            Ok(path) => path,
            Err(stop) => return stop,
        };
        if matches!(known, Known::BestGuess) {
            sender.send(Event::LanguageKnown(code.clone()));
        }
        match load_models(&path, &vad, threads) {
            Ok(loaded) => models = Some(loaded),
            Err(message) => return Stop::Failed(message),
        }
    }
    let mut models = match models {
        Some(models) => models,
        None => return Stop::Failed("no speech pack was loaded".to_string()),
    };
    let mut current = code;
    let mut lid_trying = lid_trying;
    loop {
        match run_live(
            &models,
            &current,
            &hints,
            inbox,
            sender,
            &mut lid,
            &candidates,
            lid_trying.take(),
        ) {
            Ok(Live::Done) => return Stop::Done,
            Ok(Live::Cancelled) => return Stop::Cancelled,
            Ok(Live::Switch(next)) => {
                sender.send(Event::StartOver);
                sender.send(Event::LanguageKnown(next.clone()));
                let same_pack = match (packs::pack_for(&current), packs::pack_for(&next)) {
                    (Some(current), Some(next)) => current.file == next.file,
                    _ => false,
                };
                if !same_pack {
                    let path = match obtain_pack(&folder, &next, inbox, sender) {
                        Ok(path) => path,
                        Err(stop) => return stop,
                    };
                    models = match load_models(&path, &vad, threads) {
                        Ok(loaded) => loaded,
                        Err(message) => return Stop::Failed(message),
                    };
                }
                current = next;
                lid_trying = None;
            }
            Err(message) => return Stop::Failed(message),
        }
    }
}
