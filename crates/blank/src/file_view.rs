//! The screen that shows an Excel, Word or PDF file in Blank's window.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::cloud_file::{self, CloudFile};
use blank_client::web::{Fetch, Fetched, WebError};
use blank_core::SheetRef;
use blank_editor_wire::{
    CursorShape, FileKind, Modifiers as WireModifiers, MouseButton as WireMouseButton, Position,
    ToBlank, ToEditor,
};
use blank_editors::fetch::{self, FetchOutcome};
use blank_editors::session::{Ending, Event, Events, OpenOptions, Refusal, Session};
use blank_theme::ActiveTheme;
use blank_ui::{
    BackLink, Button, ProgressBar, TextStyles, ToastTone, WorkingRing, WorkingRingSize,
};
use gpui::{
    ClipboardItem, Context, Corners, CursorStyle, Div, EventEmitter, FocusHandle, Focusable, Hsla,
    IntoElement, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, MouseUpEvent, PinchEvent, Render, RenderImage, ScrollEvent, SharedString,
    Subscription, Task, Window, canvas, div, prelude::*, px,
};

/// What the file view tells the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileEvent {
    /// The back link was clicked.
    Back,
    /// The editor answered a save: `saved` is true when it saved.
    SaveFinished { saved: bool },
    /// A new file could not be made before it opened.
    MakeFailed,
    /// A sentence the window should show in a toast.
    Toast {
        words: &'static str,
        tone: ToastTone,
    },
}

/// Why downloading an editor program did not finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadFailure {
    /// There was no connection, the download broke off, or it did not match.
    Connection,
    /// The editor list has nothing for this kind of file on this computer.
    NoEditor,
    /// The downloaded program could not be written to disk.
    WriteFailed,
}

/// Why a file could not be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenFailure {
    /// The editor program could not open the file.
    Failed,
    /// The file is not on this computer.
    NotFound,
    /// Blank has no editor for this kind of file.
    Unsupported,
}

/// How saving the open file stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveStatus {
    /// The file has no unsaved changes.
    Clean,
    /// The file has unsaved changes.
    Dirty,
    /// The file was saved.
    Saved,
    /// The last save did not work.
    Failed,
}

/// What the file view is showing.
#[derive(Clone, Debug, PartialEq)]
pub enum FileState {
    /// The editor program is starting.
    Starting,
    /// The editor program is being downloaded, with bytes done and bytes in all.
    Downloading { done: u64, of: u64 },
    /// The editor program could not be downloaded.
    DownloadFailed(DownloadFailure),
    /// The Cloud file is being downloaded, with bytes done and bytes in all.
    Fetching { done: u64, of: u64 },
    /// The editor is open.
    Open,
    /// The file could not be opened.
    CouldNotOpen(OpenFailure),
    /// The editor program went away by itself.
    Stopped,
}

/// A state the picture tool shows the file view in without a real editor.
#[derive(Clone, Debug)]
pub struct FilePreview {
    /// The file name the header shows.
    pub file_name: &'static str,
    /// The kind of file, which names its editor.
    pub kind: FileKind,
    /// The state to show.
    pub state: FileState,
    /// Whether to show the AI working on the file.
    pub ai_working: bool,
}

/// The view that shows one file in its editor program.
pub struct FileView {
    /// The name of the place the back link returns to.
    back: SharedString,
    path: PathBuf,
    file_name: SharedString,
    /// The kind of file this is, when Blank has an editor for it.
    kind: Option<FileKind>,
    state: FileState,
    /// How saving the open file stands.
    save: SaveStatus,
    /// Whether the AI is working on this file, so the editor takes no clicks or keys.
    ai_working: bool,
    /// Whether Blank asked the editor to read the file again and waits for its answer.
    reloading: bool,
    /// The file's change time and size when the editor last opened, saved or re-read it.
    seen_file: Option<(SystemTime, u64)>,
    /// Whether something was typed since then. The editor says nothing of a cell that is still
    /// being typed in.
    typed: bool,
    /// The pointer shape the editor asks for over its area.
    cursor: CursorShape,
    /// Whether this view makes an empty file before opening it.
    new_file: bool,
    cloud: Option<CloudState>,
    read_only: bool,
    focus_handle: FocusHandle,
    /// Whether the first look at the file has started.
    started: bool,
    /// The number of the last session this view started.
    session_id: u64,
    session: Option<Session>,
    /// The picture the editor last sent.
    image: Option<Arc<RenderImage>>,
    /// The picture number waiting to be told to the editor once painted.
    pending_take: Option<u64>,
    /// Pictures replaced by newer ones, waiting for GPUI to let them go.
    retired: Vec<Arc<RenderImage>>,
    /// The area's left, top, width and height in the window, in points.
    area_bounds: Rc<Cell<(f32, f32, f32, f32)>>,
    /// The area's width, height and screen scale, sent to the editor.
    area: (f32, f32, f32),
    /// The size last sent to the open session.
    reported_size: Option<(f32, f32, f32)>,
    /// Whether the last theme sent to the open session was dark.
    reported_dark: Option<bool>,
    /// The focus listeners on the editor area, once the view has a window.
    focus_subs: Option<(Subscription, Subscription)>,
    /// Whether the editor area has the keyboard.
    focused: bool,
    /// Whether the pointer is over the editor area.
    pointer_inside: bool,
    start_task: Option<Task<()>>,
    download_cancel: Option<Arc<AtomicBool>>,
    download_task: Option<Task<()>>,
    events_task: Option<Task<()>>,
    update_check: Option<Task<Option<PathBuf>>>,
    cloud_task: Option<Task<()>>,
    cloud_pull: Option<Task<()>>,
}

struct CloudState {
    file: Option<CloudFile>,
    version: Option<String>,
    fetch_started: Option<Instant>,
    fetch_progress: Arc<Mutex<(u64, u64)>>,
    poll_started: bool,
    save_waiting: bool,
    unsent: bool,
    last_seq: u64,
    offline_since: Option<Instant>,
    offline_said: bool,
    seen_changed: u64,
    last_quiet: Option<Instant>,
    quiet_running: bool,
    editor_version: Option<String>,
    reload_to: Option<String>,
    pending_reload: bool,
    not_sent: bool,
}

/// What checking the file before opening it found.
enum Prepared {
    /// The file is not on this computer.
    NotFound,
    /// An editor program is on this computer.
    Installed(PathBuf),
    /// Blank has no editor program for this computer yet.
    Missing,
}

impl EventEmitter<FileEvent> for FileView {}

