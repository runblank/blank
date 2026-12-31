//! Everything between the bar, the microphone and the speech engine.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use blank_mic::Mic;
use blank_speech::Listener;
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
    mic_rx: Option<std::sync::mpsc::Receiver<(u64, blank_mic::Event)>>,
    listener: Option<Arc<Listener>>,
    folder: Option<PathBuf>,
    started_at: Option<Instant>,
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