impl FileView {
    /// A view for the file at `path`, whose back link names `back`.
    pub fn new(back: impl Into<SharedString>, path: &Path, cx: &mut Context<Self>) -> Self {
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        Self {
            back: back.into(),
            path: path.to_path_buf(),
            file_name: file_name.into(),
            kind: FileKind::from_path(path),
            state: FileState::Starting,
            save: SaveStatus::Clean,
            ai_working: false,
            reloading: false,
            seen_file: None,
            typed: false,
            cursor: CursorShape::Arrow,
            new_file: false,
            cloud: None,
            read_only: false,
            focus_handle: cx.focus_handle(),
            started: false,
            area: (1.0, 1.0, 1.0),
            session_id: 0,
            session: None,
            image: None,
            pending_take: None,
            retired: Vec::new(),
            area_bounds: Rc::new(Cell::new((0.0, 0.0, 0.0, 0.0))),
            reported_size: None,
            reported_dark: None,
            focus_subs: None,
            focused: false,
            pointer_inside: false,
            start_task: None,
            download_cancel: None,
            download_task: None,
            events_task: None,
            update_check: None,
            cloud_task: None,
            cloud_pull: None,
        }
    }

    /// A view for a new file at `path`: it makes the empty file with its editor before
    /// opening it.
    pub fn new_file(back: impl Into<SharedString>, path: &Path, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new(back, path, cx);
        view.new_file = true;
        view
    }

    /// A view showing `preview` without starting an editor. The picture tool uses this.
    pub fn preview(
        back: impl Into<SharedString>,
        preview: FilePreview,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::new(back, Path::new(preview.file_name), cx);
        view.kind = Some(preview.kind);
        view.state = preview.state;
        view.ai_working = preview.ai_working;
        view.started = true;
        view
    }

    /// A view for the file `value` of the row `at` on Cloud.
    pub fn cloud(
        back: impl Into<SharedString>,
        at: &SheetRef,
        value: &str,
        cx: &mut Context<Self>,
    ) -> Self {
        let file = cloud_file::file_for(at, value);
        let name = cloud_file::name_of(value);
        let path = file
            .as_ref()
            .map(|file| file.data.clone())
            .unwrap_or_default();
        let mut view = Self::new(back, &path, cx);
        view.file_name = name.clone().into();
        view.kind = FileKind::from_path(&name);
        view.cloud = Some(CloudState {
            file,
            version: None,
            fetch_started: None,
            fetch_progress: Arc::new(Mutex::new((0, 0))),
            poll_started: false,
            save_waiting: false,
            unsent: false,
            last_seq: 0,
            offline_since: None,
            offline_said: false,
            seen_changed: cloud_file::changed_generation(),
            last_quiet: None,
            quiet_running: false,
            editor_version: None,
            reload_to: None,
            pending_reload: false,
            not_sent: false,
        });
        view
    }

    /// The row and value of the Cloud file this view shows, when it is one.
    pub fn row_file(&self) -> Option<(&SheetRef, &str)> {
        let file = self.cloud.as_ref()?.file.as_ref()?;
        Some((&file.at, &file.value))
    }

    /// The path of the file this view shows.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The kind of file this view shows, when Blank has an editor for it.
    pub fn kind(&self) -> Option<FileKind> {
        self.kind
    }

    /// Whether the file is open in its editor.
    pub fn is_open(&self) -> bool {
        matches!(self.state, FileState::Open)
    }

    /// Whether this is a file Blank opens but never saves back.
    fn reads_only(&self) -> bool {
        !FileKind::saves_path(&self.path) || self.read_only
    }

    /// Whether the open file has changes that are not saved.
    pub fn needs_save(&self) -> bool {
        self.is_open()
            && !self.reads_only()
            && matches!(self.save, SaveStatus::Dirty | SaveStatus::Failed)
    }

    /// Tells the editor to save the open file now.
    pub fn save_now(&mut self, cx: &mut Context<Self>) {
        if !self.is_open() || self.reads_only() {
            return;
        }
        if let Some(file) = self.cloud.as_ref().and_then(|cloud| cloud.file.clone())
            && !matches!(self.save, SaveStatus::Dirty | SaveStatus::Failed)
            && self.cloud_unsent()
        {
            cloud_file::send_unsent(&file);
            cx.notify();
            return;
        }
        self.save = SaveStatus::Dirty;
        self.send_input(ToEditor::Save);
        cx.notify();
    }

    /// Saves the open file when something typed in it isn't saved yet.
    pub fn save_typed(&mut self, cx: &mut Context<Self>) {
        if self.typed || self.needs_save() {
            self.save_now(cx);
        }
    }

    /// Notes that the editor has read the copy at the Cloud version it was given.
    fn editor_finished_reading(&mut self) {
        if let Some(cloud) = &mut self.cloud {
            cloud.editor_version = cloud.reload_to.take().or_else(|| cloud.version.clone());
            cloud.pending_reload = false;
        }
    }

    /// Sends the editor "read the file again", remembering the version it will read.
    fn reload_from_cloud(&mut self) {
        if let Some(cloud) = &mut self.cloud {
            cloud.reload_to = cloud.version.clone();
        }
        self.reloading = self.send_input(ToEditor::Reload);
        if !self.reloading
            && let Some(cloud) = &mut self.cloud
        {
            cloud.reload_to = None;
        }
    }

    /// Whether the open Cloud file has changes the machine does not have yet.
    pub fn cloud_unsent(&self) -> bool {
        self.cloud
            .as_ref()
            .is_some_and(|cloud| cloud.unsent || cloud.save_waiting)
    }

    /// Whether the editor has the keyboard in `window`.
    pub fn has_keyboard(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    /// Starts looking at the file once the view has its window.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let size = window.viewport_size();
        self.area = (
            f32::from(size.width).max(1.0),
            (f32::from(size.height) - 100.0).max(1.0),
            window.scale_factor(),
        );
        self.prepare(cx);
    }

    /// Looks at the file again: whether it is there and which editor opens it.
    fn prepare(&mut self, cx: &mut Context<Self>) {
        if self.cloud.is_some() {
            self.prepare_cloud(cx);
            return;
        }
        let Some(kind) = self.kind else {
            self.state = FileState::CouldNotOpen(OpenFailure::Unsupported);
            cx.notify();
            return;
        };
        self.state = FileState::Starting;
        self.save = SaveStatus::Clean;
        cx.notify();
        if self.new_file {
            self.prepare_new(kind, cx);
            return;
        }
        let path = self.path.clone();
        let check = cx.background_spawn(async move {
            if !path.is_file() {
                return Prepared::NotFound;
            }
            match fetch::installed(kind) {
                Some(program) => Prepared::Installed(program),
                None => Prepared::Missing,
            }
        });
        self.start_task = Some(cx.spawn(async move |this, cx| {
            let prepared = check.await;
            this.update(cx, |view, cx| match prepared {
                Prepared::NotFound => {
                    view.state = FileState::CouldNotOpen(OpenFailure::NotFound);
                    cx.notify();
                }
                Prepared::Missing => view.start_download(cx),
                Prepared::Installed(program) => view.open_with_editor(kind, program, true, cx),
            })
            .ok();
        }));
    }

    fn prepare_cloud(&mut self, cx: &mut Context<Self>) {
        self.state = FileState::Starting;
        self.save = SaveStatus::Clean;
        cx.notify();
        let Some(cloud) = &mut self.cloud else {
            return;
        };
        let (Some(file), Some(kind)) = (cloud.file.clone(), self.kind) else {
            self.state = FileState::CouldNotOpen(OpenFailure::NotFound);
            cx.notify();
            return;
        };
        let meta = cloud_file::read_meta(&file.data);
        cloud.version = meta.version.clone();
        cloud.unsent = meta.unsent;
        cloud.last_seq = cloud_file::upload_status(&file.value).seq;
        cloud.fetch_started = Some(Instant::now());
        let progress = cloud.fetch_progress.clone();
        *progress.lock().unwrap_or_else(|p| p.into_inner()) = (0, 0);
        self.start_cloud_poll(cx);
        let report = progress.clone();
        let machine = file.machine.clone();
        self.start_task = Some(cx.spawn(async move |this, cx| {
            if cloud_file::read_meta(&file.data).unsent {
                cloud_file::send_unsent(&file);
                loop {
                    if !cloud_file::read_meta(&file.data).unsent {
                        break;
                    }
                    let status = cloud_file::upload_status(&file.value);
                    if status.offline_since.is_some()
                        || (!status.running && status.result.is_some())
                        || !cloud_file::is_active()
                    {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                }
            }
            let meta = cloud_file::read_meta(&file.data);
            let outcome = if meta.unsent {
                Ok(None::<(Option<String>, bool, bool)>)
            } else {
                let target = cloud_file::fetch_target(&file);
                let mut fetch = Fetch::new(&target, Duration::from_secs(60))
                    .path("/files")
                    .query("protocol", "1")
                    .query("sheet", &file.at.kind)
                    .query("key", &file.at.key)
                    .query("value", &file.value)
                    .progress(move |done, total| {
                        *report.lock().unwrap_or_else(|p| p.into_inner()) = (done, total);
                    });
                if file.data.is_file()
                    && let Some(version) = &meta.version
                {
                    fetch = fetch.if_none_match(&format!("\"{version}\""));
                }
                let result = machine.fetch(fetch).await;
                cloud_fetch_outcome(&file, &target, result).await
            };
            this.update(cx, |view, cx| {
                if let Some(cloud) = &mut view.cloud {
                    cloud.fetch_started = None;
                }
                match outcome {
                    Ok(Some((version, may_change, _))) => {
                        if let (Some(cloud), Some(version)) = (&mut view.cloud, version) {
                            cloud.version = Some(version);
                        }
                        view.read_only = !may_change;
                        if let Some(cloud) = &mut view.cloud {
                            cloud.unsent = false;
                        }
                        view.prepare_new(kind, cx);
                    }
                    Ok(None) if file.data.is_file() => {
                        if let Some(cloud) = &mut view.cloud {
                            cloud.unsent = cloud_file::read_meta(&file.data).unsent;
                        }
                        view.prepare_new(kind, cx);
                    }
                    Ok(None) => {
                        view.state = FileState::CouldNotOpen(OpenFailure::Failed);
                        cx.notify();
                    }
                    Err(failure) => {
                        view.state = FileState::CouldNotOpen(failure);
                        cx.notify();
                    }
                }
            })
            .ok();
        }));
    }
    /// Finds the editor for a new file, downloading it first when it is not on this computer.
    fn prepare_new(&mut self, kind: FileKind, cx: &mut Context<Self>) {
        let check = cx.background_spawn(async move { fetch::installed(kind) });
        self.start_task = Some(cx.spawn(async move |this, cx| {
            let installed = check.await;
            this.update(cx, |view, cx| match installed {
                Some(program) => view.open_with_editor(kind, program, true, cx),
                None => view.start_download(cx),
            })
            .ok();
        }));
    }

    /// Starts looking at the Cloud file's download and send while this view lives.
    fn start_cloud_poll(&mut self, cx: &mut Context<Self>) {
        let Some(cloud) = &mut self.cloud else {
            return;
        };
        if cloud.poll_started {
            return;
        }
        cloud.poll_started = true;
        self.cloud_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let alive = this
                    .update(cx, |view, cx| {
                        view.cloud_tick(cx);
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    break;
                }
            }
        }));
    }

    /// Takes the download's progress and slow start into the shown state.
    fn cloud_tick(&mut self, cx: &mut Context<Self>) {
        let Some(cloud) = &mut self.cloud else {
            return;
        };
        let (done, of) = *cloud
            .fetch_progress
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let mut changed = false;
        let mut finished: Option<bool> = None;
        let mut failed: Option<cloud_file::UploadResult> = None;
        if matches!(self.state, FileState::Starting)
            && cloud
                .fetch_started
                .is_some_and(|started| started.elapsed() >= Duration::from_secs(1))
        {
            self.state = FileState::Fetching { done, of };
            changed = true;
        } else if let FileState::Fetching {
            done: shown_done,
            of: shown_of,
        } = &mut self.state
            && (*shown_done, *shown_of) != (done, of)
        {
            *shown_done = done;
            *shown_of = of;
            changed = true;
        }
        if let Some(value) = cloud.file.as_ref().map(|file| file.value.clone()) {
            let status = cloud_file::upload_status(&value);
            if status.seq > cloud.last_seq {
                cloud.last_seq = status.seq;
                changed = true;
                if let Some(result) = status.result {
                    match result {
                        cloud_file::UploadResult::Done { version } => {
                            if self.reloading {
                                cloud.reload_to = Some(version.clone());
                            } else {
                                cloud.editor_version = Some(version.clone());
                            }
                            cloud.version = Some(version);
                            cloud.unsent = false;
                            cloud.save_waiting = false;
                            cloud.pending_reload = false;
                            cloud.not_sent = false;
                            finished = Some(true);
                        }
                        cloud_file::UploadResult::StaysOnComputer => {
                            cloud.save_waiting = false;
                            cloud.unsent = true;
                            cloud.not_sent = true;
                            finished = Some(false);
                            failed = Some(cloud_file::UploadResult::StaysOnComputer);
                        }
                        other => {
                            cloud.save_waiting = false;
                            cloud.unsent = false;
                            cloud.version = None;
                            cloud.not_sent = false;
                            finished = Some(false);
                            failed = Some(other);
                        }
                    }
                }
            }
            cloud.offline_since = status.offline_since;
            let said = cloud
                .offline_since
                .is_some_and(|since| since.elapsed() >= Duration::from_secs(3));
            if said != cloud.offline_said {
                cloud.offline_said = said;
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
        let mut quiet = false;
        let mut reload_pending = false;
        if let Some(cloud) = &mut self.cloud {
            let idle = matches!(self.state, FileState::Open)
                && !self.reloading
                && !cloud.quiet_running
                && !cloud.unsent
                && !cloud.save_waiting
                && !matches!(self.save, SaveStatus::Dirty | SaveStatus::Failed);
            if idle
                && cloud.pending_reload
                && cloud
                    .last_quiet
                    .is_none_or(|at| at.elapsed() >= Duration::from_secs(5))
            {
                cloud.pending_reload = false;
                reload_pending = true;
            }
            let generation = cloud_file::changed_generation();
            let busy = cloud
                .file
                .as_ref()
                .is_some_and(|file| cloud_file::upload_status(&file.value).running);
            let clean = idle
                && !reload_pending
                && !self.read_only
                && !busy
                && cloud.editor_version == cloud.version
                && !cloud.pending_reload
                && cloud
                    .last_quiet
                    .is_none_or(|at| at.elapsed() >= Duration::from_secs(5))
                && generation > cloud.seen_changed;
            if clean {
                cloud.seen_changed = generation;
                cloud.last_quiet = Some(Instant::now());
                cloud.quiet_running = true;
                quiet = true;
            }
        }
        if let Some(saved) = finished {
            if !saved {
                cx.emit(FileEvent::SaveFinished { saved: false });
            } else {
                cx.emit(FileEvent::SaveFinished { saved: true });
            }
        }
        if let Some(result) = failed {
            self.cloud_upload_failed(result, cx);
        }
        if reload_pending {
            self.reload_from_cloud();
        }
        if quiet {
            self.cloud_refetch(false, cx);
        }
    }

    /// Takes a Cloud save that did not land: puts the toast up and fetches the machine's
    /// version in place.
    fn cloud_upload_failed(&mut self, result: cloud_file::UploadResult, cx: &mut Context<Self>) {
        use cloud_file::UploadResult;
        let words = match result {
            UploadResult::Changed => Some(
                "Someone else changed this file while you had it open. Your version is in Downloads.",
            ),
            UploadResult::ReadOnly => {
                Some("You can't change this file. Your version is in Downloads.")
            }
            UploadResult::NoFile => {
                Some("This file is no longer in Blank. Your version is in Downloads.")
            }
            UploadResult::Full => Some(
                "There isn't enough room on the server for this file. Your version is in Downloads.",
            ),
            UploadResult::Other => {
                Some("Blank could not save this file. Your version is in Downloads.")
            }
            UploadResult::StaysOnComputer => Some(
                "Blank could not save this file to Cloud. Your version stays on this computer.",
            ),
            UploadResult::Done { .. } => None,
        };
        if let Some(words) = words {
            cx.emit(FileEvent::Toast {
                words,
                tone: ToastTone::Bad,
            });
        }
        self.save = SaveStatus::Clean;
        if matches!(result, UploadResult::StaysOnComputer) {
            if let Some(cloud) = &mut self.cloud {
                cloud.unsent = true;
                cloud.not_sent = true;
            }
            cx.notify();
            return;
        }
        self.cloud_refetch(true, cx);
    }

    /// Fetches the machine's current file into the working copy and has the editor read it
    /// again when it changed.
    fn cloud_refetch(&mut self, force: bool, cx: &mut Context<Self>) {
        let Some(file) = self.cloud.as_ref().and_then(|cloud| cloud.file.clone()) else {
            return;
        };
        let version = self.cloud.as_ref().and_then(|cloud| cloud.version.clone());
        let target = cloud_file::fetch_target(&file);
        let mut fetch = Fetch::new(&target, Duration::from_secs(60))
            .path("/files")
            .query("protocol", "1")
            .query("sheet", &file.at.kind)
            .query("key", &file.at.key)
            .query("value", &file.value);
        if !force
            && file.data.is_file()
            && let Some(version) = &version
        {
            fetch = fetch.if_none_match(&format!("\"{version}\""));
        }
        let machine = file.machine.clone();
        self.cloud_pull = Some(cx.spawn(async move |this, cx| {
            let result = machine.fetch(fetch).await;
            let outcome = cloud_fetch_outcome(&file, &target, result).await;
            this.update(cx, |view, cx| view.cloud_pull_done(outcome, !force, cx))
                .ok();
        }));
    }

    /// Takes the result of fetching a newer version of the open Cloud file.
    fn cloud_pull_done(
        &mut self,
        outcome: Result<Option<(Option<String>, bool, bool)>, OpenFailure>,
        quiet: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(cloud) = &mut self.cloud {
            cloud.quiet_running = false;
        }
        match outcome {
            Ok(Some((version, may_change, changed))) => {
                if let Some(cloud) = &mut self.cloud {
                    if let Some(version) = version {
                        cloud.version = Some(version);
                    }
                    cloud.unsent = false;
                }
                self.read_only = !may_change;
                if changed && matches!(self.state, FileState::Open) {
                    let typing = matches!(self.save, SaveStatus::Dirty | SaveStatus::Failed)
                        || self.cloud_unsent();
                    if typing {
                        if let Some(cloud) = &mut self.cloud {
                            cloud.pending_reload = true;
                            cloud.last_quiet = Some(Instant::now());
                        }
                    } else {
                        self.save = SaveStatus::Clean;
                        self.reload_from_cloud();
                    }
                }
                cx.notify();
            }
            Ok(None) => {}
            Err(failure) => {
                if failure == OpenFailure::NotFound
                    || (!quiet && matches!(self.state, FileState::Open))
                {
                    self.state = FileState::CouldNotOpen(failure);
                    cx.notify();
                } else if quiet && let Some(cloud) = &mut self.cloud {
                    cloud.seen_changed = cloud.seen_changed.saturating_sub(1);
                }
            }
        }
    }

    /// Opens the file with its editor, or makes the empty file first for a new file.
    fn open_with_editor(
        &mut self,
        kind: FileKind,
        program: PathBuf,
        installed: bool,
        cx: &mut Context<Self>,
    ) {
        let (width, height, scale) = self.area;
        if !self.new_file {
            self.start_program(program, installed, width, height, scale, cx);
            return;
        }
        self.state = FileState::Starting;
        self.save = SaveStatus::Clean;
        cx.notify();
        let path = self.path.clone();
        let program_for_make = program.clone();
        let making = cx.background_spawn(async move {
            blank_editors::new_file::make_empty(kind, &program_for_make, &path)
        });
        self.start_task = Some(cx.spawn(async move |this, cx| {
            let made = making.await;
            this.update(cx, |view, cx| match made {
                Ok(()) => {
                    view.new_file = false;
                    view.start_program(program, installed, width, height, scale, cx);
                }
                Err(error) => {
                    tracing::warn!(?error, "could not make a new file");
                    cx.emit(FileEvent::MakeFailed);
                }
            })
            .ok();
        }));
    }

    /// Opens the file again after its editor program stopped.
    fn open_again(&mut self, cx: &mut Context<Self>) {
        if matches!(self.state, FileState::Stopped) {
            self.prepare(cx);
        }
    }

    /// Tries the download again after it failed.
    fn retry_download(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.state,
            FileState::DownloadFailed(DownloadFailure::Connection | DownloadFailure::WriteFailed)
        ) {
            self.start_download(cx);
        }
    }

    /// Downloads the editor program for this kind of file and starts it when complete.
    fn start_download(&mut self, cx: &mut Context<Self>) {
        let Some(kind) = self.kind else {
            return;
        };
        self.state = FileState::Downloading { done: 0, of: 0 };
        cx.notify();
        let cancel = Arc::new(AtomicBool::new(false));
        self.download_cancel = Some(cancel.clone());
        let progress = Arc::new(Mutex::new((0u64, 0u64)));
        let shared = progress.clone();
        let job = cx.background_spawn(async move {
            let mut report = |done: u64, of: u64| {
                if let Ok(mut slot) = shared.lock() {
                    *slot = (done, of);
                }
            };
            fetch::get(kind, &mut report, &cancel)
        });
        self.download_task = Some(cx.spawn(async move |this, cx| {
            loop {
                if job.is_ready() {
                    let outcome = job.await;
                    this.update(cx, |view, cx| view.download_finished(outcome, cx))
                        .ok();
                    break;
                }
                let (done, of) = {
                    let slot = progress
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    *slot
                };
                this.update(cx, |view, cx| {
                    if let FileState::Downloading {
                        done: shown,
                        of: total,
                    } = &mut view.state
                        && (*shown, *total) != (done, of)
                    {
                        *shown = done;
                        *total = of;
                        cx.notify();
                    }
                })
                .ok();
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
        }));
    }

    /// Takes how downloading the editor program ended.
    fn download_finished(&mut self, outcome: FetchOutcome, cx: &mut Context<Self>) {
        self.download_cancel = None;
        match outcome {
            FetchOutcome::Done(program) => {
                if let Some(kind) = self.kind {
                    self.open_with_editor(kind, program, false, cx);
                }
            }
            FetchOutcome::Cancelled => {}
            FetchOutcome::NoConnection | FetchOutcome::BrokenOff | FetchOutcome::WrongHash => {
                self.state = FileState::DownloadFailed(DownloadFailure::Connection);
            }
            FetchOutcome::NoEditor => {
                self.state = FileState::DownloadFailed(DownloadFailure::NoEditor);
            }
            FetchOutcome::WriteFailed => {
                self.state = FileState::DownloadFailed(DownloadFailure::WriteFailed);
            }
        }
        cx.notify();
    }

    /// Starts the editor program for this file.
    fn start_program(
        &mut self,
        program: PathBuf,
        installed: bool,
        width: f32,
        height: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(kind) = self.kind else {
            return;
        };
        self.state = FileState::Starting;
        self.save = SaveStatus::Clean;
        cx.notify();
        let options = OpenOptions {
            program,
            file: self.path.clone(),
            width,
            height,
            scale,
            dark: cx.theme().mode == blank_theme::ThemeMode::Dark,
        };
        self.session_id = self.session_id.wrapping_add(1);
        let session_id = self.session_id;
        let opening = cx.background_spawn(async move { Session::open(options) });
        self.start_task = Some(cx.spawn(async move |this, cx| {
            let opened = opening.await;
            this.update(cx, |view, cx| {
                if view.session_id != session_id {
                    return;
                }
                match opened {
                    Ok((session, events)) => {
                        view.session = Some(session);
                        view.reported_size = None;
                        view.reported_dark = None;
                        if view.focused
                            && let Some(session) = &view.session
                        {
                            session.send(ToEditor::Focus { focused: true });
                        }
                        view.drain_events(events, session_id, cx);
                        cx.notify();
                        if installed {
                            view.update_check = Some(
                                cx.background_spawn(async move { fetch::check_for_update(kind) }),
                            );
                        }
                    }
                    Err(ending) => view.finish(ending, cx),
                }
            })
            .ok();
        }));
    }

    /// Sends a message to the open editor, if one is ready for input.
    fn send_input(&self, message: ToEditor) -> bool {
        if matches!(self.state, FileState::Starting | FileState::Open)
            && let Some(session) = &self.session
        {
            return session.send(message);
        }
        false
    }

    /// Whether the file view takes no clicks, keys, paste or cut while the AI works or the
    /// editor reads the file again.
    fn hands_off(&self) -> bool {
        self.ai_working || self.reloading
    }

    /// A position in window points as a position in the editor's area.
    fn local(&self, position: gpui::Point<gpui::Pixels>) -> Position {
        let (left, top, _, _) = self.area_bounds.get();
        Position {
            x: f32::from(position.x) - left,
            y: f32::from(position.y) - top,
        }
    }

    /// The wire's modifier keys for GPUI's.
    fn wire_modifiers(modifiers: &gpui::Modifiers) -> WireModifiers {
        WireModifiers {
            control: modifiers.control,
            alt: modifiers.alt,
            shift: modifiers.shift,
            platform: modifiers.platform,
            function: modifiers.function,
        }
    }

    /// The keyboard came to the editor area or left it.
    fn editor_focused(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if let Some(session) = &self.session {
            session.send(ToEditor::Focus { focused });
        }
        cx.notify();
    }

    /// The pointer moved over the editor area.
    fn mouse_moved(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.pointer_inside {
            self.pointer_inside = true;
            cx.notify();
        }
        self.send_input(ToEditor::PointerMoved {
            position: self.local(event.position),
        });
    }

    /// The pointer left the editor area.
    fn mouse_left(&mut self, _: &MouseExitEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.pointer_inside {
            self.pointer_inside = false;
            self.send_input(ToEditor::PointerLeft);
            cx.notify();
        }
    }

    /// A mouse button went down in the editor area.
    fn mouse_down(
        &mut self,
        button: WireMouseButton,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hands_off() {
            return;
        }
        window.focus(&self.focus_handle, cx);
        self.send_input(ToEditor::MouseDown {
            position: self.local(event.position),
            button,
            modifiers: Self::wire_modifiers(&event.modifiers),
        });
    }

    /// A mouse button went up in the editor area.
    fn mouse_up(
        &mut self,
        button: WireMouseButton,
        event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        if self.hands_off() {
            return;
        }
        self.send_input(ToEditor::MouseUp {
            position: self.local(event.position),
            button,
            modifiers: Self::wire_modifiers(&event.modifiers),
        });
    }

    /// The wheel scrolled over the editor area.
    fn scrolled(&mut self, event: &ScrollEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(18.0));
        self.send_input(ToEditor::Scroll {
            position: self.local(event.position),
            delta_x: f32::from(delta.x),
            delta_y: f32::from(delta.y),
            modifiers: Self::wire_modifiers(&event.modifiers),
        });
    }

    /// The person pinched over the editor area.
    fn pinched(&mut self, event: &PinchEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        let factor = 1.0 + event.delta;
        if factor.is_finite() && factor > 0.0 {
            self.send_input(ToEditor::Pinch {
                position: self.local(event.position),
                factor,
            });
        }
    }

    /// Whether a shortcut uses the system's main modifier key.
    fn primary(modifiers: &gpui::Modifiers) -> bool {
        if cfg!(target_os = "macos") {
            modifiers.platform
        } else {
            modifiers.control
        }
    }

    /// Sends what the system's clipboard holds to the editor as a paste.
    fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        if self.hands_off() || self.reads_only() {
            return;
        }
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        self.send_input(ToEditor::Paste { text });
    }

    /// Whether the key is one of the window's own shortcuts, which the editor leaves alone.
    fn keeps_blank(modifiers: &gpui::Modifiers, key: &str) -> bool {
        Self::primary(modifiers)
            && matches!(
                key.to_ascii_lowercase().as_str(),
                "q" | "n" | "w" | "," | "o"
            )
    }

    /// A key went down while the editor has the keyboard.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focused && !self.focus_handle.is_focused(window) {
            return;
        }
        cx.stop_propagation();
        if self.hands_off() {
            return;
        }
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        if Self::keeps_blank(&keystroke.modifiers, key) {
            return;
        }
        if Self::primary(&keystroke.modifiers)
            && !keystroke.modifiers.shift
            && !keystroke.modifiers.alt
            && !keystroke.modifiers.function
        {
            match key.to_ascii_lowercase().as_str() {
                "c" => {
                    self.send_input(ToEditor::Copy);
                    return;
                }
                "x" => {
                    if !self.reads_only() {
                        self.send_input(ToEditor::Cut);
                    }
                    return;
                }
                "v" => {
                    self.paste_clipboard(cx);
                    return;
                }
                _ => {}
            }
        }
        if self.reads_only() {
            return;
        }
        self.send_input(ToEditor::KeyDown {
            key: key.to_string(),
            modifiers: Self::wire_modifiers(&keystroke.modifiers),
            repeat: event.is_held,
        });
        if !keystroke.modifiers.platform
            && !keystroke.modifiers.control
            && let Some(text) = &keystroke.key_char
            && !text.is_empty()
            && !text.chars().any(char::is_control)
        {
            self.send_input(ToEditor::TextInput { text: text.clone() });
            self.typed = true;
        } else if key == "escape" {
            self.typed = false;
        }
    }

    /// A key went up while the editor has the keyboard.
    fn key_up(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focused && !self.focus_handle.is_focused(window) {
            return;
        }
        cx.stop_propagation();
        if self.hands_off() || self.reads_only() {
            return;
        }
        let keystroke = &event.keystroke;
        if Self::keeps_blank(&keystroke.modifiers, &keystroke.key) {
            return;
        }
        self.send_input(ToEditor::KeyUp {
            key: keystroke.key.clone(),
            modifiers: Self::wire_modifiers(&keystroke.modifiers),
        });
    }

    /// Tells the session the area's new size and theme and the picture, after a frame painted.
    fn after_paint(
        &mut self,
        bounds: (f32, f32, f32, f32),
        scale: f32,
        painted_take: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let width = bounds.2;
        let height = bounds.3;
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        self.area = (width, height, scale);
        if let Some(number) = painted_take
            && self.pending_take == Some(number)
        {
            self.pending_take = None;
            if let Some(session) = &self.session {
                session.send(ToEditor::PictureTaken { number });
            }
        }
        let dark = cx.theme().mode == blank_theme::ThemeMode::Dark;
        let Some(session) = &self.session else {
            return;
        };
        if self.reported_size != Some((width, height, scale)) {
            session.send(ToEditor::Resize {
                width,
                height,
                scale,
            });
            self.reported_size = Some((width, height, scale));
        }
        if self.reported_dark != Some(dark) {
            session.send(ToEditor::Theme { dark });
            self.reported_dark = Some(dark);
        }
    }

    /// Puts the shown picture aside for GPUI to let go.
    fn clear_picture(&mut self) {
        if let Some(picture) = self.image.take() {
            self.retired.push(picture);
        }
        self.pending_take = None;
    }

    /// The file's change time and size now, when it is on disk.
    fn stamp_now(&self) -> Option<(SystemTime, u64)> {
        file_stamp(&self.path)
    }

    /// Records the file the editor has just read or saved.
    fn remember_file(&mut self) {
        self.seen_file = self.stamp_now();
        self.typed = false;
    }

    /// Tells the file view that the AI started working on a file.
    pub fn begin_file_work(&mut self, cx: &mut Context<Self>) {
        if !self.ai_working {
            self.ai_working = true;
            cx.notify();
        }
    }

    /// Tells the file view that the AI's request ended. Sends the editor "read the file
    /// again" when the file changed on disk, and lets clicks and keys through once it
    /// answers; when the file is unchanged or gone it lets them through at once.
    pub fn end_file_work(&mut self, cx: &mut Context<Self>) {
        if !self.ai_working {
            return;
        }
        self.ai_working = false;
        let Some(current) = self.stamp_now() else {
            self.reloading = false;
            cx.notify();
            return;
        };
        if self.seen_file == Some(current) {
            self.reloading = false;
        } else if matches!(self.state, FileState::Starting | FileState::Open) {
            if self.cloud.is_some() {
                self.reload_from_cloud();
            } else {
                self.reloading = self.send_input(ToEditor::Reload);
            }
        } else {
            self.reloading = false;
        }
        cx.notify();
    }

    /// Has the editor read the open file again when something else changed it on disk, as long
    /// as nothing typed here is unsaved. Otherwise its next save would undo that change.
    pub fn read_if_changed(&mut self, cx: &mut Context<Self>) {
        if self.cloud.is_some() || !self.is_open() || self.hands_off() || self.needs_save() {
            return;
        }
        let now = self.stamp_now();
        if self.seen_file.is_some() && now.is_some() && now != self.seen_file {
            self.reloading = self.send_input(ToEditor::Reload);
            cx.notify();
        }
    }

    /// Takes every event from the connected editor program until its ending.
    fn drain_events(&mut self, mut events: Events, session_id: u64, cx: &mut Context<Self>) {
        self.events_task = Some(cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                let ended = matches!(event, Event::Ended(_));
                let keep = this
                    .update(cx, |view, cx| {
                        if view.session_id != session_id {
                            return false;
                        }
                        view.session_event(event, cx);
                        !ended
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        }));
    }

    /// Takes one event from the editor program.
    fn session_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Message(ToBlank::Picture {
                number,
                width,
                height,
                pixels,
            }) => {
                let Some(buffer) = image::RgbaImage::from_raw(width, height, pixels) else {
                    tracing::warn!(width, height, "the editor sent a picture of the wrong size");
                    return;
                };
                let picture = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
                self.clear_picture();
                self.image = Some(picture);
                self.pending_take = Some(number);
                self.state = FileState::Open;
                let reloading = self.reloading;
                if reloading {
                    self.reloading = false;
                    self.remember_file();
                }
                if reloading
                    || self
                        .cloud
                        .as_ref()
                        .is_some_and(|c| c.editor_version.is_none())
                {
                    self.editor_finished_reading();
                }
                cx.notify();
            }
            Event::Message(ToBlank::Opened) => {
                self.remember_file();
                if self.reloading
                    || self
                        .cloud
                        .as_ref()
                        .is_some_and(|cloud| cloud.editor_version.is_none())
                {
                    self.editor_finished_reading();
                }
                cx.notify();
            }
            Event::Message(ToBlank::OpenFailed { message }) => {
                tracing::warn!(%message, "the editor could not open the file");
                self.session = None;
                self.clear_picture();
                self.state = FileState::CouldNotOpen(OpenFailure::Failed);
                if self.reloading {
                    self.reloading = false;
                    self.remember_file();
                }
                cx.notify();
            }
            Event::Message(ToBlank::Cursor { shape }) => {
                self.cursor = shape;
                cx.notify();
            }
            Event::Message(ToBlank::OpenUrl { url }) => {
                let address = url.trim();
                let lower = address.to_ascii_lowercase();
                let allowed = (lower.starts_with("http://") || lower.starts_with("https://"))
                    && !address
                        .chars()
                        .any(|ch| ch.is_control() || ch.is_whitespace());
                if allowed {
                    tracing::info!("opening a web address from the editor");
                    cx.open_url(address);
                } else {
                    tracing::warn!("dropped a web address from the editor");
                }
            }
            Event::Message(ToBlank::Dirty { dirty }) => {
                if dirty {
                    self.save = SaveStatus::Dirty;
                } else if self.save == SaveStatus::Dirty {
                    self.save = SaveStatus::Clean;
                }
                cx.notify();
            }
            Event::Message(ToBlank::Saved) => {
                self.save = SaveStatus::Saved;
                self.remember_file();
                if let Some(file) = self.cloud.as_ref().and_then(|cloud| cloud.file.clone()) {
                    let version = self
                        .cloud
                        .as_ref()
                        .and_then(|cloud| cloud.editor_version.clone());
                    if cloud_file::mark_unsent(&file, version) {
                        cloud_file::start_sending(&file);
                        if let Some(cloud) = &mut self.cloud {
                            cloud.unsent = true;
                            cloud.save_waiting = true;
                            cloud.offline_since = None;
                        }
                    } else if let Some(cloud) = &mut self.cloud {
                        cloud.save_waiting = true;
                    }
                    cx.notify();
                    return;
                }
                cx.notify();
                cx.emit(FileEvent::SaveFinished { saved: true });
            }
            Event::Message(ToBlank::SaveFailed { message }) => {
                tracing::warn!(%message, "the editor could not save the file");
                self.save = SaveStatus::Failed;
                cx.notify();
                cx.emit(FileEvent::SaveFinished { saved: false });
            }
            Event::Message(ToBlank::Clipboard { text }) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            Event::Message(ToBlank::RequestPaste) => self.paste_clipboard(cx),
            Event::Message(_) => {}
            Event::Ended(ending) => self.finish(ending, cx),
        }
    }

    /// Takes how a session ended.
    fn finish(&mut self, ending: Ending, cx: &mut Context<Self>) {
        self.session = None;
        self.reloading = false;
        let live = matches!(self.state, FileState::Starting | FileState::Open);
        if live && matches!(ending, Ending::Refused(Refusal::WireVersion { .. })) {
            self.start_download(cx);
            return;
        }
        let next = match ending {
            Ending::Closed => None,
            Ending::Refused(_) if live => Some(FileState::CouldNotOpen(OpenFailure::Failed)),
            Ending::Refused(_) => None,
            Ending::UnsupportedFile => Some(FileState::CouldNotOpen(OpenFailure::Unsupported)),
            Ending::NotStarted(reason) => {
                tracing::warn!(%reason, "the editor could not be started");
                live.then_some(FileState::CouldNotOpen(OpenFailure::Failed))
            }
            Ending::NeverConnected { code, output } => {
                tracing::warn!(?code, %output, "the editor did not connect");
                live.then_some(FileState::CouldNotOpen(OpenFailure::Failed))
            }
            Ending::WentAway { code, output } => {
                tracing::warn!(?code, %output, "the editor went away");
                live.then_some(FileState::Stopped)
            }
        };
        if let Some(state) = next {
            self.clear_picture();
            self.state = state;
        }
        cx.notify();
    }
}

impl Drop for FileView {
    fn drop(&mut self) {
        if let Some(cancel) = &self.download_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl Focusable for FileView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for FileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        for old in self.retired.drain(..) {
            window.drop_image(old).ok();
        }
        if !self.started {
            self.started = true;
            self.begin(window, cx);
        }
        if self.focus_subs.is_none() {
            let gain = cx.on_focus(&self.focus_handle, window, |this, _, cx| {
                this.editor_focused(true, cx)
            });
            let lost = cx.on_blur(&self.focus_handle, window, |this, _, cx| {
                this.editor_focused(false, cx)
            });
            self.focus_subs = Some((gain, lost));
        }
        let focused = self.focus_handle.is_focused(window);
        if self.focused != focused {
            self.focused = focused;
            if let Some(session) = &self.session {
                session.send(ToEditor::Focus { focused });
            }
        }
        let back = BackLink::new("file-back", self.back.clone())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(FileEvent::Back)));
        let mut header = div()
            .flex()
            .flex_none()
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .px(px(26.0))
            .pt(px(14.0))
            .pb(px(10.0))
            .child(back)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_title()
                    .text_color(colors.ink)
                    .child(self.file_name.clone()),
            );
        if matches!(self.state, FileState::Open) {
            if self.ai_working {
                header = header.child(status_words("Your AI is working on a file.", colors.soft));
            } else if self.read_only {
                header = header.child(status_words(
                    "Reading only. You can't change this file.",
                    colors.soft,
                ));
            } else if self.reads_only() {
                header = header.child(status_words(
                    "Reading only. Blank cannot save this kind of file.",
                    colors.soft,
                ));
            } else if let Some(cloud) = &self.cloud {
                if cloud.not_sent
                    || (cloud.offline_said
                        && cloud
                            .offline_since
                            .is_some_and(|since| since.elapsed() >= Duration::from_secs(3)))
                {
                    header = header.child(status_words(
                        "Not saved to Cloud yet. Blank keeps trying.",
                        colors.soft,
                    ));
                } else if cloud.unsent || cloud.save_waiting || self.save == SaveStatus::Dirty {
                    header = header.child(status_words("Saving.", colors.soft));
                } else if self.save == SaveStatus::Saved {
                    header = header.child(status_words("Saved.", colors.soft));
                }
            } else {
                match self.save {
                    SaveStatus::Clean => {}
                    SaveStatus::Dirty => {
                        header = header.child(status_words("Saving.", colors.soft));
                    }
                    SaveStatus::Saved => {
                        header = header.child(status_words("Saved.", colors.soft));
                    }
                    SaveStatus::Failed => {
                        header = header.child(
                            div()
                                .flex_none()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(status_words("Blank could not save this file.", colors.ink))
                                .child(
                                    Button::new("file-save-again", "Try again")
                                        .plain()
                                        .on_click(cx.listener(|this, _, _, cx| this.save_now(cx))),
                                ),
                        );
                    }
                }
            }
        }
        let label = self.kind.map(FileKind::label).unwrap_or("file");
        let body = match &self.state {
            FileState::Starting => centered(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(WorkingRing::new(WorkingRingSize::Small))
                    .child(
                        div()
                            .text_body()
                            .text_color(colors.soft)
                            .child("Opening the file."),
                    ),
            ),
            FileState::Fetching { done, of } => centered(
                div().w_full().max_w(px(480.0)).child(
                    ProgressBar::new(
                        "Downloading the file.",
                        *done as f64 / 1_048_576.0,
                        (*of).max(1) as f64 / 1_048_576.0,
                    )
                    .unit("MB"),
                ),
            ),
            FileState::Downloading { done, of } => centered(
                div().w_full().max_w(px(480.0)).child(
                    ProgressBar::new(
                        format!("Downloading the {label} editor. This happens once."),
                        *done as f64 / 1_048_576.0,
                        *of as f64 / 1_048_576.0,
                    )
                    .unit("MB"),
                ),
            ),
            FileState::DownloadFailed(failure) => match failure {
                DownloadFailure::NoEditor => centered(notice(
                    format!("There is no {label} editor for this computer yet."),
                    colors.soft,
                )),
                DownloadFailure::Connection => centered(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.0))
                        .child(notice(
                            format!("Blank could not download the {label} editor."),
                            colors.ink,
                        ))
                        .child(notice(
                            "Check your internet connection and try again.",
                            colors.soft,
                        ))
                        .child(
                            Button::new("file-download-again", "Try again")
                                .plain()
                                .on_click(cx.listener(|this, _, _, cx| this.retry_download(cx))),
                        ),
                ),
                DownloadFailure::WriteFailed => centered(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.0))
                        .child(notice(
                            format!("Blank could not save the {label} editor on this computer."),
                            colors.ink,
                        ))
                        .child(
                            Button::new("file-download-again", "Try again")
                                .plain()
                                .on_click(cx.listener(|this, _, _, cx| this.retry_download(cx))),
                        ),
                ),
            },
            FileState::Open => div(),
            FileState::CouldNotOpen(failure) => centered(notice(
                match failure {
                    OpenFailure::Failed => "Blank could not open this file.",
                    OpenFailure::NotFound => "Blank could not find this file.",
                    OpenFailure::Unsupported => "Blank cannot open this kind of file yet.",
                },
                colors.ink,
            )),
            FileState::Stopped => centered(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(notice(
                        "The editor stopped. Your changes up to the last save are in the file.",
                        colors.ink,
                    ))
                    .child(
                        Button::new("file-open-again", "Open again")
                            .plain()
                            .on_click(cx.listener(|this, _, _, cx| this.open_again(cx))),
                    ),
            ),
        };
        let area_bounds = self.area_bounds.clone();
        let picture = self.image.clone();
        let cursor = (self.pointer_inside && matches!(self.state, FileState::Open))
            .then(|| cursor_style(self.cursor));
        let pending_take = self.pending_take;
        let view = cx.entity().downgrade();
        let picture_canvas = canvas(
            move |bounds, window, _cx| {
                area_bounds.set((
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.y),
                    f32::from(bounds.size.width),
                    f32::from(bounds.size.height),
                ));
                (bounds, window.scale_factor())
            },
            move |bounds, (layout, scale), window, cx| {
                if let Some(picture) = picture {
                    window
                        .paint_image(bounds, bounds, Corners::default(), picture, 0, false)
                        .ok();
                }
                if let Some(style) = cursor {
                    window.set_window_cursor_style(style);
                }
                let area = (
                    f32::from(layout.origin.x),
                    f32::from(layout.origin.y),
                    f32::from(layout.size.width),
                    f32::from(layout.size.height),
                );
                window.defer(cx, move |_window, cx| {
                    if let Some(view) = view.upgrade() {
                        view.update(cx, |view, cx| {
                            view.after_paint(area, scale, pending_take, cx);
                        });
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .size_full()
            .child(header)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .track_focus(&self.focus_handle)
                    .key_context("FileEditor")
                    .on_mouse_move(cx.listener(Self::mouse_moved))
                    .on_mouse_exit(cx.listener(Self::mouse_left))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event, window, cx| {
                            this.mouse_down(WireMouseButton::Left, event, window, cx)
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event, window, cx| {
                            this.mouse_down(WireMouseButton::Right, event, window, cx)
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(|this, event, window, cx| {
                            this.mouse_down(WireMouseButton::Middle, event, window, cx)
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, event, window, cx| {
                            this.mouse_up(WireMouseButton::Left, event, window, cx)
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|this, event, window, cx| {
                            this.mouse_up(WireMouseButton::Right, event, window, cx)
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Middle,
                        cx.listener(|this, event, window, cx| {
                            this.mouse_up(WireMouseButton::Middle, event, window, cx)
                        }),
                    )
                    .on_scroll(cx.listener(Self::scrolled))
                    .on_pinch(cx.listener(Self::pinched))
                    .on_key_down(cx.listener(Self::key_down))
                    .on_key_up(cx.listener(Self::key_up))
                    .child(body)
                    .child(picture_canvas),
            )
    }
}

/// Moves a fetched file into the copy's place under the lock and reads whether this person
/// may change it from the same answer. Answers `None` when the copy was left alone.
async fn cloud_fetch_outcome(
    file: &CloudFile,
    target: &Path,
    result: Result<Fetched, WebError>,
) -> Result<Option<(Option<String>, bool, bool)>, OpenFailure> {
    let allows_put = |allow: Option<String>| {
        allow.is_none_or(|allow| {
            allow
                .split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("PUT"))
        })
    };
    let version_of = |etag: Option<String>| {
        let text = etag.unwrap_or_default();
        let trimmed = text.trim().trim_matches('"');
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    };
    match result {
        Ok(Fetched::Saved { etag, allow, .. }) => {
            let version = version_of(etag);
            let may_change = allows_put(allow);
            if !cloud_file::finish_fetch(file, Some(target), version.as_deref()) {
                return Ok(None);
            }
            Ok(Some((version, may_change, true)))
        }
        Ok(Fetched::Unchanged { etag, allow }) => {
            let version = version_of(etag);
            let may_change = allows_put(allow);
            if !cloud_file::finish_fetch(file, None, version.as_deref()) {
                return Ok(None);
            }
            Ok(Some((version, may_change, false)))
        }
        Err(WebError::Refused { status: 404, .. }) => Err(OpenFailure::NotFound),
        Err(_) => Err(OpenFailure::Failed),
    }
}

fn file_stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    let changed = metadata.modified().ok()?;
    Some((changed, metadata.len()))
}

fn cursor_style(shape: CursorShape) -> CursorStyle {
    match shape {
        CursorShape::Arrow | CursorShape::Wait => CursorStyle::Arrow,
        CursorShape::Text => CursorStyle::IBeam,
        CursorShape::PointingHand => CursorStyle::PointingHand,
        CursorShape::Grab => CursorStyle::OpenHand,
        CursorShape::Grabbing => CursorStyle::ClosedHand,
        CursorShape::Crosshair => CursorStyle::Crosshair,
        CursorShape::NotAllowed => CursorStyle::OperationNotAllowed,
        CursorShape::ResizeHorizontal => CursorStyle::ResizeLeftRight,
        CursorShape::ResizeVertical => CursorStyle::ResizeUpDown,
        CursorShape::ResizeNwSe => CursorStyle::ResizeUpLeftDownRight,
        CursorShape::ResizeNeSw => CursorStyle::ResizeUpRightDownLeft,
    }
}

fn status_words(text: &'static str, color: Hsla) -> Div {
    div()
        .flex_none()
        .whitespace_nowrap()
        .text_body()
        .text_color(color)
        .child(text)
}

fn centered(child: Div) -> Div {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .px(px(26.0))
        .child(child)
}

fn notice(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .max_w(px(420.0))
        .text_center()
        .text_plan()
        .text_color(color)
        .child(text.into())
}
